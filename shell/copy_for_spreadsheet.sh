#!/bin/zsh
# 2024/03/16
set -ue
set -o pipefail

# Resolve the YAML with the same parser as the CLI. With no config, preserve
# the standalone converter's default and macOS-standard command dependencies.
start_of_day_time='06:00'
if (( ${+SCHRONU_CONFIG_PATH} )); then
    schronu_command=${SCHRONU_BIN:-schronu}
    start_of_day_time=$("${schronu_command}" --print-start-of-day) || exit $?
fi
if [[ ! ${start_of_day_time} =~ '^([01][0-9]|2[0-3]):[0-5][0-9]$' ]]; then
    print -u2 -- 'invalid start of day returned by schronu'
    exit 1
fi
start_of_day_minutes=$((10#${start_of_day_time%:*} * 60 + 10#${start_of_day_time#*:}))

reverse_lines() {
    awk '
    {
        lines[NR] = $0
    }
    END {
        for (i = NR; i >= 1; i--) {
            print lines[i]
        }
    }
    '
}

cell_row_num=3
weekday_order='月火水木金土日月'
month_offset=(0 31 59 90 120 151 181 212 243 273 304 334)
task_rows_output=$(
cat - | awk '
function is_decimal(value) {
    return value ~ /^[0-9][0-9]*$/
}

function is_integer(value) {
    return value ~ /^-?[0-9][0-9]*$/
}

function is_uuid(value, parts) {
    if (split(value, parts, "-") != 5) {
        return 0
    }
    return length(parts[1]) == 8 && length(parts[2]) == 4 &&
        length(parts[3]) == 4 && length(parts[4]) == 4 &&
        length(parts[5]) == 12 && value ~ /^[0-9a-f-]+$/
}

function is_estimated_datetime(value) {
    return value ~ /^[0-9][0-9]\/[0-9][0-9]\([月火水木金土日]\)-[0-9][0-9]:[0-9][0-9]~[0-9][0-9]:[0-9][0-9]$/
}

function is_category(value) {
    return value == "獲" || value == "維" || value == "回" ||
        value == "資" || value == "消" || value == "_"
}

function fail_incomplete_task_row(line_number) {
    print "line " line_number ": incomplete task row" > "/dev/stderr"
    exit 1
}

# Task rows begin with a four-digit segment index. Read-only projected rows use
# the nil UUID sentinel in B and are deliberately excluded from A-J sync.
/^[0-9]/ {
    line = $0
    invalid = 0
    for (i = 1; i <= 9; i++) {
        column[i] = ""
    }
    for (i = 1; i <= 9; i++) {
        sub(/^[[:space:]]+/, "", line)
        if (!match(line, /^[^[:space:]]+/)) {
            invalid = 1
            break
        }
        column[i] = substr(line, RSTART, RLENGTH)
        line = substr(line, RSTART + RLENGTH)
    }

    sub(/^[[:space:]]+/, "", line)
    gsub(/[[:space:]]+/, " ", line)

    if (invalid || line == "" || length(column[1]) < 4 ||
        !is_decimal(column[1]) ||
        !is_uuid(column[2]) || !is_estimated_datetime(column[5]) ||
        !is_decimal(column[6]) || !is_decimal(column[7]) ||
        !is_integer(column[8]) || !is_category(column[9])) {
        fail_incomplete_task_row(NR)
    }

    if (column[2] == "00000000-0000-0000-0000-000000000000") {
        next
    }

    for (i = 1; i <= 9; i++) {
        printf "%s\t", column[i]
    }
    print line
}
' | reverse_lines | while IFS=$'\t' read -r ind task_id icon deadline estimated_datetime rank estimated_minutes priority category task_name; do
    prev_cell_row_num=$[$cell_row_num - 1]

    scheduled_date=${estimated_datetime%%\(*}
    scheduled_weekday=${estimated_datetime#*\(}
    scheduled_weekday=${scheduled_weekday%%\)*}
    scheduled_start=${estimated_datetime#*\)-}
    scheduled_start=${scheduled_start%%\~*}
    scheduled_hour=${scheduled_start%%:*}
    scheduled_minute=${scheduled_start#*:}
    scheduled_start_minutes=$((10#${scheduled_hour} * 60 + 10#${scheduled_minute}))
    scheduled_month=${scheduled_date%%/*}
    scheduled_day=${scheduled_date#*/}
    scheduled_ordinal=$((month_offset[10#${scheduled_month}] + 10#${scheduled_day}))
    sleep_minutes=0

    if (( cell_row_num > 3 )); then
        calendar_day_gap=$(((scheduled_ordinal - previous_scheduled_ordinal + 365) % 365))
        [[ ${previous_scheduled_date} == '02/29' && ${scheduled_date} == '03/01' ]] && calendar_day_gap=1
        if [[ ${scheduled_date} == ${previous_scheduled_date} ]]; then
            if (( previous_scheduled_start_minutes < start_of_day_minutes && scheduled_start_minutes >= start_of_day_minutes )); then
                sleep_minutes=420
            fi
        elif (( scheduled_start_minutes >= start_of_day_minutes || previous_scheduled_start_minutes < start_of_day_minutes )) ||
            (( calendar_day_gap != 1 )) ||
            [[ ${weekday_order} != *${previous_scheduled_weekday}${scheduled_weekday}* ]]; then
            sleep_minutes=420
        fi
    fi

    hour="LEFT(MID(E${cell_row_num}, 10, 5), 2)"
    minute="RIGHT(MID(E${cell_row_num}, 10, 5), 2)"
    now_time='TIME(HOUR($V$2),MINUTE($V$2),SECOND($V$2))'

    manu_cell="=NOT(ISFORMULA(L${cell_row_num}))"
    k_cell="=MAX(TIME(${hour}, ${minute}, 0), V${prev_cell_row_num}, ${now_time})"

    l_cell="=L${cell_row_num}"
    m_cell=''
    n_cell="=P${cell_row_num}"
    estimated_minutes_formula="G${cell_row_num}"
    if (( sleep_minutes > 0 )); then
        m_cell='F'
        estimated_minutes_formula+="+${sleep_minutes}"
    fi
    o_cell='=IF(OR(R'"${cell_row_num}"'="W", R'"${cell_row_num}"'="d"), L'"${cell_row_num}"', L'"${cell_row_num}"'+TIME(0, '"${estimated_minutes_formula}"', 0))'
    p_cell="=NOT(ISFORMULA(P${cell_row_num}))"
    q_cell=''

    printf '%s\t%s\t%s\t%s\t%s\t%s\t%s\t%s\t%s\t%s\t%s\t%s\t%s\t%s\t%s\t%s\t%s\t%s\n' \
        "${ind}" "${task_id}" "${icon}" "${deadline}" "${estimated_datetime}" \
        "${rank}" "${estimated_minutes}" "${priority}" "${category}" "${task_name}" \
        "${manu_cell}" "${k_cell}" "${l_cell}" "${m_cell}" "${n_cell}" "${o_cell}" \
        "${p_cell}" "${q_cell}"

    previous_scheduled_date=${scheduled_date}
    previous_scheduled_weekday=${scheduled_weekday}
    previous_scheduled_start_minutes=${scheduled_start_minutes}
    previous_scheduled_ordinal=${scheduled_ordinal}
    cell_row_num=$[$cell_row_num + 1]
done
) || exit $?

if [[ -n ${task_rows_output} ]]; then
    print -r -- "${task_rows_output}"
fi
tabs_line=$'\t\t\t\t\t\t\t\t\t\t'
repeat 50 print -r -- "${tabs_line}"

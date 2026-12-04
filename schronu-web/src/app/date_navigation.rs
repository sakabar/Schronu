use super::load_view_format::{weekday_class, weekday_jp};
#[cfg(any(test, all(feature = "web", target_arch = "wasm32")))]
use crate::client::date_buttons::LogicalDateButton;
use chrono::{Datelike, NaiveDate};
use dioxus::prelude::*;

#[derive(Clone, Debug, Eq, PartialEq)]
pub(crate) struct DateButtonViewModel {
    pub logical_date: String,
    pub label: String,
    pub selected: bool,
}

#[derive(Clone, Copy, PartialEq)]
pub(super) struct DateSteps {
    pub day: NaiveDate,
    pub first_date: Option<NaiveDate>,
    pub last_date: NaiveDate,
    pub on_select: EventHandler<NaiveDate>,
}

#[component]
pub(super) fn DateNavigation(
    dates: Vec<DateButtonViewModel>,
    date_input_text: String,
    date_input_error: Option<String>,
    #[props(default)] blocked: bool,
    on_select_date: EventHandler<String>,
    on_date_input_change: EventHandler<String>,
    on_submit_date_input: EventHandler<()>,
    all_tasks: Option<(bool, EventHandler<()>)>,
    steps: Option<DateSteps>,
    accessory: Option<Element>,
) -> Element {
    let all_selected = all_tasks.is_some_and(|(selected, _)| selected);
    let controls_class = if steps.is_some() {
        "rho-date-controls"
    } else {
        "list-controls"
    };
    let date_form = rsx! {
        form {
            class: "date-jump-form",
            aria_label: "日付へ移動",
            onsubmit: move |event| {
                event.prevent_default();
                if !blocked {
                    on_submit_date_input.call(());
                }
            },
            div { class: "date-jump-controls",
                input {
                    class: "date-jump-input",
                    r#type: "text",
                    value: date_input_text.clone(),
                    aria_label: "表示する日付",
                    aria_invalid: date_input_error.is_some(),
                    aria_describedby: date_input_error.as_ref().map(|_| "date-input-error"),
                    placeholder: "例: 6/18",
                    autocomplete: "off",
                    oninput: move |event| on_date_input_change.call(event.value()),
                }
                button {
                    class: "date-jump-submit",
                    r#type: "submit",
                    disabled: date_input_text.trim().is_empty() || blocked,
                    aria_label: "入力した日付を表示",
                    "→"
                }
            }
        }
    };
    rsx! {
        div { class: "date-navigation",
            nav { class: "date-pills", aria_label: "logical date",
                if let Some((selected, on_select_all)) = all_tasks {
                    button {
                        class: if selected { "date-pill is-selected" } else { "date-pill" },
                        r#type: "button",
                        aria_pressed: selected,
                        onclick: move |_| on_select_all.call(()),
                        "全て"
                    }
                }
                for date in dates {
                    button {
                        class: if date.selected && !all_selected { "date-pill is-selected" } else { "date-pill" },
                        r#type: "button",
                        aria_pressed: date.selected && !all_selected,
                        disabled: blocked,
                        title: date.logical_date.clone(),
                        onclick: move |_| {
                            if !blocked {
                                on_select_date.call(date.logical_date.clone());
                            }
                        },
                        "{date.label}"
                    }
                }
            }
            div { class: controls_class,
                if let Some(steps) = steps {
                    DateStepControls { steps, date_form, blocked }
                } else {
                    {date_form}
                }
                {accessory}
                if let Some(error) = date_input_error {
                    p { id: "date-input-error", class: "date-input-error", role: "alert", "{error}" }
                }
            }
        }
    }
}

#[component]
fn DateStepControls(steps: DateSteps, date_form: Element, blocked: bool) -> Element {
    let DateSteps {
        day,
        first_date,
        last_date,
        on_select,
    } = steps;
    let can_select =
        |date| !blocked && first_date.is_none_or(|first| date >= first) && date <= last_date;
    let previous = day.pred_opt().filter(|date| can_select(*date));
    let next = day.succ_opt().filter(|date| can_select(*date));
    let weekday = day.weekday();
    let displayed_day = day.format("%Y/%-m/%-d").to_string();
    rsx! {
        div { class: "date-stepper",
            button { r#type: "button", disabled: previous.is_none(),
                onclick: move |_| if let Some(date) = previous { on_select.call(date); },
                "前日"
            }
            {date_form}
            button { r#type: "button", disabled: next.is_none(),
                onclick: move |_| if let Some(date) = next { on_select.call(date); },
                "翌日"
            }
        }
        time { class: "rho-selected-date", datetime: "{day}", aria_live: "polite",
            "{displayed_day}("
            span { class: weekday_class(weekday), "{weekday_jp(weekday)}" }
            ")"
        }
    }
}

#[cfg(any(test, all(feature = "web", target_arch = "wasm32")))]
pub(super) fn project_date_buttons(
    dates: impl IntoIterator<Item = LogicalDateButton>,
    selected: Option<&str>,
) -> Vec<DateButtonViewModel> {
    dates
        .into_iter()
        .map(|date| DateButtonViewModel {
            selected: selected == Some(date.logical_date.as_str()),
            logical_date: date.logical_date,
            label: date.label,
        })
        .collect()
}

#[cfg(any(test, all(feature = "web", target_arch = "wasm32")))]
pub(super) fn saved_schedule_date_buttons<'a>(
    dates: impl IntoIterator<Item = &'a String>,
    today: Option<NaiveDate>,
    selected: &str,
) -> Vec<DateButtonViewModel> {
    use crate::client::date_buttons::scheduled_date_button;

    let dates = dates.into_iter().filter_map(|date| {
        let day = date.parse::<NaiveDate>().ok()?;
        Some(LogicalDateButton {
            logical_date: date.clone(),
            label: today.map_or_else(
                || date.clone(),
                |today| scheduled_date_button(day, today).label,
            ),
        })
    });
    project_date_buttons(dates, Some(selected))
}

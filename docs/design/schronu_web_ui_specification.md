# Schronu-web UI実装仕様

## 1. Summary

`schronu-web`を、localStorageに保持する複数の`work_sessions`と、予定・完了を切り替える一覧、オンデマンド全件のSchronu schedule、今日から14日間の負荷帯、今日から27日後までの繰返負荷集計を表示するDioxus single-page UIへ置換する。

WebセッションはSchronu本体のcurrent taskと独立させる。Schronuの`get_focus`は自動選定の内部実装としてだけ利用し、UI上の名称は「セッション」に統一する。

本仕様は[UI要件定義](./schronu_web_ui_requirements.md)の実装契約を定める。

## 2. 構成と責務

論理日の開始境界は`SchronuConfig.start_of_day_time`から解決する。coreとWebの`ServerSnapshot`は`start_of_day_minutes: u16`(0〜1439)を持ち、clientはこの値とJSTを使う。旧wire・view state・offline bundleでfieldが欠ける場合だけ360分へfallbackし、明示した範囲外の値は拒否する。work sessionごとに設定を複製しない。

同じlogical dateでも開始値が変わったsnapshotは、一覧・全件pagination・負荷の設定依存cacheを無効にする。旧設定の遅延応答を新設定へ適用しない。serverは初回service生成時に設定を保持するため、YAML変更後はserver再起動とWeb再読込を行う。offlineはbundleの保存基準を使い、同期前のepoch・操作IDを変更しない。

繰返はsourceの`repetition_day_start_time`で発生日時を決める。旧field欠落は06:00、新規sourceは作成時の開始設定を保存する。生成用の日付と表示horizon用の日付を混同せず、表示・集計・空き検索は現在設定を使う。保存済みtemplate時刻と旧stateの締切補完は維持する。過去のρと容量は現在設定で再計算し、当時値のarchiveは追加しない。

予測の28日窓は、締切日時を現在の開始設定で論理日へ分類して判定する。sourceの生成用論理日を直接比較しない。開始だけが窓内にあって締切の所属日が窓外の予測回は、この窓の展開対象に含めない。

| 層 | 責務 |
| --- | --- |
| Dioxus component | tab、button、card、一覧、error、持ち歩きロックbarの描画と利用者操作の受付。 |
| client state | `work_sessions`、snapshot、一覧mode、active modeのtagged一覧、全件取得状態、予定・全件・完了共通の検索文字列、処理中操作、1秒tick、持ち歩きロックを管理する。 |
| localStorage adapter | `work_sessions`、view state、mutation safety、持ち歩きロックの独立したversion付きstateを読込・検証・保存する。 |
| server function | wire DTOを検証し、専用workerへ型付きcommandを送る。 |
| Web operation worker | 1 thread上でWeb操作を直列実行し、environment、repository、free-time資源を所有する。 |
| Web controller service | application use caseを組み合わせ、snapshot、日付別一覧、全件schedule snapshotのpage、自動選定、記録、計測を記録する完了、計測を破棄する完了を提供する。 |
| application | schedule、focus選定、UUID指定実績加算、task完了のdomain操作を提供する。 |
| repository transaction | task treeの読込、変更、保存、rollback、状態不確実性の契約を維持する。 |

clientはCLI command文字列を生成・submitせず、型付きserver functionを呼ぶ。serverもCLI renderer出力をparseしない。

Webのタスク名・プロジェクト名・繰返名は、CLIの保存先directory名生成と共有する規則で、小文字の最初の`http`から行末までを表示時に除去する。除去した場合だけ末尾の空白を整え、空白だけになる場合は「(タスク名なし)」を表示する。確認文とARIA labelも同じ表示名を使う。保存名、入力値、検索・並び順、通信payload、リンク先は元の名前を保持する。

session cardのtask名はURLを確認できた場合だけ読み取り専用の「開」操作とする。`resolve_task_link(task_id)`はworkerを通じてtaskと親をたどり、CLIと共有する抽出規則で最初のURLを`Option<String>`として返す。clientは表示中のsessionごとにURLの有無を確認し、確認中、URLなし、取得errorではtask名を通常の文字にして「↗」を出さない。取得errorは元画面へ表示し、session tabへの再進入時に全sessionのURLを再確認する。session削除後の遅延応答は破棄する。URL確認済みのtask名をclickしたら保持したHTTP(S) URLを新tabで直接開き、空tabを先に作らない。popup拒否は元画面へ表示し、session、snapshotを変更しない。持ち歩きロックはこの読み取り操作を遮断しない。オフラインでは`OfflineBundle.task_links`を参照し、同じ新規タブ起動処理とエラー表示を使う。旧形式でURLが省略されているときは空のmapとして読み込む。

## 3. Data contracts

### 3.1 Wire primitive

- task ID: UUID文字列
- 時刻: Unix epoch millisecondsの整数
- 時間量: 秒の整数
- logical date: `YYYY-MM-DD`文字列
- 曜日・日付: serverのlogical dateを使用する
- 表示時刻: epoch millisecondsをbrowserで選択したtimezoneへ変換する

serverは日本時間(Asia/Tokyo)で稼働する。現在logical dateはserverの`ServerSnapshot.logical_date`を正とし、表示timezoneを使って再判定しない。

### 3.2 Success and error envelope

成功responseだけがpayloadと併せて次のsnapshotを返す。

```text
ServerSnapshot {
    start_of_day_minutes: u16, // 0..1439、旧payload欠落は360
    observed_at_epoch_ms: i64,
    logical_date: YYYY-MM-DD,
    buffer_seconds: i64,
}
```

`observed_at_epoch_ms`、`logical_date`、`buffer_seconds`は同じserver操作時刻を基準に算出する。clientはresponse受信時刻ではなく`observed_at_epoch_ms`を表示計算の基準とする。

`complete_session`の成功responseは`WebSuccess<Option<SessionTask>>`とする。`data`は共通`complete_task`が返す直接の親task情報とし、移行先がなければ`null`とする。

payloadを持つ成功responseは次の形とする。

```text
WebSuccess<T> {
    snapshot: ServerSnapshot,
    data: T,
}
```

- `bootstrap`: `ServerSnapshot`
- `list_tasks`: `WebSuccess<Vec<ScheduledTaskRow>>`
- `list_completed_tasks`: `WebSuccess<CompletedTaskReport>`
- `list_all_tasks`: `WebSuccess<AllTaskPage>`
- `auto_session`: `WebSuccess<Option<SessionTask>>`
- `create_task`: `WebSuccess<CreateTaskResult>`。要求の`creation_day`は`today`または`seven_days_later`で、省略時は`seven_days_later`とする。serverの操作時刻における論理日を基準に作成日を決め、作成したUUIDと対象論理日の設定開始時刻のepoch millisecondsを返す。
- `record_session`: `WebSuccess<RecordSessionResult>`
- `complete_session`: `CompleteSessionResponse` (`WebSuccess<Option<SessionTask>>`のtype alias)

error responseは成功型とは別の次の形とし、snapshotまたは部分的な成功payloadを含めない。

```text
WebError {
    code: String,
    message: String,
    retry_advice: RetryAdvice,
    current_actual_work_seconds: Option<i64>,
}

RetryAdvice = Retry | ManualCheck
```

`WebError.code`はopenな文字列とする。既知codeは`schronu-web`の`web_error_codes`定数を使って生成し、誤記を防ぐ。`current_actual_work_seconds`は`actual_work_conflict`だけが設定し、それ以外ではwireから省略する。clientはfieldのない旧payloadと未知codeを受信してもdeserializeを失敗させず、`code`、`message`、`retry_advice`を保持する。wire上の`retry_advice`は`retry`または`manual_check`とする。clientはerror responseを受けても直前の`ServerSnapshot`、一覧、`work_sessions`を置換しない。

Dioxus server functionの戻り値は次の二重`Result`とする。

```text
Result<Result<T, WebError>, ServerFnError>
```

内側はworkerまたはSchronuの操作が返すtyped `WebError`、外側はrequest、responseのserialize、network、server function contextなどのtransport `ServerFnError`を表す。clientは外側の失敗をcodeなしのtransport表示errorへnormalizeする。read操作のtransport失敗は再試行可能とするが、mutationではserver commitの成否が分からないため再試行不可とし、repositoryの手動確認を要求する。`worker_unavailable`はworker commandの送信失敗またはresponse channel切断だけに使用する。

### 3.3 Task DTO

セッション開始に必要なtask snapshotは次を持つ。

```text
SessionTask {
    task_id: UUID,
    task_name: String,
    estimated_work_seconds: i64,
    actual_work_seconds: i64,
    start_time_epoch_ms: Option<i64>,
    pending_until_epoch_ms: Option<i64>,
}
```

一覧の1行はschedule segmentを表し、次を持つ。

```text
ScheduledTask {
    task_id: Option<UUID>,
    task_name: String,
    estimated_work_seconds: i64,
    actual_work_seconds: i64,
    start_time_epoch_ms: Option<i64>,
    pending_until_epoch_ms: Option<i64>,
}

ScheduleOccurrence =
    Actual { task_id: UUID }
    | Projected { occurrence_key: String, source_task_id: UUID }

ScheduledTaskRow {
    task: ScheduledTask,
    display_task_name: String,
    advanceable_days: i64,
    occurrence: ScheduleOccurrence,
    schedule_start_epoch_ms: i64,
    schedule_end_epoch_ms: i64,
    deadline_epoch_ms: Option<i64>,
    deadline_label: String,
    misses_deadline: bool,
    task_display_kind: Fixed | Repetitive | NonRepetitive,
    deadline_display_kind: None | Overrun | Today | Future,
    is_leaf: bool,
    defer_plan: Option<DeferPlan>,
}
```

`advanceable_days`はserverでCLIと共通計算し、leafかつ相手待ちでない行だけを対象とする。実taskは`first_available_time`のlogical dateから`max(start_time, last_synced_time)`のlogical dateを引き、予測回は`scheduled_start`のlogical dateから`first_available_time`のlogical dateを引く。設定開始時刻区切りで計算し、非正値と対象外は0とする。混雑による実taskの配置遅延は含めない。Web clientは欠落fieldを0として読み、保存versionは変更しない。再取得で最新値へ更新する。

日付別と全件一覧のタスク名横scroll領域で、正の日数だけ「前N」バッジを表示する。予測行は「見込み」「前N」「タスク名」の順とし、列・操作を追加しない。背景`#f1f5f9`、枠`#cbd5e1`、文字`#475569`で種類色・締切警告色から独立させる。バッジとタスク名cellのaccessible labelで「N日前倒し可能」を伝える。完了一覧・セッションcard・負荷集計は変更しない。

日付別・全件・完了一覧の実task名は、共通の`TaskIdCopyButton`で描画する。既存の分類色・太字・横scroll・バッジを維持し、表示名を含む「タスクIDをコピー」のaccessible labelとfocus表示を持つ通常のbuttonとする。親taskも対象とし、`Projected`行は従来どおり通常の文字で描画する。copyは持ち歩きロックと独立したbrowser内の操作とし、server request、session変更、localStorage保存を行わない。session cardの名前によるURL表示は維持する。

`CopyTaskIdProvider`は画面全体で共有するcopy処理と通知を提供する。click handlerからClipboard APIの`writeText`を開始し、渡す文字列は実taskの`task_id`だけとする。成功時は「タスクIDをコピーしました」を1,500ms、API未対応・権限拒否などの失敗時は「タスクIDをコピーできませんでした」を4,000ms表示する。通知は画面下部の固定位置に置き、pointer eventやfocusを奪わず、layoutを動かさず、`role="status"`のpolite live regionで読み上げる。各操作に世代を付け、古い完了応答や消去timerが最新の通知を上書きしない。代替copy方式やmodalは追加しない。

実task行は`Actual`と`task_id: Some`を持つ。先送り先の空きがあれば`defer_plan: Some`、なければ`None`とする。繰り返し予測行は`Projected`、`task_id: None`、`defer_plan: None`とし、`occurrence_key`は繰り返し元UUIDと基準deadline epoch millisecondsから安定生成する。

繰り返し予測は28日窓内にある同じ繰り返し元の全実体回を起点に展開する。正確なdeadlineが実体回または別起点の予測回と一致する場合は重複生成せず、実体回を優先する。

完了一覧の1行はtaskの完了時点の全情報を次の型で返す。

```text
CompletedTaskRow {
    task_id: UUID,
    task_name: String,
    project_name: String,
    completed_at_epoch_ms: i64,
    actual_work_seconds: i64,
    estimated_work_seconds: i64,
    task_display_kind: Fixed | Repetitive | NonRepetitive,
}

CompletedTaskReport {
    rows: Vec<CompletedTaskRow>,
    total_actual_work_seconds: i64,
    available_seconds: i64,
    recorded_percentage: Option<i64>,
}
```

`DeferPlan`は`mode: Normal | DeadlineLimited | RoutinePeriod`と希望延期epoch millisecondsを必ず持つ。`DeadlineLimited`だけが実効延期epoch millisecondsを、`RoutinePeriod`だけが反復日数を持つ。planはserverが一覧生成時に算出し、clientは再計算しない。

`is_leaf`はwire互換のため名称を維持するが、task tree上の`child_ids`の空否ではなく、schedule計算結果の`ScheduledTaskView.rank == 0`を表す。rank 0は未完了の子を持たないtaskである。セッション追加可否は`is_leaf`と実taskであることの両方で判定する。日付別の先送りは`is_leaf`にかかわらずtask UUIDと`defer_plan`を持つ実taskに許可し、予測行では常に操作を描画・dispatchしない。

同じoccurrenceが複数segmentに分かれる場合、actualは同じ`task_id`、projectedは同じ`occurrence_key`を持つrowを複数返してよい。serverは`get_schedule`の結果を開始時刻昇順に安定sortする。

全件一覧の1行とpageは次を持つ。

```text
AllTaskRow {
    task: ScheduledTask,
    display_task_name: String,
    advanceable_days: i64,
    occurrence: ScheduleOccurrence,
    segment_index: usize,
    schedule_date: YYYY-MM-DD,
    deadline_epoch_ms: Option<i64>,
    deadline_label: String,
    misses_deadline: bool,
    task_display_kind: Fixed | Repetitive | NonRepetitive,
    deadline_display_kind: None | Overrun | Today | Future,
    is_leaf: bool,
}

AllTaskPage {
    rows: Vec<AllTaskRow>,
    next_cursor: Option<String>,
}

ListAllTasksRequest {
    cursor: Option<String>,
}
```

負荷取得は現在logical dateから13日後までを次の型で返す。空日もrowを持ち、`logical_date`は昇順かつ連続する。各秒数はCLI`帯`と同じ計算規則とする。

```text
BandDay {
    logical_date: YYYY-MM-DD,
    accumulated_rho_diff_seconds: i64,
    accumulated_free_diff_seconds: i64,
    durations: BandDurations,
}

BandDurations {
    unavailable_seconds: i64,
    elapsed_seconds: i64,
    repetitive_seconds: i64,
    non_repetitive_seconds: i64,
    rho_leeway_seconds: i64,
}

LoadData {
    band_days: Vec<BandDay>,
    routine_load: RoutineLoadReport,
}

RoutineLoadReport {
    start_date: YYYY-MM-DD,
    end_date: YYYY-MM-DD,
    horizon_day_count: u64,
    full_day_available_seconds_by_date: BTreeMap<YYYY-MM-DD, i64>,
    rows: Vec<RoutineLoadRow>,
}

RoutineLoadRow {
    project_task_id: UUID,
    project_name: String,
    routine_task_id: UUID,
    routine_name: String,
    repetition_interval_days: i64,
    total_work_seconds: i64,
    occurrence_day_count: usize,
    average_work_seconds: Option<i64>,
    peak_date: YYYY-MM-DD,
    peak_work_seconds: i64,
    work_seconds_by_date: BTreeMap<YYYY-MM-DD, i64>,
}
```

`load_band`は`WebSuccess<LoadData>`を返す。serverはscheduleを1回だけ計算し、14日帯と今日から27日後までの28日繰返負荷を同じsnapshotへ格納する。繰返負荷はCLI`荷`と同じapplication層の集計を使い、同一日の複数segmentを`work_seconds_by_date`へ合算する。実taskのsegmentはrepository上のtaskから最寄りの繰返間隔を持つ祖先へ、予測segmentは内部synthetic IDを検索せず`source_task_id`が指す繰返元task自身へ帰属させる。開始日と27日後を含み、28日後以降を除外する。Web read modelは同じscheduleと既存の全日free-time helperを使って28 logical datesを1回走査し、`busy_time_slot`、`end_of_day_offset_minutes`、DSTを反映した`full_day_available_seconds_by_date`を生成する。このmapは今日もlogical date全体を対象とする。今日の日付指標と今日を含む曜日指標は、同じresponseの帯が持つ利用不可と経過済みを24時間から除いた残り可処分秒数を今日の分母にし、曜日指標では他の同曜日日の全日容量と合算する。帯が欠落する旧responseでは全日容量へfallbackする。既存の`peak_date`と`peak_work_seconds`も情報量と旧wire互換性のため保持するが、現行のCLIとWebでは表示しない。rowは28日合計降順、同値ではプロジェクト名、繰返名、繰返UUIDの順で安定化する。

`horizon_day_count`、`average_work_seconds`、2つの日付別mapは追加fieldとする。旧payloadでmapが欠落する場合はserver DTOとclient wireの双方で空mapとして復元し、clientはmapと範囲選択を表示しない。旧8日payloadで既存の追加fieldが欠落する場合、clientは`horizon_day_count`を8として補い、平均秒数を`total_work_seconds / occurrence_day_count`で求める。`peak_date`と`peak_work_seconds`は新payloadから削除しない。

オンラインの負荷3タブの「更新」は、選択中の予定・完了・「全て」の一覧を再取得する。「全て」はカーソルなしで開始する。既存の一覧取得が終了したら `load_band` を1回実行し、その終了後に共有日が対象範囲内なら `rho_history` を1回実行する。初回・背景更新と全件取得に続く通信は背景で行い、利用者起点の日付別更新は全面待機を用いる。途中失敗でも残りの取得へ進み、各取得のエラーは先行処理のエラーを上書きしない。新規更新で無効になった応答と重複応答は無視する。

負荷画面内は「ρ推移」「日別負荷」「繰返負荷」の順に表示し、開くたびに通常モードでは「日別負荷」、オフラインモードでは「ρ推移」を初期選択する。負荷3タブの表示切替はlocal stateで行う。日別負荷の見出しは「今日から14日の負荷」、繰返負荷の取得後の見出しは`horizon_day_count`を使った「今日からN日の負荷」(通常28日)とし、未取得では「繰返負荷」とする。両表示はshellの上下余白とtoolbar・表示切替の位置と高さを共通にし、切替で上部を移動・折返しさせない。3タブの「更新」は共通の `.load-toolbar` の右端に置き、ボタンと内側のspanに `.load-refresh` の通常・コンパクト表示のスタイルを適用する。オフラインでは非表示にする。繰返負荷は月曜始まりの7列mapを全体表の上へ置き、先頭・末尾の範囲外cellを空欄にする。日付cellは日付、`繰返負荷 - 可処分時間`の符号付き差分、`繰返秒数 / 可処分秒数`の最寄り整数%を3行で表示する。超過は`+H:MM`、余裕は`-H:MM`、一致は`0:00`とし、分未満を切り捨てる。今日の分母は帯の`利用不可`と`経過済み`を24時間から除いた残り可処分秒数、未来日は全日可処分秒数とする。濃度だけを100%で飽和させ、日付の100%未満は繰返秒数と可処分秒数から得た未丸めの負荷率rに対するr/(1-r)を0〜100の赤い濃度へ飽和させ、曜日見出しの100%未満は`--surface-muted`の中立背景を維持し、どちらも100%以上は`--red-dark`の濃赤背景と白文字へ切り替える。0容量では差分を表示して割合文字を`--`とするが、日付cellは超過色を適用する。曜日見出しと日付選択後の表は0容量を`--`表示のままとする。曜日見出しは同じ曜日4日分の繰返秒数を、今日を含む場合は今日の残り可処分秒数と他の日の全日可処分秒数の合計、今日を含まない場合は4日分の全日可処分秒数の合計で割る。

初期の全体表は「間隔 / 28日合計 / 通常比 / 発生日数 / 1日平均 / プロジェクト・繰返」の6列とする。曜日表はその曜日に負荷を持つ繰返だけを「間隔 / 曜日平均 / 通常比 / 可処分時間比 / 発生 / プロジェクト・繰返」で表示し、曜日平均を4日で割り、発生を`4回中N回`とする。日付表は当日に負荷を持つ繰返だけを「間隔 / 当日時間 / 通常比 / 可処分時間比 / 標準偏差 / プロジェクト・繰返」で表示し、今日だけは見出しとARIA labelを「残り可処分時間比」とする。曜日・日付表は選択範囲の作業秒数降順、同値はプロジェクト名、繰返名、繰返UUID順とする。行選択は該当繰返の発生日を強調し、再選択または「全体」で解除する。これらはcomponent local stateだけで処理し、server effect、localStorageを変更しない。割合計算はoverflowしない整数演算を使う。日付buttonの操作高は40px以上とし、ARIA labelへ日付、繰返負荷との差、割合、選択状態を含める。表とmapは320px幅でpageを横overflowさせず、名前cell内だけを横scroll可能にする。

日付別の予測は既存の繰返負荷responseの `forecast_by_date` に追加する。値は平均残り秒数 `mean_remaining_seconds`、分散の秒二乗 `variance_seconds_squared`、見積補完回数 `estimated_occurrence_count`。旧payloadの欠落は空mapとして扱う。実体は今回taskのUUID、予測は既存の発生keyで区別し、設定した開始境界(既定06:00)で区間を分ける。保存実績2回以上では平均と標本分散を使い、実体の平均から記録済み実績と完了部分の実績(0秒なら見積)を引いて0を下限とする。複数日にまたがる回の平均は予定残り秒数の比で、分散はその比の二乗で配分する。実績2回未満は予定残り秒数を固定値として加える。各回を独立と仮定して合算する。

日付選択に対応する繰返負荷では、削減候補行の直後に予測欄を常に表示し、「統計的平均実績時間」と枠に続けて日付別分散の平方根を標準偏差として表示し、それぞれ `HH:MM`、「超過確率(繰り返しタスク)」は整数%とする。今日の枠は既存の残り可処分時間、将来日は既存の全日可処分時間とし、単発予定の時間は控除しない。今日の残り枠が欠落した場合は枠と確率を `—` とする。分散0では平均が枠を厳密に超える場合だけ100%とし、対象0件では平均と超過確率は0。曜日・全体の選択および選択日付の予測が欠ける場合は4項目を `—` とする。4列の配置と補完件数1行分の高さを全範囲で確保する。各項目は見出しと値の2行をsubgridで共有し、最も高い見出しに合わせて値の上端を揃える。

両負荷画面の超過確率は百分率の小数部を切り捨てる。残り枠が非負で予測分散が正なら、正規分布の超過確率は有限の枠で100%に達しない。数値近似が整数の境界に丸まる場合も、枠が平均を超える側は最大49%、平均以下の側は50〜99%とする。平均と枠が一致すると50%、0%以上1%未満は0%と表示する。表示する整数%で色を選び、50%未満を `--green-dark`、50%以上を `--red` とし、両色を余差累の配色と揃える。未算出の `—` は通常色とする。色と下限%の組は共通の降順テーブルで管理する。

日付別の繰返明細の「標準偏差」は、繰返元の完了実績の標本標準偏差を分未満切り捨ての `HH:MM` で表示する。実績2件未満や旧payloadの欠落は `—` とする。見出しを押すたびに秒単位の標準偏差降順と既定順を切り替える。降順では欠落を末尾に置き、同値は既定順を保つ。降順時は下向き矢印と `aria-sort="descending"` を付ける。並び順の選択は日付間で保持し、全体・曜日には適用しない。

通常比はapplication行、server DTO、client wireの`historical_mean_difference_seconds_by_date`で輸送する。日付keyは既存mapと同じlogical date、値は符号付き秒数で、欠落は比較不能、明示的な0は差なしを表す。旧payloadでは追加mapを空mapとして補完し、旧見積との差分fieldは読み込まない。新fieldの欠落だけで28日mapや既存負荷をfallbackさせない。実segmentのtaskから最寄りの繰返親とその直下の今回taskを求め、今回task自身の見積秒数、未完了の子孫の見積秒数、完了済みの子孫の実績秒数をchecked加算し、繰返元の保存済み実績平均を減算する。子孫が`Status::Done`なら生の`actual_work_seconds`を使い、実績0秒も0秒として扱う。別の繰返親とその子孫は除外する。親自身の見積もりは子の合計ではなく自身の作業時間として加算する。比較はrepository snapshotの値を使い、今回task自身と未完了の子孫の実績、segment時間へ置き換えない。今回taskのUUIDごとに合計をcacheし、同じ回を再走査しない。日付ごとに今回taskのUUIDを照合し、同一回の複数segmentと子孫segmentを重複計算しない。複数日でも同一回の差を各日に載せる。複数回が同日にある場合、予測segmentが含まれる場合は比較値を載せない。加算・減算overflowは既存の`RoutineLoadCalculationOverflow`として返す。 保存済み実績が0件の場合は `—` とする。

日付別projectionだけが比較値を採用し、曜日別・全体は常に`None`とする。通常比cellは共通componentで`format_signed_time`を使い、表示分数が正なら`--red`、負なら`--blue`、0なら通常色、欠落なら`—`を描画する。既存の列順を維持して先頭の数値列の直右に通常比を挿入し、fallback表も6列にする。desktopの通常比列は5rem、46rem以下では13%とし、既存の数値4列の割合は維持して名前列を45%から32%へ調整する。表全体は横scrollさせず、名前cell内だけを横scroll可能にする。通常比の追加でmapの差分、並び順、行選択、通信、localStorageは変えない。



単発バッファのON/OFFを日別負荷に表示する。localStorageの `schronu_web.single_task_buffer.v1` に `true` / `false` を保存し、欠落・不正値・読取失敗時はONにする。保存失敗時も画面に反映し、保存失敗を表示する。日付別の繰返合成分布を既存の負荷responseから取得し、clip前の `24h - 利用不可 - 経過済み - 単発 × (1 + 係数)` を超える確率を整数%で表示する。係数はONで0.30、OFFで0。枠の減算と負値判定は0.1秒単位の整数で行い、非負の枠だけを秒の浮動小数点に変換する。これにより30%を掛けた際の中間丸めで、平均と一致する枠が平均を超えるのを防ぐ。予測欠落は `—`、枠が負なら100%、分散0なら厳密に超える場合だけ100%とする。切り替えで確率だけを更新し、追加通信は行わない。

14日帯ではserverはCLIと同じくtaskがある日だけ累積計算を進め、表示のために補う空日は直前の累積値を保持する。前倒し可能量にはsegment秒数ではなくCLIと同じtask見積秒数を用いる。clientは上記5区分を順に24時間へclipし、残りを空きとして表示する。Webの帯色は繰返を明るい青`#60a5fa`、余差を深緑`#166534`、空きを明るい緑`#4ade80`とし、CLIの帯categoryのANSI配色は維持し、余差累0だけを黒(0)にする。当日だけはclip済みの`24時間 - 利用不可 - 経過済み`を残り容量とし、clip済みの繰返、単発、余差、空きをその容量に対して再正規化した「残り枠」barを1日全体barの上へ表示する。残り容量0では全segment幅を0とする。各bar直下には同じ超過秒数を表す赤いレール領域を常時確保し、差が0以下なら透明の幅0、正値では最小2pxの右寄せ表示とする。1日全体は`min(超過 / 24時間, 1)`、当日の残り枠は残り容量が正なら`min(超過 / 残り容量, 1)`の幅とし、残り容量0かつ超過ありは満幅とする。レールは装飾としてassistive technologyから隠し、正確な超過時間は既存のrow ARIA labelで保持し、超過数値列は表示上限内で示す。共通見出しは「日付 / 余差累 / 超過 / 時間内訳 / 失敗」とし、rowは日付、数値2列、帯、失敗確率の順に同じgrid列へ配置する。日付と括弧を含む曜日は1行とし、「今日」と「一覧を見る」は表示しない。日付列は64px、380px幅以下では60px、余差累と超過は6ch、失敗確率は4.5chとする。表示値は±99:59を上限とし、丸め前の実値はARIA labelへ保持する。括弧を含む(土)は`--blue`、(日)は`--red`とする。余差累は既存の符号付き`HH:MM`、超過はclip前の利用不可・経過済み・繰返・単発の合計から24時間を引いた差とし、正は`HH:MM`、負は`-HH:MM`、一致は`0:00`を表示する。負値の絶対値は帯の余差と空きの合計に等しい。丸め前の秒数の正値を赤、負値を`--green-dark`の緑、余差累と超過の0を`--load-zero`の灰色(#9ba59f)の0を緑とする。日付rowのARIA labelには余差累とその符号付き値、上限適用前の超過の差(負値には「マイナス」を付け、端数の秒も示す)、当日の残り容量と4区分を含める。負荷viewは内容に応じた高さとし、固定viewport高や固定8行の配分を使わない。`.load-days`内を日付に基づく月曜始まりの`.load-week`へ分ける。週内の行間は通常5px、compact時2pxとし、週同士はそれぞれ13px、10pxの間隔とする。追加の8pxは全画面サイズで一定とし、先頭が月曜の場合も上端には余白を追加しない。日別負荷の先頭日から7日後のrowの直前に、高さ16pxの行を1つ置く。行内は左寄せのlabelと濃いグレーの3px線を横並びにする。labelは読み上げ可能なtextとし、オンラインでは「7日後以降」、オフラインでは「7日後以降は予定の保存範囲外」と表示する。7日後のrowが月曜の場合は既存の週の余白に続けて次の週の先頭に置く。`.load-week`は`grid-auto-rows: auto`とし、通常のrowは48px以上、viewport高60rem以下では未来日34px以上、当日40px以上とする。当日の帯は上が残り枠、下が1日全体で、両者の間隔は4pxとする。残り枠の「残り」と容量は保持し、1日全体captionと`24:00`は全画面高で表示しない。60rem以下ではtoolbar、凡例、表示切替、rowをcompact化する。更新時刻は画面へ表示せず、更新buttonのARIA labelだけに保持する。更新buttonは44px以上の操作高と44×26pxの外観を分ける。凡例は11pxの文字と8×7pxのswatchで1行にし、幅380px以下では4列2段へ戻す。負荷表示中のshell余白は上8px、下はbottom navigationとsafe areaに8pxを加えた高さとする。compact時の幅381px以上の日別負荷は下余白の追加分を3pxとする。幅380px以下では下部navigationの折返しに備え、下余白の追加分を32pxへ戻す。Google Pixel 7 Proを想定した縦向きの検証viewportは412×760 CSS pxとする。日別負荷の取得成功時は、単発バッファのON/OFFどちらでも、凡例1行、14日分の全行、下部navigationを重ねずに縦横のscrollなしで表示する。高さが足りない場合やinline error表示中もrowを重ねずpage全体の縦scrollを許可し、内部scroll領域は追加しない。下部の日付範囲・日数summaryや日数切替は表示しない。負荷dataはlocalStorageへ保存しない。

`segment_index`は`get_schedule`の実task・予測occurrenceを含む全segmentに対する0始まりの連続indexとし、同一occurrenceの複数segmentと対応順を保持する。`schedule_date`は共有logical date helperがsegmentごとに算出する。`deadline_label`、`misses_deadline`、2種類の表示分類、`is_leaf`は日付別read modelと同じserver helperで確定する。`display_task_name`はapplication層がCLIと同じ共通関数で生成し、`total_work_seconds > scheduled_work_seconds`の場合だけ、両秒数を個別に分へ切り上げた`<segment分/total分>`を正規task名へ直結する。日付別・全件のclientはこの表示名を再計算・再整形せず共通`ListRowViewModel`へ投影し、task名cellとそのARIA labelだけに使用する。検索、セッション保存、先送り確認、操作labelはprefixを含まない`task.task_name`を使用する。旧保存payloadで`display_task_name`が欠落する場合だけ正規task名へfallbackし、clientで分割表示を再生成しない。保存済み日付別viewの旧payload由来で`deadline_display_kind == None`かつ`misses_deadline == true`なら`project_list_rows`だけが`Overrun`として表示する。保存しないlive全件行の`project_all_task_rows`は矛盾値も含めserver分類を無変換で保持する。task分類の欠落は`NonRepetitive`とする。全件行は先送りplanを持たず、clientはcursorをopaqueな文字列として扱う。row keyはactual task IDまたは予測`occurrence_key`にsegment timingまたは`segment_index`を組み合わせる。

日付別、全件、完了は同じtask分類class契約を使う。task名は固定をCLIのANSI 256色127に相当する濃いマゼンタ`#af00af`、繰返`#0069c2`、単発`#a44a00`とし、締切は超過`#c33d43`、当日`#9a5a00`、将来`#196846`とする。serverは実task IDから固定、継承した繰返、単発の優先順で共通分類し、予測行はrepository検索を行わず繰返として扱い、clientは再分類しない。完了一覧のadditiveな`task_display_kind`がない旧payloadは`NonRepetitive`へfallbackする。予測行はtask名の前に`見込み`badge、後ろに`元: <source_task_id>`を表示し、actionableなtask IDを持たない。セッション追加・先送りはdispatchせず、スキップだけ生成元と回の識別でdispatchする。`is_leaf`は予定・全件の太字と実taskのセッション追加可否だけを担い、予測行の操作可否には使わず、親rowにもtask分類色を付ける。CLIのicon・諦め候補色、セッションcardのtask名、dark modeはこの契約の対象外とする。

### 3.4 localStorage schema

keyは`schronu_web.work_sessions.v1`とする。valueはversion付きobjectとし、配列だけを直接保存しない。

```json
{
  "version": 1,
  "work_sessions": [
    {
      "task_id": "UUID",
      "task_name": "task name",
      "started_at_epoch_ms": 1788565500000,
      "estimated_work_seconds_at_start": 900,
      "actual_work_seconds_at_start": 300,
      "start_time_epoch_ms": 1788645600000,
      "pending_until_epoch_ms": 1788732000000
    }
  ]
}
```

`start_time_epoch_ms`と`pending_until_epoch_ms`はセッション開始時のtask snapshotから保持する任意fieldで、欠落・nullは情報なしとする。旧version 1を引き続き復元し、fieldがないことによる追加通信や保存は行わない。親への引き継ぎと一覧・自動開始の全経路でDTOからwire、WorkSessionへ同じ値を渡し、再開時にも保持する。

`buffer_credit_start_epoch_ms`は任意の相殺開始epochで、欠落・nullなら従来の開始時刻を使う。完了実績競合からの「計測を再開」で開始時刻を補正する際、初回clickまでに相殺対象外だったmillisecondを補正後の開始時刻へ加えて保存する。これにより前倒し分を後から相殺しない。versionは1を維持し、通常開始・親への引き継ぎ・「計測を破棄して再開」では設定しない。値が開始時刻より前または変換不能なepochなら不正entryとして扱う。

cardの`future_pending_date_label`はbrowserの現在時刻と保存した`start_time_epoch_ms`、`pending_until_epoch_ms`を、日本時間で設定した開始境界(既定06:00)のlogical dateへ変換して判定する。開始日が今日より後なら開始日の`YYYY/MM/DD 開始可能`を優先する。それ以外で保留期限日が今日より後なら保留期限日の`YYYY/MM/DD 着手予定`を使う。どちらも該当しなければ通常表示とする。旧sessionで開始時刻がない場合は従来のpending情報だけで判定し、自動補完は行わない。情報なし・変換不能な予定日時はその判定から除外し、現在日時が変換不能なら通常表示とする。両labelともtask名の直下へ括弧なしで表示し、`session-card is-future-pending`を付ける。背景は`--session-future-surface`(`#fff7e7`)、左線とlabelは専用の`--session-future-accent`(`#9a5a00`)とし、超過時間の赤やprogress barの色と区別する。`2027/01/01 01:00`は`2026/12/31`、`2027/01/01 06:00`は`2027/01/01`となる。既存tickで日付を再判定し、開始日になると保留期限に応じて「着手予定」へ切り替えるか注意表示を解除し、「着手予定」は保留期限日になると注意表示を解除する。この判定のlogical date変換をbufferの未送信進捗区間と共通化する。DTO・server API・作業の計測・server通信・task更新・操作guardは変えない。

読込規則:

1. keyがなければ空配列とする。
2. top-level JSONのparseまたはschema検証に失敗した場合、memory上は空の`work_sessions`とし、warningを表示する。元のkeyは削除・上書きせず、そのpage lifetimeではstorageをwrite blockedとして扱う。
3. `version`が1以外の場合、内容を解釈せず、memory上は空の`work_sessions`とし、warningを表示する。将来versionのdataを失わないよう、元のkeyは削除・上書きせず、そのpage lifetimeではstorageをwrite blockedとして扱う。
4. version 1の個別entryでUUID不正、空のtask名、負の見積・実績、不正なepochがある場合、そのentryだけを除外し、valid entryは採用する。同一UUIDの2件目以降も不正entryとして除外する。
5. 個別entryを除外した初期化時点ではkeyを書き換えない。利用者が次にセッション追加・破棄などのlocal state変更を成功させた時、memory上のvalid entryだけをversion 1として1回で保存する。
6. いずれの復旧経路でもwarningを表示し、task更新を行わず、`bootstrap`を中止しない。
7. storageがwrite blockedでない通常のstate変更では、採用済みの全`work_sessions`を1回で書き戻す。write blockedまたは保存失敗の場合はmemory上の直前stateを維持し、手動でkeyを確認してreloadするようwarningを表示する。

`repository_state_uncertain`の再送防止状態は、`work_sessions` schemaを拡張せず、別keyの`schronu_web.mutation_safety.v1`へ保存する。

画面復元状態は別key `schronu_web.view_state.v1`へversion 3として保存する。最後に成功した`ServerSnapshot`、`ListMode`、logical dateと全rowを`Scheduled`または`Completed`でtaggedにしたactive一覧、選択tab、予定・全件・完了共通の検索文字列、日付入力文字列を1 objectとしてatomicに置換し、空一覧も有効値とする。行のキャッシュがない場合は任意の `selected_logical_date` で選択日を保存する。version 2は`Scheduled`として読み、次回保存でversion 3へ移行する。保存済みの選択tab名が現行のtabに存在しない場合は`Session`へ復元し、他の保存値を維持する。tab名が文字列でない場合は不正な画面状態として扱う。version 1、JSON破損、未知version、不正snapshot・row、read/write失敗は元valueを変更せず画面状態全体を復元しない。warningを表示して通常のbootstrapと一覧取得を行い、`work_sessions`、mutation safety、持ち歩きロックの保存やserver mutationはwrite-blockしない。「全て」の選択、`AllTaskRow`、取得状態、cursorは保存せず、reload時は未取得とする。通信中state、error、確認dialogも保存しない。

`Actual`では`occurrence`と`task.task_id`のUUIDが一致することを検証し、`defer_plan`は値がある場合に検証する。version 2の旧`ScheduledTaskRow`に`occurrence`がない場合は`LegacyActual`として復元し、既存`task.task_id`と`defer_plan`の両方を必須として検証する。新しい予測行は`Projected`、`task_id: None`、`defer_plan: None`の組だけをvalidとする。`occurrence_key`は`<source UUID>:<deadline epoch milliseconds>`のcanonical形式とし、source UUID、keyのUUID、行の`source_task_id`を一致させ、deadlineが有効なepoch millisecondsかつ行の`deadline_epoch_ms`と一致しなければview state全体を復元しない。

```json
{
  "version": 1,
  "mutation_blocked": true,
  "committed_task_ids": ["task UUID"]
}
```

このkeyが存在しない場合、またはversion 1の`mutation_blocked`が`false`の場合だけmutation可能な初期状態とする。`committed_task_ids`はserver commit成功後にlocal session削除だけが失敗したtask UUIDを保持し、省略された既存dataは空配列として読み込む。未知version、JSON不正、schema不正は安全側へ倒し、mutation blockedとして復元する。

`record_session`または`complete_session`の送信前に、`mutation_blocked: true`をstorage-firstで保存する。保存失敗時はrequestを送信しない。成功、またはserverが未commitと確定できるerror responseの受信後、ほかに応答待ちのmutationがなく、repository状態も確定している場合だけ`false`へ戻す。browser crash、transport切断、`repository_state_uncertain`では`true`を残し、reload後も全mutationを停止する。解除はrepositoryを手動確認する明示操作だけが所有し、通常のread成功、session破棄、reloadでは解除しない。server commit後にlocal session削除だけが失敗している場合はtask UUIDを`committed_task_ids`へstorage-firstで追加し、reload後も再送とbuffer補正の対象外にする。明示解除は該当sessionを`work_sessions`からstorage-firstで削除してからmarkerと`committed_task_ids`を解除する。session削除に失敗した場合はmarkerを解除しない。session削除後のmarker解除に失敗した場合もblocked状態を維持するが、該当sessionは既に永続層から消えているため二重送信できない。transportまたは`repository_state_uncertain`由来の未確定sessionは、手動確認結果に基づく再操作のため残す。

持ち歩きロックは`MutationSafetyState`とは目的と解除条件が異なるため、独立した`CarryLockState`とkey `schronu_web.carry_lock.v1`を使用する。

```json
{
  "version": 1,
  "enabled": true
}
```

- keyがなければ通常モードとする。version 1の正常値は`enabled`を復元するが、一時許可の期限は保存せず、`enabled: true`のreload後はロック状態とする。
- JSON・schema不正、未知version、読込失敗はwarning付きのロック状態とし、元のvalueを削除・上書きしない。
- 有効化はmemory-firstとし、保存に失敗しても現在のpageではロックを維持し、reload後に維持できない可能性をwarning表示する。
- 通常モードへの復帰はstorage-firstとし、`enabled: false`の保存成功後だけmemory stateを通常モードへ変える。保存失敗時はロックを維持する。

## 4. Server operations

専用workerは`bootstrap`、`list_tasks`、`list_completed_tasks`、`list_all_tasks`、`load_band`、`auto_session`、`defer_task`、`record_session`、`complete_session`の9 commandを順番に処理する。workerへの送信順が実行順となる。

cursorなしでrepositoryを読むcommandでは`operation_now`を1回だけ取得し、その時刻でrepositoryを`sync_clock`してからapplication操作とsnapshot生成を行う。`list_all_tasks`の継続pageは保存済みsnapshotだけを読む。実績を変更するcommandは、sync済みrepositoryへ変更を適用した後に同じ`operation_now`を基準としてscheduleを再生成し、更新後実績をbufferへ反映する。

### 4.1 `bootstrap`

- 入力: なし
- 成功出力: `ServerSnapshot`
- task dataは変更しない。

### 4.2 `list_tasks(date)`

- 入力: `logical_date: YYYY-MM-DD`
- 成功出力: `WebSuccess<Vec<ScheduledTaskRow>>`
- 指定日のscheduleを取得し、開始epoch milliseconds昇順で返す。
- 指定日を曜日へ変換してCLIの`全 曜日`文字列を実行する実装にはしない。
- task dataは変更しない。

### 4.3 `list_completed_tasks(date)`

- 入力: `logical_date: YYYY-MM-DD`
- 成功出力: `WebSuccess<CompletedTaskReport>`
- 指定logical dateの設定した開始時刻から翌日の設定開始時刻未満に完了したtaskを完了時刻昇順で返す。
- 完了taskの実績0秒は見積時間を有効実績としてrowと合計へ反映する。選択日がserver観測時刻のlogical dateなら、当日のschedule segmentを持つTodo/Pendingの実taskをUUIDで重複排除し、生の`actual_work_seconds`合計を`in_progress_actual_work_seconds: Some`で返す。過去日と明示した未来日は`None`とする。完了実績と進行中実績の合計を`total_actual_work_seconds`とする。選択日が現在logical dateなら設定した開始時刻から`min(server観測時刻, 日次終端)`まで、それ以外は設定した開始時刻から日次終端までの`busy_time_slot`を除いた利用可能秒数を返す。実績合計をこの利用可能秒数で割って四捨五入した整数%を返し、利用可能時間0秒では記録率を`None`、100%超過は上限なしとする。
- task dataは変更しない。

### 4.4 `list_all_tasks(cursor)`

- 入力: `cursor: Option<String>`。初回は`None`、継続時は直前responseの`next_cursor`を加工せず送る。
- 成功出力: `WebSuccess<AllTaskPage>`。
- 初回requestだけrepositoryを同期して`get_schedule`を1回実行し、全実task segmentの行と同時点の`ServerSnapshot`を確定する。500行を先頭pageとして返し、残りがある場合だけsnapshotを保存して`next_cursor`を返す。500行以下なら保存しない。
- cursorはserver内部で`UUID:offset`として生成する。UUID、500行境界のoffset、保存snapshotが期待する次offset、行範囲を検証し、skip、replay、形式不正、解放済みまたはeviction済みsnapshotを拒否する。
- 継続requestは保存済みの行と`ServerSnapshot`だけをsliceし、repositoryとscheduleを再読込しない。最終page返却時にsnapshotを解放する。
- 未完了snapshotは最大8個を開始順のFIFOで保持し、9個目の初回requestでは最古を破棄する。以後、そのsnapshotのcursorは`invalid_cursor`となる。
- cursorはclientにopaqueであり、失効時の再試行は必ず`cursor: None`から新しいsnapshotを開始する。
- task dataは変更しない。

### 4.5 `auto_session`

- 入力: `max_minutes: Option<i64>`。空欄は`None`、正の整数は`Some`として送る。不正な入力はclientで送信せず、serverも0以下と秒換算できない値を拒否する。
- 成功出力: `WebSuccess<Option<SessionTask>>`
- `None`ではapplicationの`get_focus`相当の選定を呼ぶ。`Some`ではCLIの`全 <分数>`と共通のapplication選定関数を呼び、着手可能な実taskの葉で相手待ちを除き、現在logical date内に予定開始するtaskのうち、task全体の残作業時間が指定分数未満で最大のものを選ぶ。同値なら予定順の先頭とする。分割taskもtask全体の残作業時間で判定し、選定した実task全体のsnapshotを返す。いずれもcurrent taskの設定処理は呼ばない。
- 候補がなければ`None`を正常結果として返す。
- task dataは変更しない。

### 4.6 `defer_task`

clientは一覧rowの`defer_plan.mode`だけで操作を分岐する。`Normal`は最初のclickで送信し、`DeadlineLimited`は実効延期日時、`RoutinePeriod`は反復日数を行内表示して確定まで送信しない。確認表示とキャンセルでは通信しない。

入力は`DeferTaskRequest { task_id: UUID, selected_logical_date: YYYY-MM-DD, expected_plan: DeferPlan }`とする。applicationは `max(selected logical date, current logical date) + 1日` から、各日の設定開始時刻を含み、設定の日次終端と翌日の設定開始時刻の早い方を含まない範囲で、毎週固定の `busy_time_slot` を除いた最初の空き分を探す。日付別一覧では表示日ごとに希望時刻を1回計算して各実taskのplanに使う。対象日を含む7 logical datesに空きがなければ `defer_plan` を省いて一覧を返す。希望延期先が既存の`deadline - 見積時間 - 5分`以前なら`Normal`、それより後で直接の親に反復日数があれば`RoutinePeriod`、それ以外は`DeadlineLimited`とする。同時刻は`Normal`に含める。

`RoutinePeriod`ではCLI `W`と同様に、移動後の開始時刻が空いていれば、そのlogical dateの設定した開始時刻から開始までの最初の空き分を候補にする。開始が固定予定中なら、開始以降で期限上限までの最初の空き分を候補にする。日次終端後も範囲に含め、開始から期限上限までに空きがなければ `defer_plan` を省く。serverはtransaction内で最新の固定予定を読み込み、次周期の空きも含めてplanを再計算する。候補がなくなった場合や、mode、希望日時、実効日時、反復日数を含む `expected_plan` 全体と異なる場合は `defer_plan_changed` を返して保存しない。clientはmutation safetyを解除して選択日の一覧を再取得する。一致時は`Normal`を希望時刻、`DeadlineLimited`を期限上限までPendingにする。`RoutinePeriod`は開始と締切を次周期へ移し、再計算した空き時刻を`pending_until`に設定する。`pending_until`が開始より前なら、開始時刻が着手の下限となる。変更は1回だけ保存し、current taskとWeb sessionは変更しない。

### 4.7 `record_session`

入力:

```text
RecordSessionRequest {
    task_id: UUID,
    started_at_epoch_ms: i64,
    ended_at_epoch_ms: Option<i64>,
    expected_actual_work_seconds: i64,
}
```

処理:

1. 1回だけ取得したserver操作時刻を`operation_now`とする。
2. `ended_at_epoch_ms`があればbrowserの終了操作click時刻、なければ旧client互換のため`operation_now`を計測終了時刻とする。
3. `floor((ended_at - started_at) / 1000)`を追加実績秒とする。
4. `started_at <= ended_at`を満たさない場合、日時変換不能、秒数変換不能なら入力errorとし、保存しない。browser時計とserver時計の差により`ended_at > operation_now`でも、browser内の時刻差を計測へ使用する。
5. UUID、追加実績秒、期待実績秒をapplicationの共通実績加算操作へ渡す。
6. repository transactionの保存成功後に`ServerSnapshot`を返す。

成功出力は`WebSuccess<RecordSessionResult>`とし、`RecordSessionResult`は更新後の実績秒を持つ。current taskは参照・変更しない。

### 4.8 `complete_session`

入力:

```text
CompleteSessionRequest {
    task_id: UUID,
    started_at_epoch_ms: i64,
    ended_at_epoch_ms: Option<i64>,
    expected_actual_work_seconds: i64,
    record_elapsed_seconds: bool,
}
```

1. `ended_at_epoch_ms`があればbrowserの終了操作click時刻、なければ旧client互換のため`operation_now`を計測終了時刻とする。保存用の`finished_at`は`min(ended_at, operation_now)`とし、browser時計が進んでいても未来時刻を保存しない。
2. `record_elapsed_seconds`が`true`なら、`record_session`と同じ規則で追加実績秒を算出する。
3. `record_elapsed_seconds`が`false`なら、`started_at_epoch_ms`を実績計算やvalidationに使用せず、追加実績秒を0とする。
4. 既存`CompleteTaskInput`へtask UUID、保存用の終了時刻、追加実績秒、`Some(expected_actual_work_seconds)`を渡す。
5. applicationは期待実績検証、実績加算、完了、終了時刻更新、反復task生成を1つの操作として準備する。
6. repository transactionは全変更を1回で保存する。repository同期とresponse snapshot生成は`operation_now`を維持し、click後の通信待ちを未作業時間として反映する。

`record_elapsed_seconds`の値にかかわらず期待実績競合、未完了child、反復task生成、保存、安全停止は同じ完了経路で処理する。成功時は`WebSuccess<Option<SessionTask>>`を返し、`snapshot`へ完了後の状態、`data`へ`complete_task`の`next_focus_task_id`が示す直接の親task情報を格納する。親がない、未完了の兄弟がある、反復の次回taskを生成した場合は`data: null`とする。CLIと同じ判定を使い、親のPending状態や未来の開始時刻による追加制限は設けない。親情報の取得とsnapshot生成は完了transaction内で行い、保存成功後だけ応答する。Schronu本体のcurrent taskは変更しない。応答形式の変更時はWeb clientとserverを同時更新し、browserをreloadする。

clientは有効な成功応答の受信時にbrowser現在時刻を取得し、子sessionの表示位置での新規親sessionへの置換を同じ候補配列としてlocalStorageへ1回で保存する。memory更新は保存成功後だけとする。親の開始時刻は応答受信時刻、開始時の名前・見積・実績は応答の値を使う。すでに親sessionがあれば開始時刻と計測内容を維持し、重複追加しない。他のsessionも維持する。commit済みmarkerを先に保存し、markerまたはsession配列の保存失敗時は既存のcommit済み保護とlocalStorage errorを適用し、親を開始せず完了の再送を禁止する。競合確認後の再完了にも同じ処理を適用する。失敗・古い・重複応答では親を開始しない。失敗時は他のoperationと同じ`WebError`を返す。

## 5. Application contracts

### 5.1 共通実績加算

application層にはCLI用とWeb用を分けず、実績加算操作を1つだけ設ける。

```text
AddActualWorkInput {
    task_id: UUID,
    additional_actual_work_seconds: i64,
    expected_actual_work_seconds: Option<i64>,
}
```

処理順:

1. 追加実績秒が非負であることを検証する。
2. UUIDでtaskを取得する。
3. taskが未完了であることを検証し、完了済みなら`task_already_completed`を返す。
4. 期待実績が`Some`なら現在実績と完全一致することを検証する。
5. checked additionで更新後実績を計算する。
6. すべての検証後にtaskを変更する。

未知task、完了済みtask、負数、期待値不一致、overflowではtask treeのmutation revisionを含めて状態を変更しない。

呼び出し側の差は入力の決定と成功後のUI状態だけに限定する。

- CLI`働`: adapterがcurrent task UUIDと追加秒を決め、期待実績は`None`とする。
- Web`record_session`: session UUID、経過秒、`Some(開始時実績)`を渡す。
- task完了: 別責務である既存`complete_task`を使う。ただし、内部の実績加算規則は共通実績加算と同じprivate helperへ集約し、検証を複製しない。

### 5.2 CLI `働`

- 引数なし:
  - command処理で固定した実行時刻からfocus開始時刻を引く。
  - 完了済み整数秒を追加実績秒として共通操作へ渡す。
- `働 <minutes>`:
  - parserは非負整数だけを受理する。
  - adapterでchecked multiplicationした`minutes * 60`を追加実績秒とする。
- 共通操作は現在実績へ秒を加算するため、既存の秒端数を保持する。
- task未選択は従来どおりno-opとする。
- 保存成功後だけCLI focusを解除する。
- 負数、時計後退、overflow、repository errorでは実績とfocusを変更しない。
- command名、alias、引数個数、正常時renderer出力、lock・保存境界は変更しない。

### 5.3 `complete_task`

既存`CompleteTaskInput`へ次を追加する。

```text
expected_actual_work_seconds: Option<i64>
```

- `None`: 現在と同じ完了処理を行う。
- `Some(expected)`: taskの現在実績と一致した場合だけ後続処理を行う。
- 不一致時は実績、status、終了時刻、親子状態、反復task、mutation revisionを変更しない。
- CLIとMCP adapterは常に`None`を設定する。
- Webだけが`Some(開始時実績)`を設定する。
- Webの`complete_session`は、`record_elapsed_seconds`が`true`なら経過秒、`false`なら0を追加実績秒として渡す。
- Webは`record_elapsed_seconds: false`の完了を統計の除外対象として共通完了処理に渡す。競合後の再送も元の指定に従う。CLIでは引数なしの`終`でフォーカス開始から60秒以内の場合に除外する。
- 除外対象のtaskには完了と同じtransactionで`duration_statistics_excluded: true`を保存する。省略時は`false`とする。繰り返しの実体回を完了する際、本体または子孫に除外対象があればその回の統計更新を省く。次回見積もりの補正には全体の実績合計(実績0なら見積もり)を使う。次回の実体は通常の集計対象として生成する。
- Webは完了処理の成功後、同じrepository transactionで完了taskの見積を最低1秒に補正してからsnapshotを生成する。反復の次回task生成には既存の見積計算を適用する。
- MCPの入力structおよび生成JSON schemaへこのfieldを追加しない。

### 5.4 `complete_work_slice`

CLI`刻 [minutes]`とWeb「記録して分割」から共用する。今回の正の作業秒だけを新しい完了子taskの実績とし、子の見積は`min(作業秒, 親の見積秒)`、親の見積は差分、親の既存実績は維持する。子名は完了時刻のlocal timeで`元の名前-YYYYMMDD-HHMM`とする。Webは`record_session`と同じ開始時実績の期待値検査、click時刻の計測停止、成功後だけのセッション削除と安全状態を使用する。繰り返し設定を持つtask自身と0秒は拒否する。Webの同一セッション再送は子の開始時刻で検出し、重複保存しない。Webでは分割処理の成功後、同じrepository transactionで完了子taskの見積を最低1秒に補正してからsnapshotを生成する。

## 6. Client state and calculations

### 6.1 State

clientは最低限、次を保持する。

```text
active_tab: Session | List | Create | Load
work_sessions: Vec<WorkSession>
server_snapshot: Option<ServerSnapshot>
list_mode: Scheduled | Completed
date_buttons: Vec<LogicalDateButton>
selected_logical_date: Option<YYYY-MM-DD>
scheduled_rows: Vec<ScheduledTaskRow>
completed_report: Option<CompletedTaskReport>
task_name_filter: String
list_selection: Date | All
all_tasks_load: NotLoaded
              | Loading { buffered_rows, expected_request_id, expected_cursor }
              | Loaded(Vec<AllTaskRow>)
              | Failed(ServerFailure)
              | Invalidated
date_input: DateInputState { text, error }
in_flight_session_ids: Set<UUID>
pending_session_ended_at: Map<UUID, epoch_ms>
completion_conflicts: Map<UUID, (original CompleteSessionRequest, original ended_at, latest actual)>
page_error: Option<DisplayError>
tick_now_epoch_ms: i64
```

`list_selection`は日付別選択と全件選択を分離する。「全て」の初回選択、`Invalidated`の再選択、または「全て」選択中の無効化後に日付別一覧取得が終了した時に`cursor: None`のrequestを開始し、以後はresponseの`next_cursor`を使って自動継続する。各pageは`Loading.buffered_rows`へ連結し、最終page成功時だけ`Loaded`へ原子的に公開する。途中失敗ではbufferを破棄して`Failed`とし、retryは新しいrequest IDと`cursor: None`から開始する。期待request IDまたはcursorと一致しないresponseはstaleとして表示状態へ適用しない。

`record_session`、`complete_session`、`defer_task`の成功時は`Loading`、`Loaded`、`Failed`を`Invalidated`へ遷移させ、無効化前に送信済みのresponseも適用しない。「全て」選択中なら、後続の日付別一覧取得が成功・失敗のいずれでも先頭pageから自動再取得する。表示tabには依存せず、日付別選択中なら再選択まで無効状態を維持する。日付別取得のerrorは全件取得成功でも消去しない。負荷は全件の最終page成功または途中失敗後だけ1回取得する。localのセッション追加、破棄、再開では全件状態を無効化しない。別tabへの移動中はpage取得を継続する。日付別の取得を開始すると古い全件応答を無効化し、再選択時に前回の成功結果があれば再利用する。

`list_mode`は`Scheduled`を初期値とする。active一覧のrequest IDとrowはmodeごとに分離し、異なるmodeまたは最新でないresponseをactive表示へ適用しない。 完了データは取得日とともに保持し、選択日の取得済み完了一覧だけを表示する。日付変更後に取得が失敗しても別日に取得した完了データはメモリに保持する。mode切替、日付button、日付入力、mutation成功後の再取得はactive modeに応じて`list_tasks`または`list_completed_tasks`を1回生成する。`Completed`の一覧から別の上位tabへ移動した後に一覧tabへ再進入した場合は、選択日を維持して`Scheduled`へ切り替え、`list_tasks`を1回生成する。一覧tabを表示中の再選択と、一覧tabを表示したまま復元したview stateではmodeを維持する。

`task_name_filter`は日付別一覧、全件一覧、完了一覧で共有し、view stateへ保存する。各一覧の往復と`Invalidated`後、reload後も保持する。検索は3一覧で共通の純粋helperを使う。queryの前後空白を除外し、queryと元のtask名をUnicode小文字化して全角・半角カナをひらがなにそろえ、部分一致を判定する。濁点・半濁点の合成済み文字と結合形式を同一視し、半角長音は全角長音へそろえる。照合時はかなの基底文字と濁点・半濁点の種類を比較し、検索語に濁点・半濁点がある箇所だけ種類も一致させる。「めか」は「メガネ」と「メカ」に一致し、「めが」は「メガネ」に一致する。長音の有無、小書きかなの大小、数字や句読点の文字幅は区別する。検索欄とview stateは生の入力を保持する。完了modeでもProject名は検索しない。

予定modeのtask列見出しは`タスク (N)`とし、選択中の日付別一覧または取得完了済みの全件一覧で検索に一致する予定を数える。実taskはtask ID、繰り返し予測はoccurrence keyを識別子とし、同じ予定の複数segmentを1件とする。全件では検索に一致した行をすべて表示する。見出し全体を他の列と同じ左寄せの1行に保ち、空の操作列見出しを含む全列の見出しを行の高さへ伸ばして下罫線を揃える。検索一致が0件でもtable見出しと空結果案内を表示し、全件の取得中・失敗・無効化中はtableと件数を表示しない。件数のためのserver通信や保存項目は追加しない。

### 6.2 経過時間

```text
display_now = pending_session_ended_at.get(task_id).unwrap_or(tick_now_epoch_ms)
elapsed_seconds = max(0, floor((display_now - started_at_epoch_ms) / 1000))
```

毎秒tickは`tick_now_epoch_ms`だけを更新する。経過秒をincrementして保持しないため、tab非表示、timer遅延、reloadを挟んでも開始時刻基準で復元できる。終了操作はbrowser壁時計を同期的に取得し、pending中はそのclick時刻で表示を停止する。完了の実績競合は元requestと終了時刻を専用stateへ移してcardとbufferを停止し続ける。それ以外でserverが未commitと確定できるerror時はpending終了時刻を破棄し、現在時刻基準へ戻す。transport切断または`repository_state_uncertain`では終了時刻をmemory上に保持し、repository確認完了まで表示を停止する。

完了競合の再送は元requestから期待実績だけを最新値へ置換し、新しいrequest IDで同じ`complete_session`を送る。再競合時は元requestを維持して最新実績だけを更新する。計測再開時は`measured_ms = max(0, original_ended_at - original_started_at)`、`new_started_at = tick_now - measured_ms`をchecked arithmeticで求め、開始時実績を最新値へ置換した全session候補をlocalStorageへ保存する。memory state、競合、errorは保存成功後だけ更新する。

### 6.3 完了予定、進捗、残り時間

```text
remaining_at_start = remaining_work_seconds(estimated_at_start, actual_at_start)
estimated_completion = started_at + remaining_at_start
worked_seconds = actual_at_start + elapsed_seconds
progress_percent = floor(worked_seconds * 100 / estimated_at_start)
remaining_seconds = remaining_at_start - elapsed_seconds
```

- `remaining_work_seconds`は予定生成と共有する。`actual_at_start <= estimated_at_start`なら`max(estimated_at_start - actual_at_start, 0)`、超過していれば`max(2 * estimated_at_start - actual_at_start, 0)`とし、中間計算は`i128`で行う。自動追加と一覧からの追加に同じ規則を適用する。
- 進捗率の分母は元の見積秒のままとし、見積秒が0なら除算せず`--%`とする。
- 進捗率の表示欄は`100%`の表示幅を最小幅とし、値を右寄せする。4桁以上の値も省略せず表示する。
- `remaining_seconds >= 0`は通常色の`MM:SS`、負なら絶対値を赤い`MM:SS`で表示する。
- `MM`は総分数とし、2桁へ制限しない。`SS`は常に2桁とする。
- 通常・オフラインとも`session-timing-meta`に「経過 HH:MM:SS」を表示する。共通の`SessionTiming.elapsed_seconds`をview modelへ渡し、既存tickと終了click時刻の停止・再開に追従させる。セッション開始日の月日と表示タイムゾーン名は表示しない。
- 残り・超過`MM:SS`は「残り」または「超過」と組み合わせた大きな主表示とする。開始`HH:MM`、矢印、完了予定`HH:MM`、開始時実績`MM:SS`はその下の補助情報領域へ置き、必要なら項目単位で折り返して320px幅でもcardを横へ超過させない。開始と完了予定は`time`要素とし、残り・超過および開始時実績を含む各値へ意味を識別できるARIA labelを付ける。完了予定を算出できない場合も同じ位置へ`--:--`を表示する。
- 繰返元の直下にある今回タスク本体について、見積を本体の実績として仮定し、完了処理と同じ子孫集計(実績0秒は見積)で判定秒数を求める。履歴2件以上の平均と標本標準偏差を使い、正規累積確率を整数%に丸める。本体の実績が見積を超えていれば0%、標準偏差0なら平均が判定秒数以下の場合に100%、それ以外を0%とする。
- 日付別一覧・全件一覧・自動セッション・引き継ぎで任意の `estimate_success_percentage` を返し、開始時にwork sessionへ保存する。保存した整数%を100から引き、「見積もりを超過してしまう確率」として残り時間の下に表示する。表示値を日別負荷・繰返負荷と共通の配色テーブルに渡す。単発・子工程・実績2件未満および項目のない旧セッションは表示対象外とする。
- `worked_seconds * 100`はoverflowしない計算方法を用いる。
- 通常bar幅は`min(progress, 100) / 150 * 100%`とし、100%進捗をtrack全幅の3分の2に置く。
- 超過bar幅は`max(progress - 100, 0) / 150 * 100%`で、100%位置の右側へ赤色で連結する。150%でtrack全幅へ到達し、それを超えた分はcard内で切り捨てず、横scroll可能な表示領域を確保する。
- 例外として`remaining_at_start == 0`の場合は通常barを`100 / 150 * 100%`、超過barを`50 / 150 * 100%`とし、時間経過やreload後も合計でtrack全幅に固定する。見積0、開始時実績と見積の一致、開始時実績が見積の2倍以上の場合を含む。`progress_percent`とその数値・ARIA表示は従来の計算を維持し、見積0では`--%`とする。開始時に残作業秒が正なら、計測中に`remaining_seconds <= 0`となっても通常のbar計算を続ける。
- 100%位置には、通常bar、未塗り領域、超過barのいずれの上でも常時視認できる2pxの縦線を装飾要素として置き、assistive technologyからは隠す。

### 6.4 buffer

server側:

```text
end_of_day = end_of_day(logical_date)

remaining_capacity_seconds =
  observed_at < end_of_day:
    free_seconds(observed_at, end_of_day, weekly_busy_time_slots)
  observed_at >= end_of_day:
    seconds(end_of_day - observed_at) // 0以下

buffer_seconds = remaining_capacity_seconds
               - sum(
                   segment.scheduled_work_seconds
                   where logical_date(segment.scheduled_start) == logical_date
                 )
```

`remaining_capacity_seconds`は現在logical dateに対する符号付き残り容量である。`observed_at`が日次終端より前なら、設定した開始境界(既定06:00)、Schronu設定、毎週固定の`busy_time_slot`を反映した残り空き秒とする。単発予定を`busy_time_slot`として追加しない。`observed_at`が日次終端ちょうどなら0、日次終端より後なら`end_of_day - observed_at`の負の秒数とし、`busy_time_slot`に関係なく日次終端後の全壁時計超過時間を含める。

例えば日次終端が00:30、`observed_at`が01:10、同じlogical dateの予定残作業が62分なら、`remaining_capacity_seconds`は-40分、`buffer_seconds`は`-40分 - 62分 = -01:42:00`となる。

予定作業秒の集計規則:

1. repositoryを`observed_at`へsyncした後、既存`get_schedule`から`Vec<ScheduledTaskView>`を生成する。
2. `ScheduledTaskView.scheduled_start`のlogical dateが対象logical dateと一致するsegmentだけを選ぶ。logical date判定は設定した開始境界(既定06:00)を使う。
3. 選んだ各segmentの`scheduled_work_seconds`をchecked additionで1回ずつ合計する。
4. 同一taskが複数segmentを持つ場合もUUIDでまとめず、各segmentをそれぞれ加算する。
5. 進行中segmentも経過分を差し引かず、`scheduled_work_seconds`全量を加算する。
6. sync後のscheduleは通常`observed_at`より前に開始するsegmentを返さない。過去開始のsegmentが返った場合でも、開始時刻のlogical dateが一致すれば除外せず全量を加算する。
7. `record_session`または`complete_session`による実績変更後は、operation開始時にsync済みのrepositoryからscheduleを再生成する。これにより更新後の残作業が同じresponseのbufferへ反映される。

server snapshotのbufferでは進行中segmentから経過秒を引かない。browserはserver snapshot後の壁時計経過秒を1回減算し、serverへ未送信の各セッション進捗秒を個別に加算する。この規則はserver snapshotの観測時刻が日次終端の前後かどうかとbufferの正負に依存しない。

client側:

```text
snapshot_elapsed = max(0, floor((tick_now - observed_at) / 1000))
buffer_sessions = work_sessions - server commit済みでlocal削除に失敗したsessions
stopped_at(session) = 終了処理中またはrepository状態不確実なsessionのclick時刻
estimated_completion(session) =
  session.started_at + remaining_work_seconds(session.estimated_at_start, session.actual_at_start)
protected_until(session) = min(
  estimated_completion(session),
  session.stopped_atがあればその時刻
)
credit_until = max(tick_now, observed_at)
eligible_at(session) = 開始日と保留期限日の両方が今日以前になるlogical date境界
credit_start(session) = max(
  session.started_at,
  eligible_at(session),
  session.buffer_credit_start_epoch_msがあればその時刻
)
normal_session_credit = sum(
  max(0, floor((min(credit_until, protected_until(session)) - credit_start(session)) / 1000))
  for each completion conflict中ではないbuffer_session
)
conflict_session_credit(session) =
  初回click <= estimated_completionまたはestimated_completionを算出不能:
    max(0, floor((credit_until - min(credit_start(session), 初回click)) / 1000))
  初回click > estimated_completion:
    max(0, floor((estimated_completion - credit_start(session)) / 1000))
    + max(0, floor((credit_until - 初回click) / 1000))
session_credit = normal_session_credit + sum(conflict_session_credit)

display_buffer = buffer_seconds - snapshot_elapsed + session_credit
display_sleep = BASE_SLEEP_MINUTES * 60 + display_buffer
```

`protected_until`は定義できる終端のうち最も早い時刻とする。完了実績競合の確認中と再送中は、初回clickが補正後の完了予定への到達以前なら相殺開始時刻と初回clickの早い方から競合解消までを連続して加算し、補正後の完了予定への到達後なら通常の未送信進捗と初回click以後の相殺時間を分けて加算する。これにより初回click時点のbuffer表示を固定し、click以前に減算済みのbufferを巻き戻さない。補正後の完了予定時刻がepoch範囲外で算出不能かつ`stopped_at`もない場合は終端なしとし、終了まで未送信進捗を加算する。

- `eligible_at`はカードと共通のlogical date変換を使い、有効な開始日と保留期限日の遅い方の日付で設定開始時刻を迎えた瞬間とする。情報なし・変換不能な予定日時は除外し、有効な日付がなければ区間を制限しない。現在日時が変換不能な場合も通常の相殺を使う。日本時間(UTC+09:00)で境界を求める。
- 未来日注意表示中の通常作業は壁時計減算を相殺しない。設定開始時刻以降も、それ以前の前倒し作業を後から加算しない。完了予定時刻は従来の開始時刻を基準とし、相殺開始時刻へずらさない。完了実績競合中の初回click以後の表示固定は前倒し作業と別に維持する。
- 前倒し分を除外したsessionの完了実績競合では、初回click時点の丸め済み補正値へ`現在のsnapshot_elapsed - click時点のsnapshot_elapsed`を加えて表示を固定する。clickからの区間を独立に秒切り捨てして1秒揺らさない。
- `snapshot_elapsed`はserver観測時刻からbrowser現在時刻までのbuffer減算として1回だけ差し引く。
- 新しいserver responseを受信した場合は、その`buffer_seconds`と`observed_at`を新たな表示計算の基準とする。page内で開始したセッションとlocalStorageから復元したセッションを区別せず、観測時刻以前も含む未送信進捗秒を新基準へ加算する。
- `record_session`または`complete_session`のmutation responseは、対象実績を反映した`buffer_seconds`をそのまま新たな基準とする。server commit済みでlocalStorage削除だけに失敗した対象sessionは、以後のbuffer計算上の計測中sessionから除外する。
- 終了操作をdispatchしたsessionはclick時刻と補正後の完了予定時刻の早い方で未送信進捗の加算を打ち切る。未commitが確定するerrorでは対象を計測中へ戻し、transport切断または`repository_state_uncertain`ではrepository確認完了までclick時刻の終端を保持する。完了実績競合では初回click後の壁時計減算を相殺し、確認中と再送中の表示を固定する。成功時はresponseのsnapshotを新たな基準とするため、通信待ち時間を未送信進捗へ加算しない。
- 複数の計測中セッションは重複区間を除かず、各セッションの完了済み整数秒を個別に合算する。通常の2件が10分ずつ同時計測された場合は20分を加算する。未来日条件に該当する区間は、そのsessionの加算から除外する。
- 「計測を破棄して解除」成功後は残存セッションから式全体を再計算し、破棄したセッション分の未送信進捗を加算しない。全件破棄した場合はsnapshot後の全経過秒を減算する。localStorage保存失敗時はmemory stateを確定しないため、buffer表示も変化させない。
- browser時計が後退した区間は0秒へclampする。時刻差と加減算は`i64`境界でもoverflowしない計算を用いる。
- `schronu-web/src/app/component.rs`の内部enum `TimeDisplayMode { Sleep, Buffer, Hidden }`とcompile-time定数`TIME_DISPLAY_MODE`で表示方法を選ぶ。初期値は`Sleep`。変更後は再buildしてbrowserをreloadする。切り替えUI、localStorage設定、server APIは追加しない。
- 取得済み・未取得を扱う同じcomponentへmodeと`Option<i128>`のbufferを渡し、製品経路では定数を渡す。以下の睡眠時間の仕様は`Sleep`時に適用する。
- `Buffer`では基準睡眠時間を加えず「余裕時間」を表示する。正値は`+HH:MM:SS`、0は`00:00:00`、負値は`-HH:MM:SS`とし、負値だけ赤色にする。ARIA labelは「余裕時間 {表示値}」とする。
- 未取得時は選択した表示名と「未取得」を表示し、ARIA labelは表示名とする。`schronu-buffer-ready`は取得済みの表示にだけ付ける。
- `Hidden`では時間パネル自体を描画せず、専用余白、時間情報のARIA labelやtitleを残さない。表示modeはbuffer計算、server通信、セッション計測に影響しない。
- `BASE_SLEEP_MINUTES`はWeb表示component付近へ定義するcompile-time定数とし、420分とする。0分へ変更した場合は従来のbufferと同じ表示値になる。
- `display_buffer >= 0`: `display_sleep`を通常色の`HH:MM:SS`で表示する。
- `display_buffer < 0`: `display_sleep`を赤色で表示する。`display_sleep`が負の場合は`-HH:MM:SS`とし、0以上の場合も赤色を維持する。可視ラベルは「睡眠時間」に固定し、sectionのARIA labelを「睡眠時間 {display_sleep}、基準より{abs(display_buffer)}不足」として、色以外でも表示値と不足量を識別可能にする。
- `display_buffer >= 0`または未取得時のARIA labelは「睡眠時間」とし、不足文言を含めない。
- hourは総時間とし、24以上もそのまま表示する。

### 6.5 logical date buttons

予定modeは最新の`ServerSnapshot.logical_date`をindex 0として未来方向へ8日分を生成する。

- index 0: `曜 今日`
- index 1: `曜 明日`
- index 2..7: `曜`

完了modeは同じ日をindex 0として過去方向へ8日分を生成し、index 0を`曜 今日`、index 1を`曜 昨日`、index 2..7を曜日だけで表示する。各buttonは表示labelとは別に具体的な`YYYY-MM-DD`を保持する。新しいserver responseでlogical dateが変わった場合はactive modeに応じてbuttonを再生成する。4種類のセッション終了成功後は選択中のlogical dateを維持し、未選択なら最新snapshotのlogical dateを選んでactive modeの一覧を自動実行する。ただし最後のセッション終了で一覧へ自動遷移する場合は、今日の予定一覧へ差し替える。

日付文字列入力はpage内だけの`DateInputState`に保持し、`M/D`または`YYYY/M/D`のASCII数字とslashだけを受け付ける。前後空白は除去する。年省略時は予定modeで現在logical date以上、完了modeで現在logical date以下となる最初の有効なcalendar日付を採用する。同じ月日は当日として扱い、`2/29`はmodeの方向にある直近の閏年までboundedに探索する。Chrono範囲を越えた場合はvalidation errorとする。明示年は未来日を含め指定年を維持する。妥当な入力は表示用`YYYY/M/D`とwire用`YYYY-MM-DD`へ正規化し、不正な形式・calendar日付・範囲overflowは型付きerrorとする。

### 6.6 持ち歩きロックstate

`CarryLockState`は`Normal`、`Locked`、`ArmedUntil(monotonic_deadline_ms)`を持つ。`ArmedUntil`は`Performance.now()`相当の単調時計を基準に15秒後を期限とし、セッション経過時間などに使う壁時計とは分離する。一時許可の残り秒数も単調時計から算出する。単調時計が後退した場合も安全側へ倒して`Locked`へ戻す。即時再ロックは`ArmedUntil`の期限と最後の単調時計観測値をmemoryから破棄して`Locked`へ戻し、保存済みの`enabled: true`とwarningは変更しない。

すべてのcomponent actionは同じreducerを通し、reducerはaction処理前に期限を観測する。`AutoSession`、`DiscardSession`、`RecordSession`、`CompleteSession`、`CompleteSessionWithoutRecording`、`ResumeCompletionConflict`、`ConfirmCompletionConflict`、`ConfirmRepositoryChecked`などの封印対象操作は、`Locked`ではeffectなしで拒否し、`ArmedUntil`ではdispatch時点の単調時刻から15秒後へ期限を更新してから処理する。成功、失敗、local stateが実際に変化したかには依存しない。tab切替、tick、日付選択とresponse適用では期限を更新しない。

一覧からの手動追加は、オンラインの`AddSession`、オフラインの`Action::Start`ともに封印対象から除く。`Locked`のまま追加でき、`ArmedUntil`では成否にかかわらず期限を延長しない。

`RelockCarryLock`は変更操作ではなく、期限観測後にmutation guardより前で処理する。`ArmedUntil`だけを`Locked`へ戻し、`Normal`と`Locked`ではno-opとする。

一時許可中に一覧または自動選定からsessionの追加が成功し、件数が0件から1件になった場合は、直ちに`Locked`へ戻す。追加前後の件数がこの遷移に一致しない場合は一時許可を維持する。この再ロックはmemory上の期限だけを破棄し、保存済みの`enabled: true`とwarningを変更しない。

## 7. UI behavior

### 7.1 初期化とtab

1. localStorageを読み、`work_sessions`と`schronu_web.view_state.v1`を復元する。view stateには最後に成功したsnapshot、active mode、taggedな1日分の予定または完了一覧、選択tab、共有検索文字列、日付入力文字列を保持する。「全て」の選択と取得結果は復元しない。
2. 保存済みの一覧と入力を通常shellへ即時表示し、`bootstrap`を背景で1回送る。保存一覧がなければ選択した時間表示modeに従って時間領域と一覧だけを未取得として表示する。`Hidden`では時間領域を描画しない。
3. `bootstrap`成功後、保存一覧または保存選択日があれば、そのlogical dateをactive modeのendpointで再取得する。日跨ぎでsnapshotのlogical dateが変わっても保存一覧を消さず、一覧取得成功時だけ全rowを置換する。空一覧の成功も有効な置換とする。
4. 保存tabがなければ初期tabを「セッション」とする。
5. viewport下端へ「セッション」「一覧」「負荷」「作成」の4tabを固定し、選択中だけ上端の緑indicatorと`aria-pressed: true`を付ける。各buttonは均等幅とし、操作高はdesktopで44px以上、46rem以下で40px以上とする。
6. tab barはsafe areaをpaddingへ含め、全幅かつ最大82remで中央配置する。本文末尾にはbar高、safe area、余白の合計を確保し、通信中overlayより低い`z-index`にする。
7. 完了modeから別tabを経た一覧tabへの手動の再進入は、予定modeへ戻し、選択中のlogical dateの`list_tasks`を1回送る。作成成功後の一覧tab進入でも選択日の`list_tasks`を1回送る。その他のメインtab切替ではserver操作を行わず、未取得表示または直前の負荷dataを維持する。選択中の1画面だけをDOMへ描画する。負荷画面では通常モードで「日別負荷」、オフラインモードで「ρ推移」を初期表示する。負荷3タブの表示はlocal stateだけで切り替える。タイトルとtoolbarは描画せず、持ち歩きロックbarとbufferはセッションtabだけに表示する。持ち歩きロックstateとmutation guardはtabにかかわらず有効にする。
8. セッションtab表示中にセッション件数が実際に減少して0件になった場合は、今日の論理日の予定一覧へ移り、日付入力とerrorをclearし、「全て」からも日付別へ戻す。今日の基準はオンラインでは応答適用後の最新snapshot、オフラインでは現在時刻のJSTの設定開始時刻区切りとする。完了・記録・破棄の終了後の一覧取得は今日の予定一覧へ差し替え、repository確認による終了でも1回取得する。オフラインでは保存済みの今日の行を表示し、通信しない。件数不変、セッションが残る場合、一覧・作成・負荷tab表示中は強制遷移しない。
9. browserの`keydown`で`Ctrl+Shift+←`または`Ctrl+Shift+H`を受けた時は左へ、`Ctrl+Shift+→`または`Ctrl+Shift+L`を受けた時は右へ、現在のtabを基準に表示順で移動し、両端で回り込む。HとLのキー値は大文字・小文字の両方を受け付ける。オンライン・オフラインともに`textarea`と、`type`が未指定または`text`・`search`・`number`の`input`にフォーカスがある時も受け付ける。日付ピッカーやチェックボックスなどの`input`、`select`、`contenteditable`の編集領域、IME変換中は各キー操作を優先する。処理済みイベント、AltやMetaとの併用、復元中、全面の通信中overlay表示中はtab切替を抑止する。ショートカットを処理するイベントだけ既定動作を抑止し、tab buttonと同じ切替処理を呼ぶ。
10. 作成フォームの「作成日」はラジオグループとし、初期値は「7日後の論理日で作成」とする。成功時は名前と見積をクリアして初期値に戻し、失敗時は入力と選択を保持する。

client componentは利用者起点の非`None`な`ClientEffect`をserverへdispatchする直前に実行中通信数を1増やし、response受理後に成否にかかわらず1減らす。ただし`ListAllTasks` effectは実行中通信数へ加えず、一覧内statusだけで進捗を示す。実行中通信数が1以上の間は、viewport全体を覆う半透明overlay、スピナー、「通信中…」を表示する。背面の`main`に`inert`と`aria-busy`を設定し、pointerとkeyboard操作を無効にする。overlayのstatusは`aria-live=polite`で通知する。`prefers-reduced-motion: reduce`ではスピナーの回転を停止するが、待機表示自体は維持する。

reload直後の`bootstrap`と、その成功後に続く保存日付のactive mode一覧取得は背景更新として実行中通信数へ加えず、通常shellを`inert`にしない。保存一覧があれば「前回の表示です。最新状態を確認中…」、なければ「最新状態を確認中…」を表示する。背景更新statusは選択tabにかかわらず、bottom navigation直上へsafe areaを含めて固定したsnackbarとして中央配置する。本文のdocument flowへ含めず、成功時は追加の完了表示やtimerを設けず即座に消去しても本文位置を変えない。snackbarの`z-index`はbottom navigationより上、利用者起点通信の全面overlayより下とする。失敗時は直前の一覧を維持し、同じsnackbarに「最新状態を確認できませんでした。」と再試行buttonを表示する。再試行も同じ背景更新経路を通す。これらに連動する負荷取得も実行中通信数へ加えず、負荷画面内の取得状態で示す。背景更新statusと再試行状態はbootstrap・一覧の結果で確定し、後続の負荷取得成功・失敗で変更しない。「全て」の取得後に連動する負荷取得も全面overlayを出さない。

SSR初期HTMLとbrowser側のhydration前表示は、同じ非blockingな復元shellと「画面を復元しています…」を描画する。どちらにも全面overlay、`inert`、blockingな`aria-busy`を含めず、browser側がlocalStorageを復元した後に通常shellへ置換する。

背景更新中は、別tabを経た一覧tabへの再進入に伴うmode変更を除く全tabへの切替、検索編集・clear、日付入力編集、保存一覧からのセッション追加、「計測を破棄して再開」、持ち歩きロック、repository確認済みなどserver effectを生成しない操作を許可する。日付button・日付送信、負荷row・更新、自動セッション、記録、完了、完了競合の再送、およびlocal削除後に一覧取得する「計測を破棄して解除」はdisabled表示とorchestratorの共通guardで拒否する。別tabを経た一覧tabへの再進入に伴うmode変更はorchestrator guardで拒否し、active tabとmodeを変更しない。背景更新が完了した後の再操作で、一覧tabへの再進入を受け付ける。通常の利用者起点server通信では最後の確定表示を維持したまま全面overlayを重ねる。

34rem以下ではbuffer領域を圧縮する。一覧画面では全幅で日付buttonを高さ36px、日付領域の上下paddingを`0.125rem`と`0.25rem`へ圧縮し、8日分の横スクロールを維持する。日付入力・内包する移動button・検索は通常高さ36px、coarse pointerでは44pxとする。移動buttonは共通buttonのpaddingを打ち消し、flexの両軸中央揃えと`line-height: 1`で「→」を中央に配置する。日付入力と検索は320px幅でも横並びを維持する。

全buttonの`:hover`装飾は`@media (hover: hover) and (pointer: fine)`内だけに定義し、タッチ主体の端末ではタップ後にhover配色を残さない。`:active`と`:focus-visible`はmedia query外に置き、pointer種別にかかわらず操作feedbackを維持する。hover可能なfine pointerではtab、primary action、session startを含む既存hover表現を維持し、選択済み日付buttonのhover中は緑背景と白文字を上書き規則で維持する。

### 7.2 セッション画面

- 初期化時など、削除を伴わずセッション0件でセッションtabを表示している場合は任意の分数入力、その下に「自動セッション」buttonを表示する。説明は「指定分数未満」の規則と空欄時の従来の自動選定を2行に分けて表示する。
- 分数は画面内の一時stateとし、localStorageへ保存しない。入力変更だけでは通信せず、button押下時にASCII数字の正整数と秒換算可能な範囲を検証する。不正値は入力欄近くへerrorを表示して送信しない。通信中、持ち歩きロック中、背景更新中は入力欄とbuttonを無効にする。
- 1件以上ではbuttonを隠し、各`work_session`を配列順にcard表示する。オンライン・オフラインとも新規追加は配列の先頭へ挿入する。保存済みの順序はそのまま復元し、表示時に反転や開始時刻によるsortを行わない。
- cardはtask名、開始`HH:MM`、完了予定`HH:MM`、開始時実績`MM:SS`、進捗率、bar、残り・超過`MM:SS`、「計測を破棄して解除」「記録して解除」「計測を破棄して再開」「記録して分割」「計測を破棄して完了」「記録して完了」の順の6操作buttonを持つ。timing領域は残り・超過を大きな主表示、開始、矢印、完了予定、開始時実績を折り返し可能な補助表示とし、mobileのgridをtask名、timing、progress、操作の順にする。
- 操作buttonは意味別classを持つ。「計測を破棄して再開」と「計測を破棄して解除」は灰、「記録して解除」は青、「記録して分割」と「記録して完了」は緑、「計測を破棄して完了」は赤とする。全幅で2列×3段とし、DOM順の前半3操作を左列、後半3操作を右列へ上から並べる。34rem以下でも2列を維持し、320px幅ではbutton内の文言を折り返す。
- 「計測を破棄して完了」をclickすると当該cardだけを確認表示へ切り替え、「このセッションの計測時間は記録されません。タスクを完了しますか?」と「キャンセル」「計測を破棄して完了」を表示する。最初のclickとキャンセルではserver requestを送らず、確定時だけ`record_elapsed_seconds: false`の`complete_session`を1回送る。
- 「記録して完了」は確認を挟まず、`record_elapsed_seconds: true`の`complete_session`を送る。
- 「記録して解除」と2種類の完了確定ではclick時刻を`ended_at_epoch_ms`として送信し、応答待ち中は対象cardの進捗、bar、残り・超過時間をその時刻で停止する。「計測を破棄して完了」の確認表示だけでは停止しない。
- 「計測を破棄して再開」ではclick時刻を新しい開始時刻とし、task名、開始時見積、開始時実績を維持した`WorkSession`をstorage-firstで置換する。server通信、一覧再取得、tab切替は行わない。
- 「自動セッション」成功時はresponseのtask snapshotから現在時刻を開始時刻とするsessionを追加する。
- 持ち歩きロックの一時許可中に「自動セッション」成功で件数が0件から1件になった場合は、response適用後に即時再ロックする。
- 自動選定結果が`None`なら空状態と案内を表示する。

- Mac・iPad・iPhoneの閲覧browserだけ、残り時間の右隣へ18pxの時計iconを持つ28px四方のbuttonを生成する。枠と常設テキストは設けず、coarse pointerでは44px四方にする。tooltipは「残り時間でタイマーを開く」、ARIA labelはtask名と操作を含める。既存の6操作とその配置は維持する。
- 端末判定はbrowser内で`navigator.platform.startsWith("Mac") || navigator.platform === "iPad" || navigator.platform === "iPhone"`とし、Macとして識別されるiPadも許可する。その他の端末は対象外とする。取得不能・初期化前は非表示とし、OS情報は保存・送信しない。serverのOSは判定に使わず、申告情報による誤判定の限界をREADMEへ記載する。
- 時計操作はtask IDをbrowser handlerへ渡し、端末、通常通信、持ち歩きロックの単調時計期限、対象sessionの終了処理・競合・手動確認待ちと残り時間を再確認する。残り0秒・超過は拒否し、背景更新中は許可する。一時許可中は他の封印対象操作と同様に無操作期限を更新する。
- handlerはclick時刻と現在のsessionを`session_timing`へ渡した正の整数秒を`shortcuts://run-shortcut?name=TimerForSchronu&input=text&text={seconds}`へ埋め込み、click処理内で同期的に`window.location.assign`を呼ぶ。新規tab、非同期通信、CLIの残り時間計算は使用しない。`TimerForSchronu`は閲覧端末(Mac・iPad・iPhone)に登録済みで、秒数のテキスト入力を受け取ることを前提とする。
- 通常の起動要求では案内を追加せず、同期errorを取得できた場合だけcard内へ`role=alert`で理由を表示する。ブラウザ確認のキャンセル、未登録、実行結果は検知できない。再clickは許可し、再click・再開・削除時に一時表示を消去する。server APIと保存形式は変更せず、起動操作によるserver通信、localStorage保存、実績更新、Web計測の停止を行わない。reload時の再起動とWeb終了・解除・再開による端末タイマーの停止・更新も行わない。

- Macの閲覧browserだけ時計iconの右隣へ18pxの黒曜石風Obsidian iconを持つ28px四方のbuttonを置き、「残り時間 → 時計 → Obsidian」の順に並べる。coarse pointerは44px四方とする。task名の見出しからは独立させ、iconは縮めず、進捗率と既存操作を維持する。tooltipは「Obsidianでルートタスクを検索」、ARIA labelはtask名と操作を含む。
- 判定は`navigator.platform.startsWith("Mac") && navigator.maxTouchPoints <= 1`とし、Mac互換識別のiPad、判定不能・初期化前・Mac以外ではbuttonとlistenerを生成せず、オンラインの個別取得も行わない。server OSは使用せず端末情報は保存・送信しない。browser申告による推定の限界をREADMEへ記載する。
- `resolve_obsidian_search_uri(task_id: String)`は`WebOperationResult<String>`を返す読取endpointとし、workerとWebServiceを経てUUIDとtask存在を検証する。CLI「黒」とapplication層で共通化したroot UUID・percent encode規則を用い、設定`obsidian_vault_name`で`obsidian://search?vault=...&query=...`を返す。実repositoryの保存・current taskの変更は行わない。
- オンラインのMacでセッションtabへ進入した時とcard追加時だけ先行取得する。HTTP(S)と独立したmemory cacheを持ち、取得中・失敗時は無効化する。要求IDを照合し、削除時に破棄し、再進入で再取得する。取得失敗はcard内の`role=alert`で理由と「セッションタブを開き直してください。」を表示する。
- オフラインでは`OfflineBundle.obsidian_search_uris`のURIを使う。オフライン準備と同期後の再取得で、7日分の実タスクと計測中のタスクを対象に、同じroot UUIDと設定vaultから検索URIを生成し、端末情報を送らずに共通の保存データとして受け取る。旧データで項目が省略されていれば空のmapとして読み込み、Obsidianボタンを無効にする。
- click handlerもMac判定・通常通信または処理中の同期・active tab・対象sessionの存在・取得済みURIを再確認し、同期的に`window.location.assign`を呼ぶ。持ち歩きロックと背景更新だけでは拒否しない。同期errorはcard内へ一時表示し、再click・再開・削除で消去する。成功通知は出さず、未導入・browser確認キャンセル・実行結果は検知できない。起動に伴うserver通信・localStorage保存・実績更新・計測停止を行わない。

### 7.3 一覧画面

- 一覧上部に「予定」「完了」の均等幅segmented controlを置き、`aria-selected`と`aria-pressed`を付ける。初期値は予定とする。mode切替は利用者起点readとして全面overlayの対象にし、選択中の日付を対応endpointへ1回送る。controlで「全て」から完了へ手動で切り替える場合だけsnapshotの現在logical dateへ戻す。セッション、作成、負荷を経て手動で一覧へ戻る場合は選択日を維持し、最新snapshotの現在logical dateより過去なら完了、それ以外なら予定modeを開く。modeが変わる場合だけ対応する一覧を1回取得し、同じmodeなら再取得しない(作成後の無効化を除く)。一覧tabの再選択と一覧tab表示中のreloadではmodeを維持する。
- 曜日button群の先頭に「全て」を置く。日付別buttonは従来の8日分を維持し、「全て」と選択中の日付を`aria-pressed`で区別する。
- 「全て」を初めて選択した時と無効化後の再選択時に全件取得を開始する。「全て」選択中のmutation成功後は日付別取得終了から自動再取得を連鎖する。ただし最後のセッション終了で一覧へ自動遷移する場合は全件選択を解除し、今日の予定一覧だけを取得する。取得中は一覧内に「全てのタスクを取得中です。」を表示し、失敗時はerror messageと「再試行」、無効化時は「タスクが更新されました。自動再取得を待っています。」を表示し、「更新」buttonは置かない。失敗時の自動再試行は行わない。手動更新中または失敗時に直前の取得結果があれば、検索とtableを維持する。
- 全件取得は全面overlayを出さない。取得中もtab、日付button、日付入力を操作でき、日付別の取得を開始すると古い全件応答と後続pageを無効化する。取得完了後に戻った場合はmemory上の結果を描画する。
- 日付button click時と4種類のセッション終了成功後にactive modeの一覧endpointを送る。
- 予定・完了一覧とρ推移で、非公開の`DateNavigation`による曜日button、日付入力、入力errorの描画とCSSを共有する。一覧では日付button直下、task table直上に日付入力とtask名検索を並べる。全幅で`154px minmax(0, 1fr)`の2列gridとし、間隔は8px、coarse pointerでは左列を162pxにする。日付入力と「→」のsubmit buttonは1pxの外枠を共有し、入力幅116px、button幅は通常36px、coarse pointerでは44pxとする。移動buttonのARIA名は「入力した日付を表示」とする。検索非表示時も日付欄は固定幅で左に置く。日付errorはformの外、検索の後ろへ置き、2列全体にまたがる追加行として表示する。正常時は追加行を生成しない。
- 日付入力は「全て」選択中も表示する。`M/D`と`YYYY/M/D`を受け、Enterと内包する「→」buttonのどちらでも送信する。空または空白だけなら何もせず、不正入力は`aria-invalid`と説明要素でfieldに関連付けたerrorを表示する。妥当な入力は`YYYY/M/D`へ正規化し、日付buttonを選択した場合は入力とerrorを消去する。編集結果はview stateへ保存してreload後も復元し、妥当な送信だけ既存の日付選択経路へ正規化済み`YYYY-MM-DD`を渡して日付別選択へ切り替える。
- オンラインの日別負荷の日付rowを選ぶと、予定一覧へ移って対象日の `list_tasks` を1回送る。予定一覧の日付buttonで対象日を選択できる場合は日付欄を空にし、範囲外なら `YYYY/M/D` を入れる。共有検索文字列を維持し、日付欄のerrorを消去して選択日と日付欄をview stateへ保存する。
- task名検索文字列は日付別と「全て」で共有してview stateへ保存し、日付・tab切替とreloadで維持する。一覧からセッションをlocalStorageへ追加できた場合だけ共有検索文字列を空へ戻し、選択日と日付入力は維持する。保存失敗、重複、rank非0による拒否時は検索文字列も維持する。
- 入力の前後空白を除外して小文字化し、task名を小文字化した文字列への部分一致で取得済みrowを即時に絞り込む。空または空白だけなら全rowを表示し、Unicode正規化と全角・半角変換は行わない。同一occurrenceの複数segmentは一致する全rowを残し、新しい日付のresponseにも保持中の条件を適用する。
- 全件検索は日付別検索と共有する文字列と同じ純粋helperを使い、表示できる取得結果がある場合に表示する。両一覧の往復、全件無効化後、reload後も文字列を維持する。一致する全行を描画し、検索をclearすると取得済みの全行を描画する。
- オンライン・オフライン共通の一覧画面は、mount時にAndroid・iPad・iPhoneのいずれかと判定した場合、検索欄への自動focusを抑える。UAの`Android`・`iPad`・`iPhone`に加え、デスクトップ表示向けに`navigator.platform`が`MacIntel`かつ`maxTouchPoints > 1`ならiPad、`Linux armv81`かつ`maxTouchPoints > 0`ならAndroid、`iPhone`ならiPhoneと判定する。その他の環境はタッチ対応PCを含め、mountごとに自動focusを1回分保持する。検索欄がmount済みで、通常通信やオフライン準備による`inert`が解除された時点で`set_focus(true)`を呼ぶ。予定・全件・完了でこの状態を共有し、tab再選択、日付変更、一覧mode切替を同じmount内で処理する。
- 生の入力が空でない間だけ「×」のclear buttonを表示し、`aria-label`を「検索文字列をクリア」とする。検索欄は`min-width: 0`で残り幅へ伸縮させる。高さとclear buttonは通常36px、coarse pointerでは44pxとし、タッチ時の入力文字は16pxにする。clear buttonは検索欄右端へ絶対配置して内包し、入力にはbutton幅の右paddingを常時確保する。曜日・操作領域・table間は8pxにする。clearは検索文字列を空にして全rowを再表示し、DOMから消えるclear buttonにあったkeyboard focusを検索欄へ戻す。検索条件が空でなく一致rowが0件なら、tableの代わりに`role=status`で「一致するタスクがありません。」と表示する。
- 検索入力とclearはclient component内だけで処理し、server通信、task更新を行わない。共有検索文字列をview stateとしてlocalStorageへ保存する。持ち歩きロック中と背景更新中も利用できるが、通常通信中overlayの`inert`はほかの背面操作と同様に適用する。
- 「予定」「完了」と同じ行の右端に44px幅の歯車を置く。行の高さは既存のsegmented controlと同じとする。歯車で開く設定内では「表示時刻」を小さな見出しとし、区切り線の下で「端末に合わせる」「日本時間」「タイムゾーンを選ぶ…」を選択できる。地域はbrowserが提供するIANA IDから検索し、台湾(Asia/Taipei)、主要都市、UTCを候補として表示する。イエローナイフは`Etc/GMT+6`を使い、通年UTC-6時間固定(日本時間より15時間遅い)で表示する。設定は`schronu_web.display_timezone.v1`に保存する。未設定・無効値は端末のtimezoneへfallbackし、端末設定が取得できない場合は日本時間を使用する。切り替えはbrowser内で即時に適用し、下部tab、一覧日付、server操作に影響しない。日本時間以外では一覧に日付の基準と表示timezoneを明示する。
- 完了modeでは「全て」、セッション追加、先送りをDOMへ生成しない。`M月D日の完了`と検索後の件数を表示し、見出しとtableの間に現在logical dateの進行中実績、選択日全体の実績合計、利用可能時間、記録率、予実比を`dl`相当のlabel/value構造で表示する。予実比は完了row全体の補正済み実績合計を見積合計で割り、合算後に四捨五入した整数%を100%で制限せず表示する。進行中実績は含めず、見積合計が0秒なら`--`とする。`in_progress_actual_work_seconds`が`None`の過去日と未来日では「進行中」を生成しない。現在logical dateの利用可能時間は設定した開始時刻からserver観測時刻と日次終端の早い方まで、過去日と明示した未来日は設定した開始時刻から日次終端までとする。検索はtableと件数だけを絞り、集計値を変更しない。0件でも集計値と「この日に完了したタスクはありません。」を表示する。report未取得時は集計値を表示しない。
- 完了行はclientで検索後に`completed_at_epoch_ms`降順に並べ、同値は両方向ともtask ID昇順とする。「完了 ↓」「完了 ↑」の列見出しbuttonで降順・昇順を切り替え、列見出しに対応する`aria-sort`を設定する。選択はbrowserのメモリに保持し、日付変更・検索・再取得・タブ移動で維持する。切替は通信を伴わず、reload時は降順へ戻る。
- 完了一覧は`完了、実績、予実差、タスク / Project`のsemantic tableとする。最終cellは`th scope="row"`とし、1段目のtask名を`strong`、2段目のProject名をmutedな補助表示にする。完了時刻は秒を切り捨てたlocal `HH:MM`の`time`要素、実績・実績合計・利用可能時間は秒精度で100時間以上を保持する`HH:MM:SS`、予実差は`i128(actual) - i128(estimated)`を`+`または`-`付きで表示する。予実差の正値は赤、負値は`--blue-dark`(`#255d99`)、zeroは`--muted`(`#687a72`)とし、色を符号の代替にしない。見積値はrowに保持して予実差と予実比の計算へ使用するが、表へは表示しない。記録率と予実比は整数%を100%で制限せず、それぞれ利用可能時間0秒、見積合計0秒では`--`とする。数値列はtabular digitsで右寄せする。tableは`width: 100%`、`min-width: 0`、固定layoutとし、通常幅の先頭3列を`4.25rem、5.5rem、6rem`、46rem以下を`13%、21%、23%`として最終列へ`43%`を割り当て、狭幅のpaddingを圧縮する。Projectとtask名はtruncateせず、可変長の最終cell内だけを横scroll可能にする。集計は狭幅で折り返し、320px幅でもtable全体とpage全体を横overflowさせない。
- rowは予定`HH:MM (MMM)`、標準偏差、task名を表示し、開始可能なrowには全幅で「＋」のセッション追加buttonも表示する。予定の`HH:MM`はschedule segmentの開始時刻、`MMM`は終了epochと開始epochの差を分へ切り上げた値とする。括弧付きの分数全体はゼロ埋めせず`min-width: 5ch`で右寄せし、開始時刻との間に`1ch`を置く。1000分以上もそのまま表示する。taskの見積秒数が0かつ予定分数が0なら、`schedule-duration`要素全体を`--red`で表示する。予定cellは開始時刻、予定分数、締切を識別できるARIA labelを持つ。セッション追加buttonのARIA labelはtask名と操作を表す。左スワイプは追加操作として扱わず、buttonのclickだけで追加する。
- 日付別一覧は選択日が現在logical dateの場合だけsnapshot観測時刻を初期cursorとし、各taskの終了時刻でcursorを最大値へ進める。cursorから次task開始までが1分以上なら、秒の端数を切り捨てて「N分間の空き時間」を次taskの直前へ表示する。現在日以外の初期cursorは最初のtask終了時刻とし、先頭task前と最終task後は表示しない。
- 予定開始・締切・完了の時刻は表示timezoneへ変換し、変換後のcalendar日付が一覧のlogical dateと異なる場合は`MM/DD`を添える。全件の予定日はserverの`schedule_date`を表示する。締切時刻とserverの相対値は予定cellの補足と読み上げに使用し、締切epochのない行では従来のserver labelを使用する。締切の色はserver分類を使用する。
- schedule rankが0のとき`is_leaf`をtrueとし、task名を太字にする。task名の色はserverが返す`Fixed`、`Repetitive`、`NonRepetitive`の分類に従い、rankと`is_leaf`から再分類しない。
- `is_leaf == true`の実task rowだけに「セッション」buttonを表示する。`is_leaf == false`のrowとprojected rowではセッションbuttonとそのclick listenerを生成せず、client stateへ手動追加要求が直接渡されても拒否する。projected rowはrankと`is_leaf`にかかわらず操作不可とする。
- 日付別・全件一覧の`ScheduledTask`はoptionalな`start_time_epoch_ms`を持つ。serverはtask本体の`start_time`をepoch millisecondsで返し、予定segment開始時刻とは区別する。browserは既存の1秒tickの現在epoch millisecondsと比較し、`start_time_epoch_ms > now`の場合だけ黄色背景`--session-start-future`、枠線`--session-start-future-border`、文字`--ink`にし、hover時は背景を`--session-start-future-hover`にする。開始時刻前の配色の値は`main.css`の`:root`を正本とする。同値・過去は従来の緑(`--green: #27845e`、hoverは`--green-dark: #196846`)とし、緑のbuttonの文字は白を維持する。時計後退時も再判定し、通信・追加timerは不要とする。旧responseやcacheでfieldが欠落した場合は緑とし、disabled・追加済み表示・操作条件は維持する。
- 「セッション」click時はrowのtask snapshotと`is_leaf`、client現在時刻からsessionを作り、localStorageへ保存する。追加成功後はtask名検索文字列を空にして取得済みrowへの絞り込みを解除し、セッションtabへ切り替え、更新後のview stateを保存する。追加前後のsession件数が増えた場合だけ成功とし、server通信は行わない。
- オンライン・オフラインともに日付別一覧と「全て」の「＋」は、持ち歩きロック中も有効とし、追加成功時だけ共有検索文字列を空にする。オフラインの保存・同期中は「＋」を無効化し、操作を受け付けない。
- 持ち歩きロックの一時許可中に一覧からの追加成功で件数が0件から1件になった場合は、セッションtabへの切替とともに即時再ロックする。
- `work_sessions`に同一UUIDがあれば、そのUUIDの全rowでbuttonをdisabledにする。全幅で追加済みを「✓」で示し、ARIA labelも追加済みであることを表す。
- 全件一覧ではoccurrence identity(actualは`task_id`、projectedは`occurrence_key`)と`schedule_date`、`segment_index`を組み合わせてrow keyとし、同一occurrenceの複数segmentを個別に描画する。予定列は`YYYY/MM/DD(曜)`とする。葉行の操作cellには「＋/✓」だけを置き、先送りを描画しない。親行はclick listenerのない空の操作cellとする。
- 全件一覧はtask名検索に一致したserver順の表示対象task/occurrenceの全行を投影する。その隣接行に付与された`schedule_date`差が2日以上なら、差から1を引いたlogical date数を「N日間の空き時間」として後続行の直前へ表示する。差が1日なら後続行の上へ文言と追加rowを持たない全幅2pxの境界線を表示する。検索不一致のtask/occurrenceの日付は差分へ含めず、同日、不正日付、非昇順では不正な区切りを表示しない。空き行と境界線はtask件数、cursor、`segment_index`に含めない。
- 日付別一覧はtrim後のtask名検索文字列が空でない間、分単位の空き行を描画しない。全件一覧は検索文字列の有無にかかわらず、projection済みの日単位の空き行とlogical date境界線を描画する。
- 4種類のセッション終了成功後は選択中、または未選択なら最新snapshotのlogical dateをactive modeで再取得し、表示中の一覧をresponse全体で置換する。完了modeでは完了直後のtaskが新しい完了rowとして現れる。
- 完了成功response受理時点でin-flightのactive一覧requestを無効化する。その後に到着した無効化済みrequest、および異なるmodeのresponseは適用しない。完了成功response後に開始した再取得と、さらに後から利用者が明示した日付取得は通常どおり適用する。
- 完了によって生成された反復taskは、終了成功後の一覧再取得responseに含まれる場合に表示する。
- 全幅でheaderとrowを操作、予定、標準偏差、task名の順に置き、可視headerとtable semanticsを維持する。task見出しの件数が収まらない場合は省略表示し、読み上げでは件数を保持する。table全体の横スクロールを解除し、日付別は`88px 6rem 60px minmax(0, 1fr)`の4列gridにする。行の文字はtask名を`0.75rem`、予定を`0.68rem`とする。
- 予定一覧の標準偏差は繰返回本体・予測回に表示し、子工程と単発は `—` とする。見出しで降順と予定順を切り替える。降順は秒で比較し、同値は予定順、欠落は末尾とする。検索後、表示上限より前に整列し、降順では時系列の区切りを表示しない。

- 全件一覧は`all-task-table` modifierを付け、幅460px超では`44px 8.25rem 60px minmax(0, 1fr)`の4列gridにする。幅460px以下の全件一覧は予定列を7.125remとする。
- rowは全幅で32px以上の1行とし、row間を罫線だけで区切る。cellの上下paddingは`0.125rem`とし、card用の行間、角丸、影は使用しない。操作cellはrank 0の実taskで幅44px・高さ32pxの「＋/✓」を置き、先送りplanがあれば「→」を並べる。日付別のrank非0の実taskでは左44pxを空け、右に先送りplanがあれば「→」を置く。全件のrank非0と予測行は空cellとする。
- 空き時間行は4列を結合した32px以上の非操作rowとし、muted背景と中央寄せ文言だけを持たせる。task操作、予定、標準偏差、task名、event listenerは生成しない。
- 予定と標準偏差は小さい等幅数字の固定列として折り返さず、日付別予定の3桁を超える分数と全件一覧の日付を省略しない。締切超過・当日締切・将来締切は予定列の時刻または日付をそれぞれ濃い赤・黄・緑の太字と淡い同系色の背景で表示する。締切なしは同じ余白と角丸で白い背景を付け、通常の文字色と太さを使う。日付別の開始時刻は通常ウェイトの5chに左右の余白を加えた固定幅とし、後続の予定分数の横位置を揃える。予定セルのaccessible labelに締切の状態と日時を加える。task名だけを`min-width: 0`、`white-space: nowrap`、`overflow-x: auto`、`overflow-y: hidden`としてcell内で横スクロール可能にし、縦scrollbarを生成せず全文をDOMへ保持する。task名のscroll領域はkeyboard focusとfocus-visible表示を持ち、横panがpage全体の横移動へ伝播しないようにする。

### 7.4 操作結果

- localStorage更新は、memory state確定前に保存成功を確認する。
- 「計測を破棄して再開」は開始時刻だけをclick時刻へ更新し、旧経過秒をbufferの未送信進捗から除外する。保存失敗時はmemory上のsessionとbufferを変更しない。
- 「計測を破棄して解除」はlocalStorage削除成功後だけmemory stateを確定し、残存する計測中セッションからbufferを再計算する。task実績を更新するserver mutationは行わず、成功後の一覧再取得だけを行う。
- server mutationは、response成功後にlocalStorageからsessionを削除する。
- server errorまたはlocalStorage削除失敗ではsessionを残す。server保存成功後にlocalStorage削除だけが失敗した場合、responseの更新後実績を反映した競合案内を表示し、再送による二重加算を防ぐため対象buttonを無効化し、対象sessionをbuffer計算上の計測中sessionから除外する。
- component orchestratorはactionまたはresponse適用前後のsession件数を共通判定へ渡す。active tabがセッションで、件数が実際に減少して0件になった場合だけ一覧tabへ切り替える。即時削除、server成功後の削除、repository確認済みの削除を同じ判定へ通し、tab切替自体はeffectを生成しない。
- serverが未commitと確定できるerrorではpending終了時刻を破棄し、対象sessionの表示と未送信進捗の加算を現在時刻基準で自動再開する。transport切断または`repository_state_uncertain`では終了時刻を保持し、repository確認完了時に破棄して再開する。
- 4種類の終了成功では一覧再取得effectを生成し、response全体で一覧を置換する。server errorでは再取得せず、server commit成功後のlocalStorage削除失敗では安全状態を維持しつつ再取得する。
- `record_session`、`complete_session`、`defer_task`の成功responseを適用した時だけ全件取得状態を`Invalidated`へ変える。取得中のrequest IDも同時に失効させ、後着responseを無視する。localのセッション追加、破棄、再開では全件取得状態を変更しない。
- 完了responseの`ServerSnapshot`は通常どおり適用し、logical dateが変わった場合は日付buttonを再生成する。一覧再取得には選択中のlogical dateを維持して用い、未選択なら最新snapshotのlogical dateを用いる。
- in-flight中は対象sessionの6buttonを無効化する。他sessionの計測は継続する。globalまたはmanual safety block中は「計測を破棄して再開」とserver mutationの4buttonを無効化し、「計測を破棄して解除」は利用可能とする。

### 7.5 持ち歩きロックbar

- page上部へstickyなbarを常時表示する。持ち歩きロックだけを理由に画面を覆うoverlayや内容の非表示は行わず、ロック中もbuffer・セッション・一覧の表示と更新、scroll、tab切替、日付選択、一覧取得を維持する。一覧取得を含むserver通信のdispatch後は、response受理まで通信中overlayによる全面操作遮断を優先する。
- `Normal`では「持ち歩きロック」を1 clickすると即時に有効化する。`Locked`では独立した状態blockを生成せず、44px以上の長押しbutton内へ主文言「操作ロック中」と補足「長押しで15秒間操作可能」を横並びで集約し、通常モードへ戻す`details`だけを次の行へ置く。barのpaddingとgapを抑え、34rem以下でもbar全体を汎用的な縦積みに切り替えない。`ArmedUntil`では「操作可能」と残り秒数の横へ44px以上の「今すぐロック」buttonを表示し、320px幅でもこの2要素を横並びに保つ。通常モードへ戻す`details`は次の行へ置く。
- `Locked`の長押しbuttonはprimary pointer、Space、Enterを受け付ける。pointerup、pointerleave、pointercancel、buttonのblur、window scroll、または1.0秒未満のkeyupでtimerを破棄し、stale timerが発火しても許可しない。keyboard auto-repeatは新しい長押しを開始しない。
- 状態名だけを`aria-live=polite`で通知する。`ArmedUntil`の残り秒数はlive regionの外へ置き、毎秒読み上げない。
- 「計測を破棄して完了」の確認表示は変更操作に含めず、確定dispatchだけが無操作期限を更新する。キャンセルは`ArmedUntil`と期限を維持し、期限切れでは確認表示を閉じる。
- 完了実績競合の確認は元の完了dispatch後も維持する。「加算して完了」「実績を維持して完了」「計測を再開」は共通guardを通る別の変更操作とし、一時許可中は各dispatchから15秒後へ無操作期限を更新する。
- 通常モードへの復帰はbar内の`details`に置き、「確認して解除」の操作だけが永続解除を要求する。

## 8. Communication and persistence matrix

| 操作 | server通信 | task保存 | localStorage変更 | 表示中一覧 | current task変更 |
| --- | --- | --- | --- | --- | --- |
| 初回表示 | `bootstrap`。読込終了後に`load_band` | なし | 各独立keyを読み、復元時に元keyを書き換えない | 保存済み1日分を復元 | なし |
| reload背景更新 | `bootstrap`後、保存一覧または保存選択日があれば保存日付のactive mode endpoint、view stateを破棄した場合は現在logical dateの`list_tasks`。読込終了後に`load_band` | なし | 成功snapshotとtagged一覧をversion 3のview stateへ保存 | 成功時だけ一覧全体を置換。失敗時は前回一覧を維持 | なし |
| 一覧mode切替 | 予定は`list_tasks`、完了は`list_completed_tasks`。読込終了後に`load_band` | なし | modeをview stateへ保存 | response全体でactive一覧を置換 | なし |
| 別tabから一覧への再進入に伴うmode変更 | 選択日が過去なら`list_completed_tasks`、それ以外なら`list_tasks`。読込終了後に`load_band` | なし | 選択日を維持して遷移先modeをview stateへ保存 | response全体で対応する一覧を置換 | なし |
| 負荷以外へのtab切替(一覧再取得が必要な場合を除く) | なし | なし | view stateを保存 | なし | なし |
| 負荷tabへの切替 | なし | なし | view stateだけを保存し、負荷dataは保存しない | 通常モードでは日別負荷、オフラインではρ推移を表示 | なし |
| 負荷内の表示切替 | なし | なし | なし | 選択した表示に切替 | なし |
| 負荷の「更新」 | 選択中の一覧、`load_band`、共有日が対象範囲内なら `rho_history` の順 | なし | なし | 直前の負荷dataを維持し、成功時に14日帯と28日繰返負荷を同時置換 | なし |
| 毎秒tick | なし | なし | なし。client stateからbufferを再計算 | なし | なし |
| 共有検索・日付入力の編集 | なし | なし | view stateを保存 | 取得済みrowをclient内で絞り込み | なし |
| 一覧・ρ推移の日付選択 | active modeに応じて`list_tasks`または`list_completed_tasks`。読込終了後に`load_band` | なし | 入力文字列をview stateへ保存 | responseのrowへ置換 | なし |
| 「全て」button | `list_all_tasks(cursor: None)`と全継続page。全page終了または途中失敗後に`load_band` | なし | なし | 全page成功時だけ一時bufferから置換。途中失敗は非公開 | なし |
| 全件取得の再試行・更新 | `list_all_tasks(cursor: None)`から再開。全page終了または途中失敗後に`load_band` | なし | なし | 成功時だけ置換。全件検索は維持 | なし |
| 全件検索 | なし | なし | 検索編集でview stateを保存 | client内で検索に一致する全行を表示 | なし |
| 自動セッション | `auto_session`。読込終了後に`load_band` | なし | session追加 | なし | なし |
| 一覧の「セッション」 | なし | なし | session追加 | 追加成功後にセッションtabへ切替 | なし |
| 一覧の「先送り」 | `Normal`は即時、`DeadlineLimited`と`RoutinePeriod`は行内確認後に表示日・期待plan全体付きで`safety marker`を保存して`defer_task`。成功または`defer_plan_changed`後に`list_tasks`。読込終了後に`load_band` | 表示日と現在日の遅い方の翌日から最初の空き時刻を探し、期限余裕に応じて通常延期、期限上限への短縮、次周期移動を選択 | 確認表示とキャンセルは一時UI stateだけを変更。送信前marker設定、確定応答後marker解除 | 成功応答時に同一taskの全segmentを除去して保存し、選択日の一覧を再取得。plan変更時は除去せず再取得。検索と日付入力を維持 | なし |
| 計測を破棄して再開 | なし | なし | sessionの開始時刻だけをclick時刻へ置換 | なし | なし |
| 計測を破棄して解除 | session削除成功後にactive mode一覧取得、終了後に`load_band` | なし | session削除。成功後にbuffer再計算 | 一覧再取得responseで置換 | なし |
| 記録して解除 | click時刻付きでsafety marker保存後に`record_session`。成功後にactive mode一覧取得、終了後に`load_band` | clickまでの実績保存1回 | 送信前marker設定とtimer停止。確定応答後marker解除。成功後session削除 | 一覧再取得responseで置換 | なし |
| 計測を破棄して完了の確認・キャンセル | なし | なし | card内の一時的な確認状態だけを変更 | なし | なし |
| 計測を破棄して完了の確定 | click時刻付きでsafety marker保存後に`complete_session(record_elapsed_seconds: false)`。成功後にactive mode一覧取得、終了後に`load_band` | 追加実績0、click時刻で完了するtransaction 1回 | 送信前marker設定とtimer停止。確定応答後marker解除。成功後に子session削除と親session追加を1回で保存 | 一覧再取得responseで置換 | なし |
| 記録して完了 | click時刻付きでsafety marker保存後に`complete_session(record_elapsed_seconds: true)`。成功後にactive mode一覧取得、終了後に`load_band` | clickまでの経過秒を加算し、click時刻で完了するtransaction 1回 | 送信前marker設定とtimer停止。確定応答後marker解除。成功後に子session削除と親session追加を1回で保存 | 一覧再取得responseで置換 | なし |
| 完了実績競合の再完了 | 元requestの期待実績だけを最新値へ変更し、safety marker保存後に`complete_session`。成功後にactive mode一覧取得、終了後に`load_band` | 最新実績とのCAS成功時だけ元の記録方針で完了 | 初回click時刻の停止を維持。再競合は最新値を更新し、成功後に子session削除と親session追加を1回で保存 | 一覧再取得responseで置換 | なし |
| 完了実績競合の計測再開 | なし | なし | 確認待ちを除いた開始時刻と最新実績でsessionを原子的に置換 | なし | なし |
| repository手動確認済み | なし | なし | commit済みで削除失敗したsessionを先に削除し、safety marker解除 | なし | なし |
| 持ち歩きロック有効化 | なし | なし | `enabled: true`を保存。失敗時もmemory上はロック | なし | なし |
| 持ち歩きロック一時許可 | なし | なし | なし。15秒の期限はmemoryだけ | なし | なし |
| 持ち歩きロック即時再ロック | なし | なし | なし。一時許可の期限だけをmemoryから破棄 | なし | なし |
| 持ち歩きロック解除 | なし | なし | `enabled: false`の保存成功後だけ解除 | なし | なし |
| 設定した開始境界(既定06:00) | なし | なし | なし | なし | なし |

### オフライン利用

オフライン画面の全タブではページ背景を `#f0ebf7` にする。一覧の「予定」「完了」の歯車内に「オフライン利用」、保存時点 (JST)、未送信件数を表示し、「オフラインで使う」の位置で「同期」を提供する。進行中のセッションや未送信の記録が0件でも同期でき、持ち歩きロック中と処理中は同期を無効にする。処理中のラベルは「処理中…」とする。歯車は一覧に重ね、セッション上部に同期欄を置かない。余裕時間の推定基準日は既存ラベルと同じ行に表示する。睡眠時間は通常・オフラインともラベルを「睡眠時間」だけとし、推定文言や基準日は付けない。

オフラインの予定一覧は通常画面の日付別一覧と行の表示処理を共有する。日別負荷の行を選ぶと、その日の予定一覧を開く。保存済みの日付は対象のbuttonを選択して日付欄を空にする。保存範囲外の日は日付欄に `YYYY/M/D` を入れ、未保存の案内を表示する。日付切替、検索、標準偏差順、タイムゾーン選択は端末内で行い、「先送り」「作成」は無効表示とする。「全て」は保存済み7日分の予定を日付順でまとめ、オンラインの全件一覧と同じ日付表示、空き日と日付境界、標準偏差順、検索、重複を除いた件数の計算を使う。日付ボタン、有効な日付入力、負荷からの日付選択、「完了」への切替で全件選択を解除する。全件選択は端末の保存形式に含めない。controlで「全て」から「完了」へ手動で移ると現在論理日を開き、空欄の日付送信は選択を維持する。準備・再起動・同期で通常画面と同じview stateを使う。行のキャッシュがない場合は選択日を `selected_logical_date` に保存し、同期後のbootstrapはその日付とモードで一覧を取得する。タブ往復で並べ替えを保持し、別タブから一覧へ戻ると、現在時刻のJSTの設定開始時刻区切りの論理日を基準に、選択日が過去なら完了、それ以外なら予定を開く。予定の歯車は保存済みスキップ設定の内訳を読み取り専用で表示する。各日付の予定から、端末に保存済みの完了タスクIDに一致する実タスク行を除いてから、行間の空き時間、検索結果、件数を求める。繰返の見込み行は表示する。表示中のタスクに競合がある場合と、競合を破棄して再取得を待つ場合は、行の操作欄に「要確認」を表示する。完了タスクを含む競合の詳細は「要確認」欄に表示する。同期結果は画面下部に2.5秒間表示し、タブ移動や入力を妨げない。

オフラインの「完了」は端末に保存した完了操作1件につき1行、分割操作1回につき完了子1行を表示する。完了時刻の日本時間の設定開始時刻で日を区切る。今日から7日前までの日付ボタンと日付入力、名前検索、表示タイムゾーン、時刻順切替は端末内で動作する。件数は検索後、実績合計と予実比は選択日の全行から求める。見積または実績が欠ける場合と見積合計0の予実比は `--` とする。実績0秒はオンラインと同じく完了時の見積に置き換える。分割子は同期前には操作IDで区別し、タスクIDのコピーは実IDのある行だけに表示する。

完了履歴は操作キューと同一のIndexedDB更新で保存する。準備時に実タスクのプロジェクト名を保存し、旧形式のデータは残っている操作から履歴を復元する。復元できない値は「—」とする。個々の送信確認や予定の再取得後も、このオフライン利用が終わるまで履歴を保持する。競合を破棄すると、削除した操作に対応する行だけが消える。すべて同期した後はサーバーの完了一覧を使う。

セッションは通常画面と同じカード、進捗バー、操作ボタン、空状態を描画する。保存した開始時刻と実績・見積から進捗を計算し、時間欄には経過時間も示し、セッション開始日の月日と表示タイムゾーン名は表示しない。「計測を破棄して完了」の確認をキャンセルすると計測を続ける。確定時はセッションを閉じ、完了状態と未送信操作を一括保存する。破棄した計測区間は余裕時間の推定に加算しない。空状態の自動セッションは無効にする。対応端末の時計は押下時の残り秒でタイマーを開き、ロック中・保存中・要確認時・残り0秒では起動を抑止する。タブ移動キーは使用可能な3タブを巡回し、入力中・IME変換中は無効にする。分割は対象タスクで経過が1秒以上のときに有効になる。

オフラインの余裕時間には、完了した実タスクについて、基準のbufferから差し引いた作業秒数から、そのタスクの反映済み計測秒数を引いた正の差分を加える。完了前の実績記録・分割による計測秒数も含める。完了状態と操作ごとの計測秒数を端末に保存し、送信確認後も予定の再取得までは補正を維持する。再取得時は新しい基準値と作業秒数を使い、未送信操作だけを反映する。競合の破棄では対象操作の補正を除く。基準の作業秒数を持たない旧データでは、再取得まで完了による差分を加えない。

`prepare_offline` は1回のrepository lockと同一scheduleから、日本時間の設定開始時刻区切りの連続7日の予定、日別14日・繰返28日の負荷、分割可能なタスクID、保存対象の親ごとの未完了の直接の子IDを返す。子は期間外も含めてツリーから取得し、完了時に次回を生成する繰返の親は引き継ぎ候補から除く。通常画面の「一覧」の設定から準備する。Service Workerは同一ビルドのHTMLとJS・WASM・CSSをCache Storageへ格納する。IndexedDBで準備済みcacheと作業状態を確定してからオフライン画面を表示する。

`prepare_offline`の要求には計測中のタスクIDを任意で含める。同じread lock内で、7日分の実タスクと有効な計測中のタスクについて、タスク自身から親へ順に既存の規則でURLを解決する。HTTP(S) URLが得られたタスクだけを`task_links`に含め、準備時と同期後の再取得時にIndexedDBへ保存する。

同じ応答の `buffer_work_seconds_by_task` は、基準のbufferで差し引いた論理日の作業秒数を実タスクIDごとに合算する。翌日以降の配賦と繰返の見込み回は含めない。

端末では元タスクIDで全予定行を更新する。分割では親の実績を維持し、見積から計測秒と見積の小さい方を引く。完了時は同じタスクの再開始を止める。最後の子を完了すると、保存した7日間の実タスク行から直接の親を選び、子の完了と同じ時刻で親セッションを同じIndexedDBトランザクションに保存する。新規親は子の表示位置を引き継ぎ、既に計測中の親は位置と開始時刻を維持する。親の全行と開始処理は同じ未完了の子IDを使って開始可否を判定し、解除後も手動で再開できる。予定時刻は準備時の配置を使う。親子情報のない旧データは準備時の開始可否で復元する。日別・繰返負荷は準備時刻付きで表示し、期間は固定する。起動時に準備済みの記録があれば通常のbootstrapに先立って復元する。

`sync_offline_operation` は操作UUID、タスクUUID、記録・分割・完了の種別、開始・終了時刻、期待実績、分割時の期待見積を受ける。従来の `complete` は今回の計測を加算する。`complete_without_recording` は確定時刻で完了し、既存実績を保持する。繰返の所要時間統計には通常画面と同じ除外条件を適用する。同じUUIDと内容には確定済みの成功を返す。異なる内容でのUUID再利用は競合とする。処理済み記録とタスク更新は1つのstorage transactionで保存する。端末は成功した操作を都度IndexedDBで確定し、競合はタスク単位で後続操作とともに保持する。端末は引き継ぎに必要な未同期の子を保存し、子の同期が競合した場合は、その完了に依存する親の記録・セッションも「要確認」にする。独立した操作は送信を続ける。同期後に予定・負荷を取得し、未送信と要確認がともに0件なら進行中セッションを通常画面へ戻す。保存の競合は版を照合して検出し、端末の最新状態を再読込する。

## 9. Error contracts

server errorは少なくとも次を識別可能にする。`retry_advice`が`retry`の場合だけ同じ操作の再試行を案内する。`manual_check`では同一requestをそのまま再送しない。

| code | 条件 | `retry_advice` | client動作 |
| --- | --- | --- | --- |
| `invalid_input` | UUID、日付、epoch、負の経過秒、範囲外 | `manual_check` | 入力の修正、またはsessionの破棄を案内する。 |
| `invalid_cursor` | cursorの形式・UUID・offset・順序・範囲が不正、snapshotが完了解放またはFIFO evictionで失効 | `retry` | 部分行を公開せず破棄し、`cursor: None`から全件取得を再試行する。 |
| `task_not_found` | UUIDに対応するtaskがない | `manual_check` | task状態の確認、またはsessionの破棄を案内する。 |
| `task_already_completed` | 完了済みtaskを記録・完了しようとした | `manual_check` | task状態の確認、またはsessionの破棄を案内する。 |
| `actual_work_conflict` | 現在実績と期待実績が不一致 | `manual_check` | 記録は従来どおり手動確認。完了で現在実績があれば、保持した計測の再完了または計測再開をcardで案内する。現在実績がなければ手動確認。 |
| `arithmetic_overflow` | 実績、進捗、日時計算が表現範囲外 | `manual_check` | task値または時刻の修正、またはsessionの破棄を案内する。 |
| `task_not_completable` | 未完了の子など既存完了条件を満たさない | `manual_check` | 未完了の子を含むtask状態の修正、またはsessionの破棄を案内する。 |
| `configuration_error` | 設定file、`busy_time_slot`、storage pathなどの設定不正 | `manual_check` | 設定を修正してworkerまたはserviceを再起動するよう案内する。 |
| `repository_unavailable` | lock競合またはrepository load失敗など、mutation開始前の一時的失敗 | `retry` | sessionを保持し、同じ操作の再試行を案内する。 |
| `operation_failed` | 上記codeへ分類できないtask tree、schedule、その他の操作失敗 | `manual_check` | sessionを保持し、task状態の手動確認を案内する。 |
| `repository_save_failed` | storageが未commitと確認できる保存失敗 | `retry` | sessionを保持し、同じ操作の再試行を案内する。 |
| `repository_state_uncertain` | storageへのcommit有無を確定できない保存失敗、またはその発生後に同じserviceがmutationを拒否した場合 | `manual_check` | sessionを保持してmutationを無効化し、repositoryの手動確認とworkerまたはserviceの再起動を要求する。 |
| `worker_unavailable` | worker停止またはresponse channel切断 | `retry` | 既存表示を保持し、接続回復後の再試行を案内する。 |

すべてのerror responseはcodeに対応した利用者向け`message`を持つ。validation、競合、task状態errorは`manual_check`であり、利用者が原因を修正するかsessionを破棄するまで同一requestをそのまま再送しない。例外として、完了の実績競合で非負の現在実績が返った場合だけ、利用者の明示確認後に期待実績を最新値へ置換した新requestを送れる。`repository_state_uncertain`を1回返したserviceはpoisoned状態とし、read操作は許可しても、workerまたはserviceが再起動されるまで後続mutationをrepositoryへ到達させず同じcodeで拒否する。再起動後も、利用者がrepositoryを手動確認するまではclient側でmutationを再送しない。一時的なrepository利用不能、未commitと確定した保存失敗、worker停止だけをtyped errorとして`retry`とする。

未知の`WebError.code`を受信した場合もpayloadを保持し、serverが返した`retry_advice`に従って表示と再送可否を決める。外側の`ServerFnError`は`WebError`ではないため、この表のcodeへ変換せず、client固有のtransport表示errorとしてoperationとtask scopeを保持する。readのtransport失敗だけを再試行可能とし、mutationのtransport失敗はsafety markerを維持してrepositoryの手動確認を要求する。

server操作ごとに`operation_now`は1回だけ取得し、経過秒算出、完了時刻、snapshotに共通利用する。

## 10. Compatibility

### 10.1 維持する契約

- CLI`働`以外のcommand文法とcurrent task遷移、およびCLI`働`と`荷`以外のrenderer出力
- CLIのtask未選択時no-opと成功時だけfocus解除する規則
- MCPのtool名、tool数、JSON schema、required field、default、response、error
- MCP `complete_task`の`task_id`、`finished_at`、`additional_actual_work_seconds`というwire入力
- Schronu-webのserver operationと`ServerSnapshot`を含む既存client/server wire field
- 既存の`work_sessions`、mutation safety、持ち歩きロックのlocalStorage schema。view stateは独立keyとして追加する
- YAMLを含むtask storage schema
- repository lock、transaction、rollback、state uncertainの区別

### 10.2 意図的に変更する契約

- CLI`働`の記録精度を分単位の更新から秒単位の加算へ変更する。
- CLI`働`は既存実績の秒端数を保持する。
- CLI`働 <minutes>`は負数を拒否する。
- CLI`荷`は8日窓・最大日表示から28日窓・1日平均表示へ変更する。
- Schronu-webの繰返負荷wireへ日付別作業秒数と28日分の全日可処分秒数を追加する。旧payloadの欠落は空mapとして補完して従来表へfallbackし、既存fieldは保持する。
- Schronu-webへ`list_all_tasks`のpage APIと`invalid_cursor` errorを追加する。既存endpointの入力、成功型、error情報は変更しない。

## 11. Test specification

### 11.1 Application

- 共通実績加算: 正常加算、0秒、未知UUID、完了済みtask、負数、期待値一致・不一致、加算overflow、失敗時無変更。
- `complete_task`: 期待値一致、競合、負の追加秒、overflow、未完了の子、完了済み、反復task生成、各失敗時の全状態不変。
- `record_session`と`complete_session`: 注入した開始0秒、click 60秒、server操作65秒で、記録実績とtask終了時刻がclick時点に固定されることを待機なしで検証する。終了時刻省略、開始前、epoch範囲外も検証する。browser時計がserver時計より進む場合はbrowser内の開始・終了差を実績へ反映し、完了時刻をserver操作時刻で上限化することも検証する。
- `complete_session`: 記録ありではclickまでの経過整数秒を加算し、記録なしでは開始時刻を使用せず追加実績0でclick時刻に完了すること。どちらも期待実績競合、反復task、未完了child、保存失敗の契約を維持し、成功responseがsnapshotとCLI判定による親情報を返すこと。親なし・未完了兄弟・反復生成では移行先なしとなり、Pending・未来開始の親もCLIと同じ判定になること。
- 完了後の親session引き継ぎ: 応答受信時刻、先頭・中間・末尾での子の表示位置継承、既存親と他sessionの位置・計測内容の維持、storageへの1回の保存とreload、marker・session保存失敗時の原子性と再送禁止、重複・古い応答の無視を確認する。
- 進捗計算: 開始時33%、100%、133%、見積0、長時間、乗算overflow回避。
- buffer: 正、0、負、設定開始時刻前後、日次終端前の固定`busy_time_slot`控除、隣接logical dateの除外を検証する。日次終端10分前で予定作業なしなら`+00:10:00`、日次終端ちょうどで予定作業なしなら`00:00:00`、日次終端40分後で予定作業なしなら`-00:40:00`、日次終端40分後で予定残作業62分なら`-01:42:00`となることを検証する。
- 時間表示: `Sleep`ではbuffer `+01:01:01`で`08:01:01`の通常色、`-00:01:00`で`06:59:00`の赤色、`-07:00:00`で`00:00:00`の赤色、`-07:00:01`で`-00:00:01`の赤色になることをcomponent testで検証する。 `Buffer`の符号・赤色・ARIA label、両表示の未取得、`Hidden`で取得状態にかかわらずパネルがないこと、および製品経路の定数接続も検証する。
- buffer segment集計: 単一segment、同一taskの複数segment、複数task、進行中segment全量、同一logical date内の過去segment、`scheduled_work_seconds`合計overflowを検証する。
- buffer更新: 実績変更後のschedule再生成と、日次終端の前後を問わず補正後の完了予定前のセッションが1件以上存在する間はbufferを停止し、セッション0件または全セッションが時間超過した間は実時間と同速で減算することを検証する。
- 先送りは、固定予定を避けた候補時刻、空きのない日の繰り越し、7日とも空きがない一覧、候補時刻による締切判定、固定予定変更後の保存拒否を実repository経路で検証する。次周期への移動では、開始・締切と別に次周期の空き時刻を保存し、空きがなくなった場合は保存を拒否して再取得した一覧からplanを省くことも検証する。
- read model: 指定日、開始時刻順、複数segment、schedule rank 0判定(task tree上の子の有無に非依存)、締切、候補なしの自動選定。
- 共有segment metadata: `get_schedule`の対応順を保つlogical date、設定した開始境界(既定06:00)、`rank == 0`だけを葉とする判定を固定し、CLI「全」、日付別Web、全件Webが共通helperを使用することを検証する。
- 全件read model: 全表示対象task/occurrence segmentとの1対1対応、順序、連続index、同一occurrenceの複数segment、親子、Pending葉、締切label・超過、500/501境界を実repository経路で検証する。
- 全件snapshot: 継続pageでrepositoryを再読込せず同じsnapshotを返すこと、欠落・重複のない全page、最終解放、8個上限のFIFO eviction、cursorの形式・境界・skip・replay・範囲・失効を検証する。
- 性能測定は契約testと分離し、501 segmentと2万segment相当のfixtureでschedule生成、先頭page、全page、serialized byte数、検索、全行projection、全行Dioxus描画を個別に記録する。

### 11.2 CLI互換性

- `働`引数なしでfocus開始からの完了済み整数秒を加算する。
- `働 <minutes>`で分の60倍を加算し、既存秒端数を保持する。
- task未選択no-op、0分、負数、時計後退、乗算・加算overflow、保存失敗を検証する。
- 成功時だけfocusを解除し、失敗時は保持する。
- command名、alias、引数個数を既存contract testで固定する。
- `荷`以外の正常時出力を維持し、`荷`は28日窓、28日合計、発生日数、1日平均の出力を固定する。

### 11.3 MCP互換性

- `tools/list` fixtureとgenerated schemaを変更しない。
- `complete_task`の入力default、成功response、application error、repository errorを既存contract testで確認する。
- MCP adapterが`expected_actual_work_seconds: None`を渡すことを確認する。

### 11.4 Client state

- localStorage round tripを検証する。
- view stateのround trip、存在しないtab名から`Session`への復元、1日分のatomic置換、空一覧、不正JSON、未知version、不正row、read/write失敗を検証し、障害がwork sessionやserver mutationをblockしないことを確認する。
- top-level JSON不正とversion不一致では空state、warning、元key維持、storage write blocked、`bootstrap`継続になることを検証する。
- entry不正と同一UUID重複では不正entryだけを除外し、初期化時はkeyを維持し、次のlocal state変更時にvalid entryだけでversion 1を書き戻すことを検証する。
- reload、timer遅延、browser時計後退で開始時刻基準の経過秒になることを検証する。
- session追加はserver callを生成せず、破棄はlocalStorage削除成功後だけ一覧再取得を生成し、削除失敗時は生成しないことを検証する。
- 一覧の手動session追加は`is_leaf == false`でlocalStorage、memory stateを変更しないことを検証する。
- bufferはsession 0件、snapshot以前からの復元session、snapshot後の途中開始、複数sessionの同時計測、単一・複数sessionの補正後の完了予定への到達、開始時に補正後の完了予定への到達済みのsession、sessionの個別破棄、全session破棄で、server bufferからsnapshot後の壁時計経過秒を1回減算し、各sessionの未送信進捗秒を個別に合算することを検証する。
- 破棄のlocalStorage保存失敗ではsessionとbuffer表示を維持し、server commit済みでlocal削除に失敗したsessionはbuffer計算上の計測中sessionから除外することを検証する。
- 同じlogical dateのread snapshot、実績反映済みmutation snapshot、設定開始時刻を跨ぐlogical date更新を新たなbuffer基準とし、page内開始と復元を区別せず各sessionの未送信進捗秒を新snapshotへ加算することを検証する。一覧再取得の繰り返しと正・0・負のbufferを含める。
- 記録と2種類の完了についてserver mutation成功、競合、保存失敗、worker停止、多重送信防止、global・manual safety block時のsession遷移を検証する。
- 3終了操作でclick時刻をrequestへ保持し、pending中のcard停止、補正後の完了予定時刻とclick時刻の早い方で打ち切る未送信進捗、単一・複数sessionのbuffer遷移、未commit確定error後の自動再開、transport切断・repository状態不確実時の確認完了までの打ち切りを注入epochだけで検証する。実時間のsleepやtimer待機は使用しない。
- 完了実績競合について、記録方針別の確認、初回click時刻でのcard・buffer停止、元requestを保った最新実績での再送、新request ID、再競合更新、成功cleanup、旧payloadのmanual block、計測再開の待ち時間除外とstorage失敗時の原子性を検証する。記録操作の競合は従来どおりmanual blockとなることを検証する。
- 4種類のセッション終了成功後に選択中または最新snapshotのlogical dateをactive modeのendpointで再取得し、response全体で一覧を置換することを検証する。終了errorでは再取得せず、server commit成功後のlocalStorage削除失敗では安全状態を維持して再取得することも検証する。
- 完了成功response受理時点でin-flightだった`list_tasks` requestを無効化し、その後にresponseが到着しても完了taskが復活しないことを検証する。完了成功後の再取得responseと、それより後に開始した明示的な`list_tasks` responseは適用されることを検証する。logical date境界を跨ぐ完了responseではsnapshotと日付buttonを更新し、反復taskは再取得responseに従うことを検証する。
- 各endpointの成功型がsnapshotを持ち、error型がsnapshotを持たず、clientがerror時に直前snapshotを維持することを検証する。
- error codeごとの`retry_advice`がerror表と一致し、`manual_check`では同一requestをそのまま再送しないことを検証する。完了実績競合だけは明示確認後に期待実績を置換した新requestを送る。
- 持ち歩きロックのkeyなし・正常値・不正JSON・未知version・読込失敗、元value維持、memory-first有効化、storage-first解除、一時許可非永続化を検証する。
- 単調時計による15秒境界と時計後退で再ロックすることを検証する。閲覧操作、確認キャンセル、一覧からのセッション追加では期限を延長せず、封印対象操作のdispatchごとに成否を問わず期限を15秒後へ更新することを検証する。完了実績競合の再完了と計測再開も同じguardを通す。
- 一時許可中に一覧と自動選定の各経路で最初のsessionを追加すると即時再ロックし、追加失敗、重複、自動選定結果なし、server error、1件以上からの追加では一時許可を維持することを検証する。
- actionとresponseの製品orchestrator経路で、最後のsession削除成功時だけセッションtabから一覧tabへ移ることを検証する。複数session、server失敗、localStorage削除失敗、他tab表示中では遷移しないことも固定する。
- 全件状態の未取得、取得中、取得済み、取得失敗、無効状態を検証する。page連結中は公開せず、最終成功でだけ原子的に公開し、途中失敗時にbufferを破棄してretryが`cursor: None`から始まることを固定する。
- request IDとcursorが一致しないstale response、mutation成功後の遅延responseを無視し、record・complete・defer成功だけが無効化することを検証する。localのセッション追加、破棄、再開では無効化しないことも固定する。
- 全件取得中のtab切替ではpage取得を継続し、日付別の取得開始後は古い全件応答を無視すること、完了後の再選択がserver effectを生成しないことを検証する。reloadでは日付別選択日と共有検索を復元し、全件選択・行を復元しないことを確認する。

### 11.5 UI and integration

- 固定された「セッション」「一覧」「負荷」「作成」の4tab、選択状態、callback、desktopで44px以上・46rem以下で40px以上の操作高、safe area、本文との非重複、通信中overlayとの重なり順をcomponent test、CSS contract test、browser目視で確認する。
- 負荷内の初期表示が通常モードでは「日別負荷」、オフラインモードでは「ρ推移」であること、「日別負荷」と「繰返負荷」を通信なしに切り替えられること、月曜始まりの28日map、全体・曜日・日付表の列と値、分母0の日付cellが差分と`--`表示かつ超過色になること、差分の正負と一致、今日の残り容量差分、曜日見出しと日付表の0容量表示、99%と100%の表示境界、100%超、同値sort、行強調、ARIA、旧payload fallback、320px幅の3行表示と横はみ出しなし、40px以上の日付buttonをprojection、component、CSS contract testで確認する。
- 通常比の追加検証: 正負・zero・分未満・100時間以上、今回task自身と未完了の子孫の実績から独立した計算、今回task自身と未完了の子孫の見積と完了済みの子孫の実績の合計、完了済みの実績0秒、別の繰返親の除外、複数segment・複数日、複数回と予測の混在、加算・減算overflow、DTOとwireの追加mapの保持と欠落時補完、全表示範囲と旧payload fallbackの6列・列位置、正負の色と0の通常色、320pxから1024pxの幅を検証する。
- 負荷tabの初回進入・再進入・再選択だけでは通信せず、初回表示・全tabからのreload・背景再試行・自動セッション・予定/完了/全件一覧の取得終了後に日別・繰返負荷を1回取得し、その終了後に表示tabにかかわらず共有日のρ推移を1回取得することをcomponentの製品応答経路で検証する。元の取得失敗・候補なしでも連動し、bootstrapと一覧の連続取得や全件の複数pageでは重複させず、古い・無効化済み・重複応答は無視する。背景通信のoverlay非表示、元のerrorと再試行状態、負荷取得失敗時の直前表示・手動再試行も確認する。
- 各tabで選択中の画面だけがDOMへ存在し、タイトルは存在せず、持ち歩きロックbarとbufferはセッションtabだけに存在することを確認する。barを隠した一覧・作成・負荷でも持ち歩きロックのmutation guardが有効であることを確認する。
- rank 0の一覧rowだけにセッションbuttonとclick listenerがあり、rank非0にはセッションbuttonとそのclick listenerがないことを確認する。日付別で先送りplanを持つ親taskには先送りbuttonとclick listenerがあり、通常は即時、期限制限・次周期移動は確認後だけ送信することを確認する。
- 日付parserは同日、未来、過去、年境界、完全日付、前後空白、不正形式、不正calendar日付、範囲overflowをcontract testで確認する。component testでは日付入力と検索のDOM順、入力・submit callback、正規化値の保持、曜日buttonでのclear、inline errorとARIA関連付けを確認する。ρ推移も同じ入力を使い、曜日buttonと前日・翌日の両方で一覧と選択日が連動すること、日付操作と選択中の日付が320px幅に収まることをbrowserで確認する。
- 完了modeの日付buttonが今日から7日前までの8件であること、年省略入力の直近過去日・閏年・Chrono下限、明示年の将来日を確認する。mode切替、日付操作、mutation後再取得がactive endpointを1回だけ選び、異なるmodeとstale responseを無視することを確認する。
- 完了表の4列、見積列の非表示、task名とProject名の上下順、行見出し、件数、空結果、localの分精度完了時刻、100時間以上、正・負・zeroの符号付き差と赤・青・muted色、task名だけの検索、read-only DOM、Project/task全文、320pxでの表全体の収まりと最終cell内scrollをcomponent/CSS contract testで確認する。集計はapplicationとserviceのtestで、現在logical dateの開始・現在時刻・日次終端、過去日の全日、現在時刻以前の`busy_time_slot`控除、利用可能時間0秒を確認する。
- 現在logical dateの完了集計は、Todo/Pending、同一taskの複数segment、実績0秒、予定外task、overflowをapplication testで確認する。CLI/Webでは「進行中」の秒精度表示と、過去・未来日での非表示を確認する。
- 正規化の単体testは全角・半角カナ、濁点・半濁点の結合形式、長音、漢字・数字・句読点を含む入力の変換結果を確認する。照合の単体testは濁点・半濁点の省略と明示が混在する検索語を確認する。3一覧の検索testはひらがな、全角カナ、半角カナによる一致と濁点省略時の一致を確認する。一覧検索は日本語の部分一致、ASCII大小無視、前後空白、空白だけ、不一致、同一taskの複数segmentをcomponent testで確認する。検索欄が日付buttonとtableの間にあること、入力callback、入力中だけのclear button、clear callback、空結果のstatus、非表示rowの操作listener不在を確認する。keyboardでclearした後に検索欄へfocusが戻ることをbrowserで確認する。
- 一覧を開いた時とreloadで復元した時の検索欄のfocusをオンライン・オフラインのbrowser testで確認する。Android・iPad・iPhoneでは自動focusを抑え、タップでfocusを当てられること、タッチ対応PCでは自動focusすることを確認する。通信を伴う一覧への復帰ではoverlay解除後にfocusが当たること、tab再選択、日付変更、一覧mode切替の後に自動focusが繰り返されないことも確認する。
- 分割task表示はapplication層の共通関数で分割判定、秒から分への切り上げ、`<segment分/total分>task名`の生成を固定する。日付別・全件のserver rowが生成済み表示名を運び、clientが無加工で表示すること、旧payloadは正規task名へfallbackすること、検索・セッション・先送り操作は正規task名を維持することをcontract testで確認する。
- 日付別は今日の先頭空き、task間の1分・秒端数・1分未満、重複segment、未来日の先頭非表示、末尾非表示をprojection testで確認する。全件は同日、翌日、1日以上の空き、複数日、不正日付、非昇順、検索不一致taskを挟んだ日付差、501行以上での日付差投影を確認する。日付別は検索中の分単位空き行非表示、全件は検索中の日単位空き行と境界線表示をcomponent testで固定し、4列結合と非操作性を維持する。
- storage version 3でactive modeとtaggedな予定・完了一覧、空成功、選択tab、共有検索文字列、日付入力がround-tripすることを確認する。version 2は予定modeへ移行し、version 1・未知version・破損値を復元しないこと、保存済み完了modeがbootstrap後に同じ日を`list_completed_tasks`で背景更新することを確認する。「全て」の行・cursor・選択は復元しない。
- 「全て」が曜日button群の先頭にあり、未取得、取得中、失敗と再試行、無効化後の自動再取得待ちと自動再取得、取得済みを製品orchestratorと`ListView`経路で確認する。取得中も日付入力が存在し、送信で日付別へ移ること、全件通信が全面overlayを出さないことを固定する。
- 共有検索の前後空白、Unicode小文字化、部分一致、空検索、日付別・全件の往復、無効化後とreload後の保持を確認する。検索中も解除後も描画上限がかからないことを確認する。
- 全件tableは取得完了後に一致する全行を描画し、`segment_index`をkeyにすること、予定を`YYYY/MM/DD(曜)`で表示すること、親の空操作cell、葉のセッション追加だけ、同一UUID全segmentの追加済み表示を確認する。
- 一覧は320px、360px、412px (Pixel 7 Pro)、46rem、1024pxで確認する。全幅で操作、予定、標準偏差、taskの順、可視header、32px以上の1行row、左端の各幅44pxの「＋/✓」と「→」、日付別のrank非0の実taskでは左44pxを空けた右側の先送りと全件のrank非0の空cell、固定された日付付き予定と締切色、task名cellだけの横scrollを確認する。長いtask名と複数segmentでもtask名cellの縦scrollbarとviewport全体の横scrollが発生しないことを確認する。
- 標準幅では全件tableの`44px 8.25rem 60px minmax(0, 1fr)`と日付別tableの`88px 6rem 60px minmax(0, 1fr)`をCSS contract testで固定し、task名cell内の横scrollだけを許可することを確認する。
- 320px、360px、544px、1024px幅で日付欄と検索を1行に配置し、日付欄は通常154px幅、coarse pointerでは162px幅となることをCSS contract testとbrowserで確認する。日付入力・内包する「→」button・検索欄とclear buttonは通常36px、coarse pointerでは44pxとし、`2026/11/07`が読め、検索入力中と日付error時にも重なりやpage横scrollがないことを確認する。検索clearの表示で欄の幅が変わらず、日付errorが入力行の下へ全幅表示されることを確認する。「→」の中央揃え、日付buttonの高さ36pxと横スクロール、34rem以下のbuffer圧縮を維持する。
- touch/mobile emulationでは全buttonのタップ後にhover配色が残らず、`:active`と`:focus-visible`が機能することを確認する。desktopのhover可能なfine pointerでは既存hover表現と、選択済み日付buttonの緑背景・白文字が維持されることを確認する。
- 6操作buttonのlabel、ARIA名、意味別class、全幅で左列1→2→3・右列4→5→6の3段配置を確認する。390×844pxの1セッションでは固定tab barより上に全操作が見えること、320px幅では文字切れと横はみ出しがないことを確認する。
- 「計測を破棄して再開」で開始時刻だけがclick時刻へ更新され、他のsnapshot、session数・順序、tab、一覧を維持することを確認する。保存失敗と安全停止中の拒否、背景更新中の成功も確認する。
- 「計測を破棄して完了」の最初のclickでは通信せず、card単位の確認表示、キャンセル、確定時の1回だけのtyped callbackを確認する。
- 完了実績競合では通常の6操作をaccessibility付き確認groupへ置換し、記録方針ごとの正確な文言、`HH:MM:SS`、計測再開と再完了のtyped callbackを確認する。
- 確認表示ではtimerが進み、終了操作のdispatch後は注入したclick時刻でcardが停止することを確認する。
- 33%、100%、133%、見積0、buffer正負の表示を確認する。30分見積・40分実績では133%と残り20分が同時に表示されることを確認する。開始、完了予定、残り・超過が同じtiming領域にあり、semanticな`time`要素と識別可能なARIA labelを維持することをcomponent testで確認する。
- 320px、360px、412px (Pixel 7 Pro)、46rem、1024pxでsession cardのtiming領域が折り返さず、task名、timing、progress、操作の順序とdesktop layoutを維持することをCSS contract testとbrowser目視で確認する。
- 通信matrixの各操作についてrequest件数を確認する。
- 全件取得を除く利用者起点のserver通信では全画面待機表示と背面の`inert`が即時に有効になり、最後のresponseまで維持されることを確認する。全件取得とreload背景更新ではoverlayを出さず、前者は一覧内statusとtab切替中のpage継続、後者はstale表示、再試行、成功時だけの一覧置換、失敗時維持、local操作許可とserver依存操作の二重guardを確認する。
- 持ち歩きロックbarのsticky表示、3状態、残り秒表示、`aria-live`対象、通常モードへの確認付き復帰を確認する。`Locked`では状態文言が44px以上の長押しbutton内にあり、独立した状態blockがなく、解除`details`だけが次の行にあることと、34rem以下でも汎用縦積み規則を適用しないことをcomponent testとCSS contract testで固定する。
- pointer・Space・Enterの1.0秒長押し成立と、pointerup・leave・cancel・blur・window scroll・短いkeyupでの中断を確認する。
- ロック中も画面表示・更新、scroll、tab切替、日付選択、一覧取得が機能し、封印対象操作が無効になることを確認する。オンライン・オフラインの日付別一覧と「全て」で「＋」から計測を開始でき、セッションtabへの遷移後もロックが続くことを確認する。破棄完了の確認は一時許可を消費せず確定時に消費し、完了実績競合の再完了・計測再開は新たな許可を消費することを確認する。
- 2件以上の同時計測とreload復元を確認する。
- 端末設定、日本時間、地域の切り替えでepochの表示時刻が変わり、日をまたぐ表示に月日がつくことを確認する。reload後の設定復元と、一覧の日付が日本時間のserver返却値に従うことを確認する。
- UI表示文字列を検索し、「フォーカス」が存在しないことを確認する。
- server featureのtest・clippy、wasm32 check、Dioxus web buildを実行する。
- rootで`cargo fmt --check`、`cargo clippy --locked --all-targets -- -D warnings`、`cargo test --locked`を実行する。

### 11.6 Obsidian操作の回帰検証

- Macだけで表示・オンラインの個別取得・起動を行い、Mac互換識別のiPad、iPhone、Windows、Linux、判定不能では各操作を行わないことを確認する。
- endpointから実serviceまで、不正UUIDと不存在を区別し、root・子・孫で同じUUIDと設定vaultを使い、特殊文字をencodeし、保存しないことを確認する。
- 取得中・失敗・再取得、削除後と旧要求の遅延応答、ロック中・背景更新中の起動、通常通信中の拒否、同期errorの消去を製品handlerとcardのclick経路で確認する。
- オフラインのMacでは保存範囲のカードのボタンが再読み込み後と持ち歩きロック中も使え、非対応端末では非表示になることを確認する。保存済みURIは共通の起動処理へ同期的に渡す。
- 320px幅、390×844px、desktop、長いtask名、複数sessionで非重複と既存6操作の表示を確認する。実Macで外部起動と復帰後の計測継続を確認する。


## 12. 現行UIの置換対象

次は互換性を維持せず、削除または置換してよい。

- `today_text`をそのまま表示する単一画面
- 60秒ごとの自動server refresh
- today text専用のclient refresh state
- today text専用worker commandおよびendpoint
- 現行component階層とCSS

専用worker threadというrepository操作の直列化方針は維持し、today text専用interfaceを9つの型付きWeb操作へ置換する。旧経路を互換目的で残さず、未使用APIとtestを整理する。

## 13. 要件対応表

| 仕様箇所 | 対応要件 |
| --- | --- |
| 2、3、4、8 | REQ-NFR-001..007、REQ-NET-001、REQ-APP-001 |
| 3.4、6.1、7.2 | REQ-SESSION-001..007、REQ-AUTO-001..004 |
| 5 | REQ-APP-001..004、REQ-COMPAT-001..005 |
| 6.2、6.3、7.2、11.6 | REQ-CARD-001..020 |
| 4.4、4.5、4.8、7.4、9、11 | REQ-ACTION-001..018 |
| 6.4 | REQ-BUFFER-001..010 |
| 3.3、3.4、4.2..4.4、6.1、6.5、7.3、7.4、8、11.5 | REQ-LIST-001..037 |
| 6.1、7.1、8、11.4、11.5 | REQ-COMMON-001..007、REQ-NET-001、002、008、010 |
| 3.4、6.6、7.5、8、11.4、11.5 | REQ-LOCK-001..010 |
| 10、11 | REQ-COMPAT-001..005、全受入条件 |


### 見込みのスキップ

`LoadData.repetition_skip_sources`は生成元UUID・名前、生成状態のtoken、完了日基準かどうか、保存済みの締切例外、次回スキップ予約、schedule全体の最初の見込み締切を返す。旧payloadの欠落時は空一覧とする。日付別・全件のfilterやpage分割によって「次の1回」の対象を変えない。serverで確定したsourceと既存のoccurrence keyの締切を照合して操作可否を判定する。

`set_repetition_skip`は`source_task_id`、`deadline_epoch_ms`、`expected_first_deadline_epoch_ms`、`expected_generation_token`、`skipped`を受ける。締切基準は`deadline_epoch_ms`、完了日基準の追加は`expected_first_deadline_epoch_ms`を指定し、完了日基準の取り消しは両日時をnullにする。serverはstorage lock内で最新repositoryとscheduleを読み、生成元の基準と指定回の存在を検証してtransaction保存する。同じ設定への更新はno-opとし、消費済み予約の古いrequestは期待する最初の回または生成tokenの不一致で拒否する。生成tokenには生成元の最後の子UUIDを使い、別の実体回を完了した場合も新しい子の追加を検出する。

見込み行の44pxの「⋯」は行内確認を開く。確認groupへfocusを移し、日時指定または完了日から次回を1回飛ばす意味を示す。共通の変更guardをbuttonと確定handlerの両方に適用する。読み上げ名はタスク名と「見込みの操作」を含める。保存済み設定が1件以上ある場合、オンラインの予定一覧の歯車メニューに「スキップ設定 (N)」の開閉buttonを表示する。日付別と全件一覧で共用する。メニューと内訳は一覧の上に重ね、設定が多い場合はメニュー内を縦scrollする。touch時の高さ44pxとfocus表示を維持し、最後の設定を取り消すとbuttonと設定欄を非表示にする。設定欄には生成元名、表示timezoneでの例外日時または次回予約、取り消しbuttonを表示する。実task行の「＋」「→」は既存の操作を使う。

clientはrequest IDとmutation safety markerを持って1回送信し、成功後は対象回の古い予測行を除外し、保存成功した設定をmemoryへ反映して古い負荷応答を無効化し、既存の一覧・全件・負荷の再取得経路へ接続する。結果不明は共通の手動確認へ移す。締切例外は保存されたまま実生成と見込みの両方で除外し、完了日基準の予約は次回タスク生成と同じ保存で消費する。

見込みは実体化のトリガーとなる直前回の完了予定を待ち、次々回以降もこの順序を連鎖させる。`repetition_start_time`と前倒し日数から求めた開始時刻より早めず、完了予定より前になる場合だけ遅らせる。実行可能になった後は既存の優先順位に従う。見込みの固定開始がトリガー完了より前なら、完了後へ予約を遅らせる。この配置規則は共通scheduleを使う一覧、負荷、オフライン用データにも適用する。開始テンプレート、予測期限、実際の完了時の次回生成規則は維持する。

完了日基準の見込みは未完了の実体回を起点に展開する。次回生成後に完了済みの古い回を起点としてスキップ済み相当の予定が再表示されることを防ぐ。

### 日付別のρ推移

オフラインでは、準備時に予定と同じschedule・観測時刻から7論理日分のρを生成してIndexedDBに保存する。「負荷」の「ρ推移」では予定一覧と同じ保存日buttonを使い、「前日」「翌日」は移動先が保存範囲内のときに使える。グラフで選択した秒の補正済み残量から両ρの式を表示する。一覧とρ推移は選択日と日付入力を共有し、ρ推移の日付操作で「全て」を解除する。選択日の保存がない場合だけ端末の現在論理日を保存範囲に収めて初期日とする。保存範囲外は両画面に選択日と未保存の案内を表示する。グラフを開くか日付を切り替えると、当日は端末の現在時刻を秒単位で表示範囲に収め、過去日は日次終端、未来日は設定開始時刻を初期時刻とする。時刻選択は時計の更新中も保持し、オンラインと同じグラフで予測を示す。保存時刻は灰色、現在時刻は青色の縦点線で示し、凡例に両方の名称を表示する。各線は対応する論理日(JST 設定開始時刻区切り)のグラフの範囲内に描く。保存時刻の線は固定し、現在時刻の線は端末時計に合わせて毎秒更新する。2本が重なる位置では灰色と青色の点が交互に並ぶ。時刻選択と、保存時の実績・予測の境界は独立して保持する。ρ未保存の旧形式は「この保存データにはρ推移がありません」と表示する。

オフラインの予測は、各実タスクの日別初期残量と予定区間を対応付ける。「記録して完了」「計測を破棄して完了」の完了秒で予定消化を止め、その時点の残量を解放する。同じ実タスクの翌日配賦にも適用する。他のタスクと反復の見込み回は保存した予定を使う。分割・実績記録は完了による残量解放の対象外とする。既存の端末完了履歴で補正を復元し、同期途中は送信確認後も維持する。予定の再取得で基準値を更新して未同期完了だけを重ね、競合を破棄したら対応する補正を取り消す。

ρ推移の上段に予定一覧と同じ曜日buttonを置く。オンラインでは現在論理日からの8日分、オフラインでは保存日を表示する。下段に「前日」、一覧と共通の日付入力、「翌日」、確定した`YYYY/M/D(曜)`を並べ、狭い幅では確定日を次の行に送る。土・日の文字には日別負荷と共通の色token(青は`--blue`、赤は`--red`)を使い、括弧と平日は通常の文字色とする。日付入力の形式と年省略時の解決は予定一覧と同じとし、曜日buttonでは入力とerrorを消去し、日付入力の確定と1日移動では日付を`YYYY/M/D`で入力欄へ反映する。オンラインのρ推移で日付を変更すると画面に留まり、同じ日付の一覧を取得する。「全て」を表示していた場合は日付別選択へ切り替える。現在論理日はserver snapshotに従い、設定した開始時刻から設定上の日次終端までを表示する。当日は観測時刻と対象の計測区間末尾のうち遅い方までを実績、その後の日次終端までを予測として描く。今日を含む28日間から未来日を選択でき、未来日は全区間を予測として描く。過去日は既存の完了記録から日次終端まで描く。

読み取りAPI `web_rho_history` は1回のstorage読み取りで完了記録、反復分類、未完了残量、観測時刻、選択可能な最終日、予測用の予定区間・作業秒数・反復分類、論理日の表示範囲と各分の利用可否を返す。完了は選択した論理日に属する全件を含み、日次終端後の完了も含める。完了前の作業区間は実績秒から逆算し、その区間内で見積もりを消化して0で止め、完了時の残差は同じ時刻で落とす。今日の未完了分は実体taskをIDで一意に数え、取得時の残量を全区間へ加える。オンライン・オフラインとも、実タスクIDで当日の残量・系列・予定区間を計測セッションと対応付ける。着手時の残量と当日の配賦量を上限に秒単位で消化し、残量が0になった後も計測区間は着手からの全時間を使う。予測は実績末尾の残量から始め、以後の同じタスクの予定消化を残量までに制限する。再取得した完了済みタスクは完了記録から描く。過去日は完了記録のみを使う。固定表示のtaskでも祖先の繰返間隔から分類する。

オンライン・オフライン共通で、予約情報と計測中セッションがある場合、実績末尾から先の予測を組み直す。保持中で最初に開始したセッションを先頭に残見積分を消化し、後続の通常タスクは保存順を保って重複を避けるよう後ろへずらす。開始時刻が同じ場合は保存されたセッション順を使う。保存予定を過ぎた未消化分も予測へ引き継ぐ。利用不可枠では作業を止め、固定予約は元のwindowを維持してその間の通常作業を中断・再開する。固定予約自身の作業量はwindow長と区別して均等に消化し、計測中の固定タスクを含めタスク単位の残予算を超えて消化しない。日次終端までに収まらない作業は残し、終端後の消化を繰り上げない。補正は予測のみに適用し、実績、予定一覧、実際のセッション状態は変えない。予約情報または計測中セッションがない場合は従来予測を維持する。予約情報のない旧保存データは、更新後のオフライン準備で新しい予測を利用する。

時刻は秒単位で扱い、秒未満を切り捨てる。Webの残り利用可能時間Aは、現在の枠が利用可能なら枠の残り秒数に、後続の利用可能な分の秒数を加える。利用不可枠ではその枠の秒数を加えず、残り利用可能時間は横ばいになる。作業残量を秒単位で減らす一方で利用可能時間を分単位で丸めると、分の境界付近で分母が一度に減り、折れ線が細かく跳ね上がる。Webでは分母も秒単位にしてこの段差を取り除き、完了時の残差の落下は保持する。CLI「暦」は分丸めを使うため、Webと値が異なる場合がある。単発残量O、反復残量Rを用いてrep=(O+R)/A、one=O/(A−R)とし、ρの算出式は「暦」と共通で、Webの実績・予測の折れ線、交点、スライダーは同じ秒単位の残量と残り利用可能時間を使う。各系列で分子が0ならρは0、分子が正で分母が0以下なら∞とする。実績・予測とも、1.1以上の値と∞は「≧1.1」の高さに描く。縦座標はSVGの高さ136に対して、ρ=0をy=130、「≧1.1」をy=14とする。折れ線はしきい値をまたいで連続させ、計算式には選択時刻のρとLqを表示する。緑帯は0〜0.7とする。グラフを表示する全日付でρ=1.0に既存のグリッド線と同じ色・太さの全幅の実線と縦軸ラベル「1.0」を表示する。基準線は背景より手前、データ系列より奥に描画する。分境界と作業イベントを基点にし、ρの曲がり方や上限に応じて描画点を補う。

グラフ下には両系列の折れ線の交点と、作業実績から得た谷を時刻順に表示する。

- ρ=0・1の交点は描画点間の線形補間で求める。ρ=0では、その高さに達するか離れる端点を対象にする。ρ=1では各系列の線分の始点が1未満、終点が1以上の場合に、1に達した時刻を記録する。
- 谷は赤字・枠なしの「∨12:00」で表示する。完了実績の区間(完了時刻から実績秒数を逆算)と端末の計測区間を重ね合わせ、次の着手が確認できた作業間の空白で、利用可能な時間が連続180秒以上ある区間の開始時刻に付ける。利用不可の時間帯で区間を分ける。見積もりが0秒または1秒の作業では、超過分(実績秒数 − 見積秒数)が60秒を超えた場合だけ着手時刻に付ける。計測中は着手からの経過秒数を実績として判定する。同じ表示分の谷は1件にまとめる。
- ρ=0は「⓪12:00」とし、文字色に日別負荷の負値と同じ`--green-dark`を使う。ρ=1は「①12:00」とし、正値と同じ`--red`を使う。全体だけの交点は全体の青枠、単発だけの交点は単発の橙枠、両系列の印は枠なしとする。読み上げ名に系列・種類・時刻を含める。
- 分未満を切り捨て、日付境界をまたぐ`HH:MM`形式(例: `24:30`)で表示する。同じ分・同じ種類の印は1件にまとめる。その分の横位置に目盛りを置き、ラベルはグラフ幅内に寄せ、記号と枠を含めて横に重なる場合は空いている最上段に置く。同じ分の異種の印は⓪、①、∨の順に配置する。開始・中間・終了の固定ラベルは省く。

表示には日別負荷の色token(青=全体、橙=単発)を使う。両系列とも実績は実線、予測は破線とし、予測区間に薄い背景と「予測」を置く。オンライン・オフラインとも、スライダー直下に選択時刻と「実績」または「予測」を同じ行高で下揃えにする。その下にはrep ρ、one ρの順にCLIと同じ計算式とLqを表示する。分母の余り時間は両式でA−O−Rを使い、時間と分/60を同じ符号で表示する。Lqは丸める前のρからρ/(1−ρ)を計算し、ρが1以上なら `inf` とする。ρは小数2桁、Lqは小数1桁で表示する。各式の左端に系列色を添え、表示領域が400px以下なら分子・分母・結果を別々の行にそろえる。式の下の時分秒形式の残量・残り利用可能時間の欄は省く。日付・観測が変わったときに生成した系列を時刻選択時に参照する。既存の日別負荷の単発バッファ設定は適用しない。


今日の予測は観測値から連続し、実taskの取得時点の残量を、予定された作業区間で消化する。区間内は作業秒数を均等配分し、固定予約のwindow長とは区別する。待機中は残量を維持する。未来日は実taskと生成された反復発生を含め、各論理日に配賦された作業秒数を初期残量にする。分割予定を重複集計せず、日付境界の配賦では整数秒を保存する。日次終端後の消化を繰り上げず、未消化なら終端に残量を残す。拘束時間と重なる予定の配置は既存schedulerに従う。

今日の初期選択は観測時刻(表示範囲内へ制限)、未来日は設定開始時刻とする。ClientStateは選択日を使い、日付を設定していない場合はサーバーの現在論理日に従う。最後に成功したρの結果は取得日とともに保持し、同じ日付の再取得失敗時は表示を維持する。過去日も共通更新で再取得する。今日から27日後を超える場合は一覧の日付を保持し、ρ推移に「対象範囲外」を表示する。storage formatの変更は伴わない。

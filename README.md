# Schronu

Schronu (スロン) : タスクの抵抗感を減らして前に進んでいくための1人用タスク管理ツール

## 動作環境

* macOSを正式な動作確認対象としています。
* その他のUnix系OSでは動作する可能性がありますが、継続的な動作確認は行っていません。
* Windowsには現在対応していません。

## 開発と検証

Rust toolchainは[`rust-toolchain.toml`](rust-toolchain.toml)で1.97.1に固定しています。依存関係は追跡済みの`Cargo.lock`を使い、通常の検証では次を実行します。

```shell
cargo test --locked
cargo test --locked -p schronu-shared
cargo fmt --check
cargo clippy --locked --all-targets -- -D warnings
cargo clippy --locked -p schronu-shared --all-targets -- -D warnings
```

Rust versionまたは依存関係を更新する場合は、`rust-toolchain.toml`と`Cargo.lock`を同じ専用PRで更新し、上記の全検証を通してください。

CLIとWebで共有する副作用のない処理は、外部crateへ依存しない`schronu-shared`に置きます。作業時間の計算は`work_time`、名前のURL除去は`task_name` moduleで分け、ファイル操作やWeb専用の表示処理は利用側に置きます。

### schronu-web

`schronu-web`は、複数の作業セッション、予定・完了を切り替える8 logical dates分の一覧、全schedule segmentのオンデマンド一覧、今日から14日間の負荷帯と今日から27日後までの繰返負荷集計を扱うDioxus fullstack applicationです。Web UIのセッションはSchronu本体のcurrent taskとは独立しており、複数taskのtimerを同時に進められます。セッションと1日のbufferはbrowser内で1秒ごとに再計算し、このtickだけではserver通信を行いません。

一覧の「予定／完了」右端の歯車で表示時刻の設定とオフライン利用の準備ができます。手順は「[オフラインで使う](#オフラインで使う)」を参照してください。表示時刻の初期値は端末のタイムゾーンです。選択はブラウザに保存され、サーバーと一覧の日付は日本時間を使います。

Webのタスク名・プロジェクト名・繰返名は、CLIの保存先directory名生成と共有する規則で、小文字の最初の`http`から行末までを表示時に除去する。除去した場合だけ末尾の空白を整え、空白だけになる場合は「(タスク名なし)」を表示する。確認文とARIA labelも同じ表示名を使う。保存名、入力値、検索・並び順、通信payload、リンク先は元の名前を保持する。

開発環境にはDioxus CLI 0.7.10とWASM targetが必要です。

```shell
rustup target add wasm32-unknown-unknown
cargo install dioxus-cli --version 0.7.10 --locked
~/.cargo/bin/dx --version
```

`~/.cargo/bin/dx --version`が`dioxus 0.7.10`を表示することを確認してください。Homebrew版Denoも`dx`という名前の`deno x`commandを提供するため、PATHの順序によっては裸の`dx`がDioxus CLIを指しません。以下では名前の衝突を避けるため、CargoがinstallしたDioxus CLIをabsolute pathで実行します。

repository rootから日本時間で起動します。task storageと設定はCLI・MCPと同じ`SCHRONU_STORAGE_DIR`、`SCHRONU_CONFIG_PATH`で指定し、相対pathの解釈違いを避けるためabsolute pathを推奨します。

```shell
SCHRONU_STORAGE_DIR=/absolute/path/to/tasks \
SCHRONU_CONFIG_PATH=/absolute/path/to/schronu.yaml \
TZ=Asia/Tokyo \
~/.cargo/bin/dx serve --locked --web --package schronu-web
```

`git bisect`や`git checkout`でWeb assetを含むcommitを切り替えた後、`dx serve`が切り替え前のCSSを配信し続ける場合があります。sourceと表示が一致しない場合は、実行中の`dx serve`を停止してからDioxusの生成物だけを削除し、上記commandを再実行してください。`target/`全体を削除する必要はありません。

```shell
rm -rf target/dx/schronu-web
```

起動後は`http://127.0.0.1:8080`を開きます。application serverは`127.0.0.1`へ固定しており、認証は設けていません。Dioxus CLIの`serve`へ外部addressを指定しないでください。

ページ内では`Ctrl+Shift+←`または`Ctrl+Shift+H`で左、`Ctrl+Shift+→`または`Ctrl+Shift+L`で右のtabへ移動します。「セッション」の左は「作成」、「作成」の右は「セッション」です。検索欄や作成フォームなどのテキスト入力欄にフォーカスがある間も移動できます。IME変換中や、日付ピッカー・チェックボックスなどでは各操作を優先します。

「作成」tabではタスク名と任意の見積分数から、CLIの`新`と同じルートのプロジェクトタスクを作成します。見積省略時は15分です。作成日の初期値は「7日後の論理日で作成」で、「今日の論理日で作成」も選べます。選んだ論理日の設定開始時刻を保留解除時刻とし、CLIの`新`と`new`は7日後の論理日の設定開始時刻を使います。成功後はtabに留まり、入力を空にして作成日を初期値に戻します。次に一覧へ入る時に最新の予定を取得します。Webの作成はCLIのフォーカスを変更しません。

日付別・全件・完了一覧では、実タスク名をclickすると`task_id`だけをclipboardへcopyします。キーボードのEnter・Spaceでも操作できます。成功時は画面下部へ1.5秒、失敗時は4秒通知し、閉じる操作は不要です。親タスクも対象ですが、「見込み」行は対象外です。

初回表示ではlogical date、buffer、日付選択肢を取得します。前回表示がlocalStorageにあれば、直前のactive modeと1日分の予定または完了一覧、選択tab、共有検索文字列、日付入力と作業中セッションを先に復元し、背景で最新状態を確認します。保存一覧は確認に失敗しても消さず、予定なら保存日付の`list_tasks`、完了なら`list_completed_tasks`が成功した時だけresponse全体で置換します。「全て」の選択、取得結果、取得状態、cursorは保存しません。表示状態は同じkeyのstorage version 3で保存し、version 2は予定modeとして移行します。version 1、未知version、不正な保存表示は破棄し、`bootstrap`後に現在logical dateの予定一覧を新規取得します。保存表示がない場合も通常shellを表示し、睡眠時間と一覧を未取得として扱います。セッション画面の睡眠時間は、Web表示用の基準睡眠時間420分へ現在のbufferを加えた値です。bufferが負なら、加算後の睡眠時間が正でも赤く表示します。

セッションが0件のときは「自動セッション」の横に任意の分数入力を表示します。空欄なら従来どおり優先度で選びます。正の整数を入力するとCLIの`全 <分数>`と共通の規則で、指定分数**未満**の残作業時間が最大の着手可能なtaskを1件選びます。ちょうど指定分数のtaskは含めません。分割taskもtask全体の残作業時間で判定します。不正な分数は送信せず、候補がなければセッションを追加しません。

セッションcardのtask名を選ぶと、CLIの「開」と同様にそのtaskから親へたどって最初のURLを探し、新しいbrowser tabで開きます。URLがない場合はtask名を通常の文字で表示します。持ち歩きロック中も利用でき、セッションやtaskの状態は変更しません。

一覧tab上部の「予定」「完了」でmodeを切り替えます。セッション、作成、負荷のいずれかへ移動してから一覧tabへ戻る場合は予定modeへ戻り、直前の選択日の予定一覧を取得します。一覧tabを表示したまま再選択する場合と、一覧tabを表示したままreloadする場合はactive modeを維持します。予定は今日から未来7日と先頭の「全て」を表示し、「全て」を初めて選択した時とtask更新で無効化された後にだけ全件取得を開始します。`get_schedule`の全segmentを500行単位で取得して一時bufferへ連結し、全pageが成功した時だけ検索欄とtableを公開します。取得中、失敗、無効化は一覧内へ表示し、失敗時の「再試行」はcursorなしの先頭pageから取得し直します。取得中もtab、日付button、日付入力を操作でき、日付別へ移動しても取得を継続します。

完了modeは今日、昨日、7日前までを降順表示し、`完了、実績、予実差、タスク / Project`の表をread-onlyで表示します。実績が0秒の場合は見積時間を実績として扱います。完了時刻は秒を切り捨てたlocal `HH:MM`、実績は100時間以上も省略しない秒精度`HH:MM:SS`、予実差は実績から見積を引いた`+/-HH:MM:SS`です。予実差の正値は赤、負値は青、zeroはmuted色で表示し、色にかかわらず符号を保持します。見積値は表へ表示しませんが、予実差の計算には引き続き使用します。表の上には、選択日全体の実績合計、`busy_time_slot`を除いた利用可能時間、実績合計が利用可能時間に占める記録率、その日に完了した全taskの実績合計が見積合計に占める予実比を表示します。予実比は進行中実績を含めず、合算後に四捨五入した整数%を100%で制限せず表示し、見積合計が0秒なら`--`です。現在logical dateの利用可能時間は設定した開始時刻からserver観測時刻と日次終端の早い方までとし、過去日と明示した未来日は従来どおり設定した開始時刻から日次終端までとします。利用可能時間が0秒なら記録率は`--`です。空日でも4項目を表示します。最終列は1段目にtask名、2段目にProject名を表示し、両方を省略せずDOMへ保持します。狭い画面でも表全体は横scrollさせず、長いtask名とProject名だけを最終cell内で横scrollできます。共有検索は前後空白を除いたUnicode小文字化によるtask名だけの部分一致で、Project名は検索しません。検索は表と件数だけを絞り、4項目の集計は選択日全体の値を維持します。完了modeには「全て」、セッション追加、先送りを表示しません。

完了task名は予定・全件と同じ分類条件と色を使い、固定を`#af00af`、継承した繰返を`#0069c2`、単発を`#a44a00`で表示します。分類はserverで共通化し、旧payloadで分類fieldがない場合は単発として表示します。

日付別一覧は、現在logical dateだけ現在時刻から先頭taskまで、およびtask間に1分以上の間隔があれば「N分間の空き時間」を表示します。最終task後は表示せず、task名の検索中は分単位の空き時間行を隠します。「全て」では、task名で絞り込んだ後の表示taskだけから日付差を再計算し、隣接するtask日の間に予定のないlogical dateがあれば「N日間の空き時間」、空き日がなくてもlogical dateが変わるときは横線を検索中も表示します。

日付別と全件一覧のtask名はCLIの「全」と同じ意味分類で、固定をANSI 256色127相当の濃いマゼンタ`#af00af`、繰返を青、単発を橙にします。予定時刻または予定日の文字は、締切超過なら赤、超過せず着手予定logical date内に締切が来る場合は黄、それより先の締切なら緑にします。leaf taskは色とは別に太字と操作可否で示し、親taskにも種類色を表示します。この配色は一覧だけが対象で、CLIのicon・諦め候補色、セッションcard、dark modeは変更しません。

予定・全件・完了の検索は、前後空白を除いたUnicode小文字化によるtask名の部分一致です。共有検索文字列は各一覧との往復、全件無効化後、reload後も維持します。全件一覧は取得完了後に検索に一致する全行を表示し、検索が空なら取得済みの全行を表示します。日付区切りをtask件数に含めません。「全て」の表示中も日付入力を使用でき、妥当な日付を送信すると日付別一覧へ切り替わります。

負荷tabは開くたびに、通常モードでは「日別負荷」、オフラインモードでは「ρ推移」を初期表示します。通常モードでは「ρ推移」を選択したときに必要なデータを取得します。表示tabは「ρ推移」「日別負荷」「繰返負荷」の順です。オンラインでは3タブとも見出し行の右端に同じサイズの「更新」があり、ρ推移では選択日のグラフを更新します。ρ推移の日付入力欄の右には括弧付きの曜日を表示し、土・日の文字は日別負荷と同じ青・赤を使います。計測中は対象タスクの着手時残量を経過秒数だけ減らし、0で止めます。折れ線と選択時刻の式には同じ残量を使います。オンライン・オフライン共通で、予約情報と計測中セッションがあれば、最初に開始したセッションの残見積分を継続消化する予測を示します。後続の通常タスクは予定順を保って後ろへずらし、利用不可時間と固定予定で中断・再開します。固定予定の元時刻と作業量を維持し、日次終端に収まらない残量は残します。予約情報または計測中セッションがなければ従来予測を維持します。縦軸の「≧1.1」には、1.1以上の値と∞を同じ高さに描きます。横軸にはρ=0の交点を緑の「⓪12:00」、ρが1未満から1以上に達した時刻を赤の「①12:00」で示します。谷は赤字・枠なしの「∨12:00」です。作業の間に利用可能な空白が3分以上続いたら、その先頭に表示します。見積もりが0秒または1秒の作業では、超過分(実績秒数 − 見積秒数)が60秒を超えたときだけ着手時刻に表示します。計測中は着手からの経過秒数を実績として判定します。全体だけの交点は青枠、単発だけの交点は橙枠、同じ分に両方で生じた同種の印は枠なしです。日別負荷と繰返負荷はclient内で切り替え、両表示で上部の余白と表示切替の位置を共通にし、取得後の見出しを「今日からN日の負荷」(日別14日、繰返28日)に揃えます。日別負荷はCLIの`帯`と同じ区分・累積差分を、今日から13日後までの連続14日について表示します。共通見出しは「日付 / 余差累 / 空差累 / 超過 / 時間内訳」とし、各rowへ日付、3数値、24時間固定の帯を横並びで表示します。日付は`12/31(木)`のように1行で表示し、「今日」は表示しません。日付列は64px(幅380px以下は60px)、数値列は余差累6ch・空差累6ch・超過5chに詰めます。余差累・空差累は符号付き時間を表示します。超過は帯に収める前の利用不可・経過済み・繰返・単発の合計から24時間を引いた差で、正は`HH:MM`、負は`-HH:MM`、ゼロは`0:00`です。負値の絶対値は帯の余差と空きの合計です。丸め前の秒数が正なら赤、負なら緑で表示し、余差累と超過の0は灰色、空差累の0は緑で表示します。括弧を含む(土)は青、(日)は赤で表示します。Webの帯は隣接区分を識別しやすいよう、繰返を明るい青、余差を深緑、空きを明るい緑で表示します。正の超過は各帯の直下に右寄せの赤いレールで示し、1日全体は24時間、当日の残り枠は残り容量をそれぞれ幅の基準とします。当日だけは利用不可と経過済みを除外し、残る4区分を残り容量に対して再正規化した「残り枠」を1日全体の帯より上へ表示します。残り枠には「残り」と容量を表示し、1日全体captionと`24:00`は省略します。当日の2本の帯には4pxの間隔を置き、列幅を揃えます。月曜始まりの週単位にまとめ、日曜と月曜の間だけ通常の行間に8pxを加えます。先頭が月曜でも上端に余白は追加しません。日別負荷の先頭日から7日後の行の直前に、濃いグレーの太線と文言を1行で表示します。オンラインでは「7日後以降」、オフラインでは「7日後以降は予定の保存範囲外」と表示します。通常のrowは48px以上、compact時は未来日36px以上、当日40px以上です。高さ60rem以下ではtoolbar、凡例、rowをcompact化し、凡例を1行(幅380px以下は2行)にします。更新時刻は表示せず、更新buttonを小さくします。数値は±99:59を上限とし、超過の実値はARIA labelへ秒まで保持します。412×760pxの成功時表示では14日分が縦scrollなしで収まります。画面高にかかわらず内容に応じた高さで表示し、高さが足りない場合やerror表示中はrowを重ねずpageを縦scrollします。下部に日付範囲・日数のsummaryは表示しません。rowを押すと対象日の予定一覧へ移ります。今日から7日後までは上部の日付ボタンが選ばれ、8日後以降は日付欄に `YYYY/M/D` が入ります。

繰返負荷は、今日から27日後までを月曜始まりの28日mapで表示します。日付cellは日付、繰返時間、可処分時間に対する割合を持ちます。今日だけは「更新」時点からlogical date終端までの残り可処分時間、未来日はlogical date全体を分母にします。100%超の数値も保持して濃度だけを100%で飽和させます。日付の100%未満は未丸めの負荷率rに対するr/(1-r)を0〜100の赤い濃度へ飽和させ、曜日見出しの100%未満は従来の中立背景を維持し、どちらも100%以上は濃赤背景と白文字へ切り替えます。曜日見出しは今日を含む場合も同じ曜日4日分の全日可処分時間に対する合計比で、閲覧時刻によって変わりません。初期の「全体」表は「間隔 / 28日合計 / 通常比 / 発生日数 / 1日平均 / プロジェクト・繰返」を表示します。曜日を選ぶと4日で割った曜日平均、曜日全体の可処分時間比、`4回中N回`へ切り替わり、日付を選ぶと当日時間、当日の可処分時間比、標準偏差へ切り替わります。今日の日付表は「残り可処分時間比」と明示します。日付表の「標準偏差」見出しを押すと降順に切り替わり、もう一度押すと元の順序に戻ります。繰返行を選ぶと発生日をmap上で強調し、再選択または「全体」で解除します。これらの選択はserver通信やlocalStorage更新を行いません。日別内訳がない旧payloadはmapを表示せず、従来の全体表だけを表示します。負荷は手動の「更新」と、初回表示・reload・背景更新の再試行のbootstrap、自動セッション(通常・分数指定)、予定・完了一覧、「全て」の取得終了に連動して、表示tabにかかわらず1回取得する。bootstrap後に一覧取得が続く場合は一覧取得終了後だけ、「全て」は全page取得終了または途中失敗時だけ取得する。元の取得が失敗した場合や自動セッションの候補がない場合も負荷取得を行い、元のerrorと再試行状態は維持する。mutationは後続の一覧取得を通して連動し、全件自動再取得が続く場合は全page終了または途中失敗後だけ負荷を1回取得します。mutation失敗だけでは取得しません。古い・無効化済み・重複応答、tab切替だけ、local操作、負荷内の表示・範囲切替では日別・繰返負荷の再取得を行わず、定期pollingもしない。負荷取得失敗時は直前のdataと更新時刻を保持し、inline errorと手動更新で再試行できる。

Webの繰返負荷表は「当日時間」(曜日別では「曜日平均」、全体では「28日合計」)の直右に「通常比」を表示します。通常比は繰返親の直下にある今回task自身の見積もり、未完了の子孫の見積もり、完了済みの子孫の実績の合計から繰返元の保存済み実績平均を引いた値です。完了済みの子孫は生の`actual_work_seconds`を使い、実績0秒も0秒として扱います。別の繰返親とその子孫は除外します。親自身の見積もりは子の合計ではなく自身の作業時間として加算します。今回task自身や未完了の子孫の実績、当日の残り作業量には連動しません。分未満をzero方向へ切り捨て、正は赤の`+H:MM`、負は青の`-H:MM`、表示が0なら通常色の`0:00`です。同じ回の分割区間や子孫を重複計算せず、複数日に分かれる回は各日に同じ差を表示します。曜日別・全体、予測回、同日に複数回がある場合、実taskと予測回の混在、実績がない場合、旧payloadの比較値欠落は`—`とします。名前欄やCLIの表示は変更しません。

通常画面で以後server通信が起きるのは、一覧modeまたは日付を選んでactive一覧を取得するとき、完了modeから別tabを経て一覧へ戻り予定一覧を取得するとき、作成成功後に一覧へ入り予定を再取得するとき、「全て」のpageを取得するとき、ρ推移の初回表示や日付変更・更新でデータを取得するとき、負荷の手動更新とセッション・一覧取得に連動する負荷取得時、自動セッションを選定するとき、タスクを作成するとき、一覧からtaskを先送りするとき、セッションを解除するとき、taskを完了するときだけです。先送りまたは4種類のセッション終了操作が成功すると、選択中の日付をactive modeのendpointで続けて取得します。「全て」選択中に全件取得結果が無効になった場合は、その日付別取得の成功・失敗にかかわらず、全件を先頭pageから自動再取得します。表示tabによらず取得し、検索と日付入力を保持します。自動再取得待ちと取得中は一覧内に進捗を表示し、失敗した場合だけ「再試行」で取得し直せます。CLI・MCPからの変更検知や定期pollingは行いません。完了modeから一覧へ戻る場合、作成成功後に一覧へ入る場合を除くtab切替、timer更新、一覧検索、一覧からのセッション追加と追加成功後のセッションtabへの切替、先送りの確認とキャンセル、「計測を破棄して再開」、破棄完了の確認とキャンセルでは通信しません。logical dateが日付境界の設定開始時刻を越えて変わっても保存一覧を先に消しません。

利用者が開始したserver通信では、responseを待つ間は画面全体に「通信中…」とスピナーを表示し、背面の操作を無効にします。ただし「全て」のpage取得とそれに連動する負荷取得は全面overlayの対象外で、一覧内の進捗と負荷の取得状態だけを表示します。初回・reload直後の背景更新と、それに連動する負荷取得でも全面overlayを出さず、tab切替、検索・日付入力、保存一覧からのセッション追加、「計測を破棄して再開」、持ち歩きロックなどlocalだけの操作を利用できます。日付取得、自動セッション、先送り、記録・完了・競合再送、一覧再取得を伴う「計測を破棄して解除」、および完了modeから別tabを経た一覧への復帰は最新確認が終わるまで無効です。

作業中のセッションは`schronu_web.work_sessions.v1`、表示状態は`schronu_web.view_state.v1`、変更系requestの送信中を示す安全状態は`schronu_web.mutation_safety.v1`としてlocalStorageへ分離保存します。reload後は保存した開始時刻を基準にtimerを復元します。先送り、記録または完了のresponseを確定できないままreloadした場合、二重適用を避けるため変更系操作を停止します。repositoryの状態を別の手段で確認してから、画面の確認操作で停止を解除してください。

セッションの操作は次のとおりです。

閲覧端末がMacの場合だけ、セッションcardの時計iconの右隣にObsidianの黒曜石風iconを表示し、「残り時間 → 時計 → Obsidian」の順に並べます。押すとCLIの「黒」と同じく、そのtaskの最上位rootのUUIDを`obsidian_vault_name`で指定したvault(既定`Obsidian-Work`)で検索します。Mac側にObsidianと同名vaultが必要です。ノートの存在確認や作成は行いません。task名の「開」操作とは独立し、持ち歩きロック中・背景更新中も利用できます。通常通信の全面overlay中は利用できません。

Mac判定は閲覧browserの`navigator.platform.startsWith("Mac") && navigator.maxTouchPoints <= 1`を使い、Macとして識別されるiPadも除外します。取得不能・初期化前・Mac以外ではiconを表示しません。オンラインの検索先取得は対象のMacで行います。browser申告情報による推定のため、偽装や将来の端末仕様による誤判定の限界があります。serverのOSは判定に使わず、端末情報は保存・送信しません。

オンラインでは検索先をセッションtabへの進入・card追加時に先行取得し、取得中と失敗時はiconを無効化します。失敗理由はcard内へ表示し、tabを開き直すと再取得します。clickでは取得済みURIを閲覧Macで直接開き、server通信、localStorage保存、実績更新、Web計測の停止を行いません。同期的な起動errorだけをcard内へ表示し、再click・セッション再開・削除で消去します。アプリ未導入、browser確認のキャンセル、起動完了は検知できず、成功通知は表示しません。

オフラインでは、準備時と同期後の再取得時に保存した検索先を使います。対象は7日分の実タスクと計測中のタスクです。以前のオフラインデータでは、次の準備または再取得までObsidianアイコンは無効です。

セッション開始時に取得した`start_time`が明日以降の論理日に属する場合は、カードを淡い注意色にし、開始日の`YYYY/MM/DD 開始可能`をタスク名の下へ表示します。開始日が今日以前で`pending_until`が明日以降なら、保留期限日の`YYYY/MM/DD 着手予定`を表示します。両方が未来の場合は「開始可能」を優先します。日付表示と判定は日本時間とsnapshotの開始境界を使います。既定06:00では`2027/01/01 01:00`は`2026/12/31`となります。開始日になると保留期限に応じて「着手予定」へ切り替わり、どちらも今日以前なら通常表示になります。親への自動移行は継続します。予定情報はセッションと一緒に保存するため、外部で変更した予定日は開始済みセッションへ自動反映しません。保存済みセッションで`start_time`がない場合は従来の`pending_until`だけで判定し、両方ない場合は通常表示となります。開始時刻の自動補完は行いません。

セッションの残り時間と完了予定は、予定生成と共通の残作業秒から計算します。通常は`見積秒 - 開始時実績秒`、実績超過時は`2 × 見積秒 - 開始時実績秒`とし、負値は0秒です。見積30分・実績40分なら、Webで自動追加しても一覧から追加しても開始時の残りは20分、進捗率は133%です。bufferの未送信進捗も、この完了予定まで加算します。ただし、カードに「YYYY/MM/DD 開始可能」または「YYYY/MM/DD 着手予定」が表示される未来日分の作業は加算せず、単独で10分作業すると睡眠時間も10分減ります。判定はカードと共通の日本時間とsnapshotの開始境界を使い、両方の日付が今日以前になった時点以降だけを加算します。それ以前の前倒し作業は、日付変更・再読み込み・一覧再取得でも後から相殺しません。完了実績競合からの計測再開時もこの除外を保つため、version 1のセッション保存に任意の`buffer_credit_start_epoch_ms`を保持します。旧データは項目なしで復元でき、サーバーAPIは変更しません。

- `計測を破棄して解除`: Web UIのセッションだけを削除し、実績を記録しない。
- `記録して解除`: click時刻で計測を停止し、セッション開始からclickまでの完了済み整数秒をtaskの実績へ加算してから、セッションを削除する。
- `計測を破棄して再開`: 今回のセッションでの経過時間を記録せず破棄し、同じtaskをclick時刻から再び計測する。taskの開始時見積と開始時実績は維持し、server通信は行わない。
- `記録して分割`: click時刻までの完了済み整数秒を、元taskの新しい完了子taskへ記録してセッションを削除する。元taskの既存実績は維持する。子の見積は計測秒数と元taskの見積秒数の小さい方とし、その分だけ元taskの見積を減らす。
- `計測を破棄して完了`: カード内の確認後、セッションの経過秒を加算せず、確定click時刻を完了時刻としてtaskを完了してから、セッションを削除する。繰り返しタスクの本体または子孫でこの操作を使うと、その回全体を所要時間統計から除外する。
- `記録して完了`: click時刻で計測を停止し、それまでの完了済み整数秒を加算して、click時刻でtaskを完了してからセッションを削除する。

CLI・Web共通で、`pending_until`が設定済みの子taskを完了すると、直接の親taskを`Pending`にし、親子の`pending_until`の遅い方まで保留します。親の日時が未設定なら子の日時を採用し、締切による既存の保留日時調整を優先します。子の`pending_until`と完了後の自動focusの動作は維持します。

Mac・iPad・iPhoneのbrowserで開いた場合、各セッションの残り時間の右隣に時計iconを表示します。click時点の残り秒数を、この端末に登録済みの`TimerForSchronu`へテキスト入力として渡します。`shortcuts://run-shortcut?name=TimerForSchronu&input=text&text={seconds}`を直接開くため、browserがアプリを開く確認を表示する場合があります。通常の起動要求では案内を追加せず、同期errorを取得できた場合だけcard内へ表示します。起動要求後も実行結果、確認のキャンセル、ショートカット未登録はWebから確認できず、再clickは別の起動要求になります。Webの計測は継続し、終了・解除・再開による端末タイマーの停止・更新やreload時の自動起動は行いません。起動操作によるserver通信、localStorage保存、実績更新はありません。

表示対象はserverのOSではなく閲覧端末です。`navigator.platform`が`Mac`で始まるか`iPad`または`iPhone`の場合に表示します。Macとして識別されるiPadも許可します。判定不能・初期化前・それ以外の端末では表示しません。OS情報は保存・送信しませんが、browserの申告情報による表示制御のため偽装などによる誤判定は完全には防げません。残り0秒・超過、持ち歩きロック、通常通信、対象セッションの終了処理・競合・手動確認待ちでは時計を無効化し、起動直前にも再確認します。背景更新中は利用できます。

新しく追加したセッションは一番上に表示します。保存済みのセッションは現在の並びで復元します。子タスクの完了後に親セッションを自動開始する場合は、子があった表示位置を引き継ぎます。親が既に計測中なら、その位置と計測内容を維持します。

日付別一覧の実taskには葉・親にかかわらず「先送り」を表示し、leaf taskだけに「セッション」を表示します。親taskではセッション位置を空け、その右に先送りを表示します。46rem以下では「＋/✓」と「→」で表示します。全件一覧のleaf taskには「セッション」だけを表示し、先送りは表示しません。全件一覧の親taskの操作欄は空にします。同一taskのセッションが存在する場合は、そのUUIDを持つ全segmentを追加済みとして表示します。どちらの一覧からセッションを追加した場合も、予定・完了modeで共有するtask名検索全体を消去します。

日付別一覧と全件一覧には、今後28日間へ展開した繰り返し予測も表示します。28日窓内に複数の実体回がある場合はその全件を起点とし、同じ正確なdeadlineの実体回と予測回が重なる場合は実体回を優先します。予測行は「見込み」と繰り返し元task UUIDを示し、検索、予定時間、締切警告、繰返色の対象になります。予測行はread-onlyであり、セッション追加と先送りは表示せず、実task UUIDを持ちません。実際の完了で次回taskが生成されると、その実taskを起点に予測が更新されます。

見込みは実体化のトリガーとなる直前回の完了予定を待ち、次々回以降もこの順序を連鎖させます。`repetition_start_time`と前倒し日数から求めた開始時刻より早めず、完了予定より前になる場合だけ遅らせます。実行可能になった後は既存の優先順位に従います。見込みの固定開始がトリガー完了より前なら、完了後へ予約を遅らせます。この配置規則は共通scheduleを使う一覧、負荷、オフライン用データにも適用します。開始テンプレート、予測期限、実際の完了時の次回生成規則は維持します。

日付別一覧と全件一覧では、CLIの`【前N】`と同じ前倒し可能日数が正の場合、タスク名の先頭へ`前N`バッジを表示します。予測行は「見込み」「前N」「タスク名」の順です。古い保存済み一覧では日数なしで復元し、再取得で更新します。

日付別一覧の先送りでは、表示日と現在の論理日の遅い方の翌日から、毎週固定の `busy_time_slot` を除いた最初の空き時刻を探します。対象日を含む7論理日に空きがなければ、一覧は表示し、先送りボタンを省きます。serverが空き時刻とdeadlineを比較し、余裕があれば1tapで先送りします。余裕がない通常taskは実際の期限上限を確認してからそこまでPendingにし、余裕がないルーチンtaskは反復日数を確認してからCLIの`W`相当で次周期へ移動します。期限上限は既存方針の`deadline - 見積時間 - 5分`であり、実施済み時間を考慮する修正はTD-043として分離しています。実行直前に固定予定を含めて先送り案を再計算します。案が変わったり空きがなくなったりした場合は、保存せず選択中の一覧を再取得します。実行中セッションと同じtaskは先送りできません。成功後は同じtaskの全segmentを除去して一覧を再取得し、検索と日付入力は維持します。

先送り、記録、完了が成功すると、取得中または取得済みの全件一覧を無効化し、遅れて届いた全件responseで古い一覧を復活させません。localだけのセッション追加、「計測を破棄して解除」、「計測を破棄して再開」では全件一覧を無効化しません。

先送りは記録・完了と同じmutation safetyの対象です。通信結果からrepositoryへの反映有無を確定できない場合は自動再送せず、repositoryの手動確認を求めます。

記録と2種類の完了はセッション開始時の実績秒を期待値として照合します。「計測を破棄して完了」では開始時刻を実績計算に使わず、追加実績秒を0とします。他processが同じtaskを先に更新した場合、記録では従来どおり手動確認を求めます。2種類の完了では初回clickまでの計測とserverの最新実績をcardに表示し、「加算して完了」または「実績を維持して完了」で同じ開始・終了時刻のまま最新実績を期待値として再送できます。「計測を再開」すると、確認待ち時間を除外し、初回clickまでの計測を保った開始時刻と最新実績をlocalStorageへ保存してtimerを再開します。Schronu本体のcurrent taskは、自動セッション、一覧からの追加、解除、記録、完了のいずれでも変更しません。

終了操作のserver応答待ち中は対象cardの計測表示をclick時刻で停止し、対象をbuffer計算上の計測中セッションから除外します。完了の実績競合では、利用者が再完了または計測再開を選ぶまで初回click時刻で停止し続けます。それ以外の未commit確定errorでは計測表示とbuffer計算を自動的に元の進行状態へ戻し、transport切断またはrepository状態が不確実な場合は手動確認が完了するまで停止し続けます。

持ち歩きロック中も、オンライン・オフラインともに日付別一覧と「全て」の「＋」から計測を開始できます。追加に成功すると検索がクリアされ、ロックを維持したままセッション画面に移ります。自動セッション、先送り、記録、完了、同期などは引き続きロックの対象です。

「操作ロック中」を1秒間長押しすると、ロック対象の操作を15秒間だけ許可します。再完了や計測再開を含むロック対象の操作を行うたびに、残り時間が15秒に戻ります。一覧の「＋」や確認のキャンセルでは延長されません。一時許可中に一覧または自動選定から最初のセッションが追加され、0件から1件になると、すぐに再ロックします。

browser時計がserver時計より進んでいる場合も、開始・終了click時刻の差から計測秒を保持します。taskへ保存する完了時刻だけはserver操作時刻を上限とし、未来時刻を保存しません。

4種類のセッション終了操作が成功すると、選択中の日付のtask一覧をserverから再取得し、表示中の一覧をresponse全体で置き換えます。一覧未選択時は最新のserver snapshotが示す現在logical dateを取得します。完了taskの除去、実績変更後の再schedule、反復により生成された次回taskの追加は、いずれもこのserver responseへ従います。これらの終了操作、先送り、作成後に続く一覧取得では、表示中のtabにかかわらず一覧取得終了後に負荷も1回取得します。一覧取得が失敗しても負荷取得は行い、負荷取得失敗時は直前のdataを維持して「更新」で再試行できます。

「記録して完了」「計測を破棄して完了」が成功し、CLIと共通の判定で直接の親taskが返った場合は、その親のセッションを自動開始します。対象以外の兄弟がすべて完了済みであることが条件で、親なし・未完了兄弟あり・反復の次回task生成時は開始しません。親のPending状態や未来の開始時刻による追加制限はありません。計測は成功応答を受信したbrowser時刻から始め、競合確認後の再完了も同様です。親がすでに計測中ならその内容を維持します。子の削除と親の追加はlocalStorageへ一括保存し、失敗時は親を開始せず、保存済み完了の再送を禁止します。完了応答形式の変更に伴い、Web clientとserverは同時更新し、browserをreloadしてください。

セッションtabで終了操作またはrepository確認によって最後のセッションが正常に削除されると、一覧tabへ自動的に移ります。セッションが残る場合、serverまたはlocalStorageの処理に失敗した場合、一覧・作成・負荷tabを表示している場合は強制遷移しません。このtab切替自体はserver通信を発生させません。

見込み行の操作列には「⋯」を表示します。締切基準(`repetition_anchor: deadline`)は「この回をスキップ」、完了日基準(`repetition_anchor: completion`)は最初の見込み行から「次の1回をスキップ」を選び、行内確認で確定します。飛ばす回は予定・件数・負荷から除外し、「一覧」の歯車にある「スキップ設定」から取り消せます。設定がある場合だけ項目が表示されます。設定は負荷取得時に一覧へ反映され、持ち歩きロック中やオフライン中は変更できません。

生成元のYAMLには次の形式で保存します。締切日時の一覧は重複を除いて昇順に保存し、取り消すまで保持します。`skip_next_occurrence`は実際の完了日から次の1回を飛ばし、次回タスク生成と同じtransactionで消費します。空一覧・falseは省略できます。不正な日時、非繰返タスクへの設定、基準と矛盾する項目は読込errorです。繰り返し基準の変更・解除では既存のスキップ設定をクリアします。

```yaml
# 締切基準の生成元
repetition_interval_days: 7
repetition_anchor: deadline
skipped_occurrence_deadlines:
  - "2026/12/07 18:00:00"
  - "2026/12/21 18:00:00"
```

```yaml
# 完了日基準の生成元
repetition_interval_days: 7
repetition_anchor: completion
skip_next_occurrence: true
```

CLI・Web・オフライン記録の同期による完了でも同じ生成規則を使います。開始時刻と締切はスキップ後の回と既存の時刻テンプレート・前倒し日数から計算します。完了日基準の予約は生成元ごとに1件で、最初に次回生成を伴って正常完了した処理で消費します。取り消しは以後の見込みと生成に反映し、既に通過した回は追加作成しません。

時間表示は`schronu-web/src/app/component.rs`の`TIME_DISPLAY_MODE`でbuild単位に選択します。初期値の`TimeDisplayMode::Sleep`は従来どおり「睡眠時間」(基準420分 + buffer)、`TimeDisplayMode::Buffer`は「余裕時間」(bufferそのもの)、`TimeDisplayMode::Hidden`は時間領域を非表示にします。余裕時間は正値に`+`、負値に`-`を付け、0は`00:00:00`とし、負値だけ赤色で表示します。未取得時は選択した表示名と「未取得」を示し、非表示ではどちらも描画しません。切り替えUIやlocalStorage設定はなく、定数の変更後は下記の`dx build`で再buildし、配信中のWebアプリをreloadしてください。buffer計算やセッション計測には影響しません。

#### オフラインで使う

1. 通信できるうちに、持参する端末で普段のURLを開き、「一覧」の歯車から「オフラインで使う」を押します。スマホやiPadではHTTPS接続を使います。保存が終わると、開いていた一覧の日付・予定／完了・検索文字・日付入力を引き継ぎます。予定は準備した日の論理日から6日後までの7日分です。日本時間の設定開始時刻が日付の境界です。
2. オフライン中も同じブラウザで同じURLを開けます。ページの背景は淡いラベンダーになります。一覧の「予定」で「全て」を選ぶと、端末に保存済みの7日分の予定を通信なしでまとめて表示できます。予定から計測を開始し、「記録して解除」「記録して分割」「記録して完了」を押すと、端末に保存された未送信件数が増えます。「計測を破棄して完了」は、確認すると今回の計測を捨ててタスクを完了します。それまでの実績は端末でも同期後も保持されます。分割後は元タスクの残り見積で再開できます。最後の子を完了すると、保存した7日間に直接の親の予定がある場合は親の計測が始まります。親の計測を解除した後は一覧の「＋」から再開できます。繰返の次回予定が生じる場合は親へ移りません。日別負荷14日分・繰返負荷28日分は表示された保存時点の値です。日別負荷のどの行からも、その日の予定一覧を開けます。保存範囲外の日は日付欄に選んだ日付を入れ、未保存の案内を表示します。「ρ推移」では、保存した7日分から日付と時刻を選び、その時刻のrep ρ・one ρの計算式と各LqをCLIと同じ書式で確認できます。灰色の縦点線は保存時刻、青色の縦点線は端末の現在時刻を示します。一覧とグラフは選択日を共有します。グラフの日付を変えると「全て」が解除され、一覧にも選んだ日付が入ります。保存範囲外の日はその日付と未保存の案内を表示します。スライダーの初期値は当日が端末の現在時刻、過去日がグラフの終端、未来日が開始時刻です。端末でタスクを完了すると、その時刻から予測上の残量が0になります。
3. 接続が戻ったら「一覧」の歯車を開き、「同期」を押します。保存日時 (JST) と未送信件数も同じメニューで確認できます。同期結果は画面下部に一時表示されます。処理済みの記録は一度だけ反映されます。途中で切断したらもう一度「同期」を押してください。対象タスクに競合があれば「要確認」に作業時刻と理由が残ります。その子の完了を前提に開始した親の記録も端末に残ります。独立したタスクの記録は同期できます。要確認の記録はサーバーの内容と照合し、手動で反映済みのものだけ確認操作で取り除いてください。すべて反映されると進行中のセッションを引き継いで通常画面に戻ります。

オフラインでもセッションカードのタスク名に「↗」があれば、押してURLを新しいタブで開けます。準備時に7日分の予定と計測中のタスクのURLを保存し、持ち歩きロック中も開けます。リンク先の読み込みは端末の接続状況やブラウザのキャッシュに依存します。以前に準備したデータのURLは、次の準備や同期後の再取得で保存します。

「一覧」の「完了」では、この端末で完了したタスクと「記録して分割」の子タスクを、完了日ごとに確認できます。日は保存bundleの開始境界を使い、日本時間で切り替わります。検索すると件数が絞られ、実績合計と予実比には選択日にこの端末で完了した全件の値が表示されます。

再読み込みと同期後も、メインタブ、一覧の日付・予定／完了・検索文字・日付入力を復元します。「全て」は再読み込みで日付別に戻ります。オフラインでもタブ移動キーが使えます。「作成」は飛ばします。対応するApple端末ではセッションの時計から残り時間のタイマーを起動できます。予定一覧の歯車では保存時点のスキップ設定を閲覧できます。

オフラインの予定・記録はその端末のブラウザに保存されます。時計は「一覧」で選択したタイムゾーンを引き継ぎ、保存時点にはJSTを表示します。同期を終えるまでサイトデータを保持してください。サーバー側ではタスク保存先の `.schronu-offline-receipts.json` が再送の判定に使われます。バックアップと復元ではタスクと一緒に扱います。

「ρ推移」はオンライン・オフライン共通で、予約情報があれば計測中のうち最初に開始したセッションを続ける前提で予測します。保存予定を過ぎた残り作業も消化し、後続タスクは順番に後ろへずらします。固定時刻の予定は動かさず、その間と利用不可時間では作業を中断して再開します。日次終端までに収まらない作業は残るため、実際の容量不足によるρの超過は表示します。以前に準備したデータは従来の予測を維持するので、新しい予測を使うには更新後にオフライン準備をやり直してください。

#### Webの検証

Web側だけを検証するcommandは次のとおりです。

```shell
cargo test --locked -p schronu-web --no-default-features
cargo clippy --locked -p schronu-web --no-default-features --all-targets -- -D warnings -A dead-code
cargo test --locked -p schronu-web --no-default-features --features server
cargo clippy --locked -p schronu-web --no-default-features --features server --all-targets -- -D warnings
cargo test --locked -p schronu-web --no-default-features --features web --test '*'
cargo clippy --locked -p schronu-web --no-default-features --features web --lib -- -D warnings
cargo check --locked -p schronu-web --no-default-features --features web --target wasm32-unknown-unknown
~/.cargo/bin/dx build --locked --web --package schronu-web
```

CIの`web-native` jobはdefault、server、webの各featureをnative targetで個別にtest・Clippyし、server endpoint testの失敗を検出します。defaultではweb featureでのみ使用するcodeが意図的に未使用となるため`dead-code`だけを許可し、その他のwarningはdenyします。web featureのnative testはserver専用SSR unit testを混入させず全integration testを実行し、Clippyは製品libraryを検査します。`web-wasm` jobはbrowser専用moduleを`wasm32-unknown-unknown`で独立してcheckし、nativeのall-features buildでは代替しません。`dx build`はWeb製品コード変更時のlocal最終品質gateです。上記commandのlocal成功は実CI成功の代わりではなく、実CI結果はpush後のGitHub Actionsで確認します。

オフラインのブラウザテストは、専用の一時プロファイル、タスク保存先、ループバックサーバーを使います。上記のWeb build後、repository rootで次を実行すると、オフライン起動・端末保存に加え、画面の操作から切断・再送・CLIでの確認までを検証できます。

```shell
cargo build --locked --bin schronu
SCHRONU_TEST_CHROME=/absolute/path/to/chromium \
SCHRONU_TEST_WEB_SERVER="$PWD/target/dx/schronu-web/debug/web/server" \
SCHRONU_TEST_CLI="$PWD/target/debug/schronu" \
node --test schronu-web/tests/offline*.browser.test.mjs
```

### testの責務とfixture配置

unit testはmodule privateな振る舞いを検証します。大規模なtest suiteは製品fileと同じdirectoryの`*_tests.rs`へ置き、`#[cfg(test)]`付きの`#[path = "..."] mod tests;`または`include!("...");`から読み込んで、従来のtest module pathを維持します。

application contract testはfilesystemやterminalを介さずuse caseの契約を検証し、library共通fixtureは`src/test_support.rs`を利用します。CLI・MCP contract testはadapter境界を検証し、processやfilesystemを含むend-to-end testは`tests/`へ置きます。CLI binaryのfixtureは`src/adapter/controller/schronu/runtime_test_support.rs`、MCPのfixtureは`src/adapter/mcp/test_support.rs`へ配置します。

test supportは`#[cfg(test)]`の範囲内またはprivateに保ち、製品向けpublic APIを追加しません。

### CLI command境界

CLI commandは、入力から副作用までを次のprivate境界で処理します。

1. `command.rs`がinteractive/non-interactive共通のparserで入力をtyped `Command`へ変換する。
2. `handler.rs`の`handle_command`がVerify以外の唯一のcommand orchestration入口となる。`handler.rs`が定義するprivate context traitを`command_context.rs`の製品contextが実装し、日時解釈とdomain operationを提供する。
3. `view.rs`がtree、task list、calendar、band、focusなどのtyped表示値を組み立て、handlerが意味的な`DisplayModel`を返す。
4. `renderer.rs`が`DisplayModel`を既存CLI文字列へ変換し、writer固有改行、ANSI、Spreadsheet A-J列の整形、flush modeを扱う。
5. `runtime.rs`は依存構築、repository transaction、Verifyのread-only repository検査、外部URL起動、interactive/non-interactive調停、focus変更と描画要求の適用、終了code変換だけを担う。

このprivateな責務分割自体は、既存のcommand名、alias、CLI表示文言を変更しません。

task名は入力した原文をtrim・正規化せずに保存します。validation時だけ前後の空白を除いた値を使い、blankと、`123`、`+123`、`-123`のようなoptional sign付きASCII整数だけの名前を拒否します。さらに、全Unicode control characterを拒否します。通常の空白(先頭・末尾・連続を含む)、Unicode・日本語、single quote、double quote、backslashは使用でき、原文のまま保持されます。

interactive入力は次の共通lexerでtoken列に変換されます。single quote内はbackslashを含めてすべてliteralです。double quote内とquote外では、backslashが直後の1文字をescapeします。quote自体はtokenへ含めず、隣接するquoted/unquoted fragmentは同じtokenへ連結します。whitespaceがdelimiterになるのはquote外だけで、`''`と`""`は空tokenを作ります。未閉鎖のsingle/double quoteと末尾backslashはtyped parse errorです。

non-interactive入力では、shellが作ったOS argvをそのまま共通のtoken列parserへ渡し、joinや再lexerを行いません。このため、空白やquote、backslashを含むtask名はshellのquoting規則を使って1つのargvとして渡してください。command全文を1つのargvへ入れて暗黙に分割させる形式には対応しません。

保存性能を測定するignored testは、2172 projectを含むtask storageのコピー元を`SCHRONU_BENCHMARK_STORAGE`へ指定して手動実行します。外部fixtureと実行環境に依存するため、CIでは実行しません。

```shell
SCHRONU_BENCHMARK_STORAGE=/absolute/path/to/task-storage-copy \
  cargo test benchmark_save_2172project中1件変更を2秒未満で処理する -- --ignored --nocapture
```

### scheduling性能契約

`schedule`、`projection`、`pack`、`flatten`は、匿名化した固定seed fixtureで性能退行を検出します。元storageは集計時だけread-onlyで開き、名前、UUID、本文、実日付、絶対pathはfixtureへ保存しません。`SCHRONU_BENCHMARK_STORAGE`はアプリケーションの恒久設定ではなく、次の手動集計だけにinline指定します。

```shell
SCHRONU_BENCHMARK_STORAGE=/absolute/path/to/task-storage \
  cargo test --locked --test scheduling_fixture_contract \
  指定storageの匿名化集計はtypical_fixture契約と一致する \
  -- --ignored --nocapture
```

fixture規模は次のとおりです。stressはtypicalのproject、task、active leaf、競合候補を固定seedで4倍にします。pack benchmarkはprofile全体の走査に加え、typicalで1組、stressで4組の固定small probeを同じ計測区間内で実行し、通常配置とatomicの1分cursor前進を必ず通します。flatten benchmarkの固定capacityは1,500分で、過負荷経路を決定論的に発生させるための合成負荷係数です。実際の1日の空き時間を表す設定ではありません。

| fixture | project | task | active leaf |
| --- | ---: | ---: | ---: |
| typical | 2,213 | 26,378 | 691 |
| stress | 8,852 | 105,512 | 2,764 |

`projection`は3日間隔の繰り返し元と当日の実体回を決定的に構成し、28日窓内で各1系列を実体1件+投影9件の10候補へ展開します。既存profileの基準値を変えないため、専用fixtureとして分離しています。

| projection fixture | source | persisted task | candidate | projected occurrence |
| --- | ---: | ---: | ---: | ---: |
| typical | 64 | 128 | 640 | 576 |
| stress | 256 | 512 | 2,560 | 2,304 |

通常CIはwall-clockではなく、candidate、segment、projection step、occupied slot探索、依存候補走査、sort、schedule再構築、配置試行、cursor前進、overload反復、override clone、全schedule走査の上限を検査します。projection stepは古いfrontierから窓内へ飛ぶ計算も数え、frontierの古さで増えないことを固定します。週次・手動CIはRust 1.97.1、release build、`Asia/Tokyo`、GitHub Actions Ubuntu runnerで3回のmedianを測り、typical 500ms、stress 5,000msを上限とします。ただし、projectionはtypical 100msとstress 500ms、全scheduleを333回再構築するstress flattenは8,000msを上限とします。

```shell
cargo test --locked --features benchmarking --test scheduling_benchmark_contract
cargo bench --locked --features benchmarking --bench scheduling -- typical schedule check
cargo bench --locked --features benchmarking --bench scheduling -- typical projection check
cargo bench --locked --features benchmarking --bench scheduling -- typical pack check
cargo bench --locked --features benchmarking --bench scheduling -- typical flatten check
cargo bench --locked --features benchmarking --bench scheduling -- stress schedule check
cargo bench --locked --features benchmarking --bench scheduling -- stress projection check
cargo bench --locked --features benchmarking --bench scheduling -- stress pack check
cargo bench --locked --features benchmarking --bench scheduling -- stress flatten check
```

初回ローカルbaselineはRust 1.97.1、release build、`Asia/Tokyo`、Darwin arm64で次のmedianでした。CI上限にはrunner差を見込んだ余裕を持たせています。

| use case | typical | stress |
| --- | ---: | ---: |
| schedule | 6.930ms | 29.172ms |
| projection | 3.846ms | 7.797ms |
| pack | 8.046ms | 35.296ms |
| flatten | 72.900ms | 403.322ms |

探索時の旧実装ではtypical scheduleが約1,070ms、packが20秒超でした。支配要因はoccupied intervalの反復走査、packの未変更schedule再構築、flattenのoverride全cloneとcandidate再構築、依存待ちcandidateの反復走査でした。最適化後も通常API、task順序、segment、deadline判定、`PackResult`、`FlattenResult`、`pending_until`のcharacterization contractを維持します。

## Schronuが対象とすること

* あなた1人が持っているタスクの抵抗感を小さくし、スムーズに進めるようにすること
* あなた1人のタスクの完了時間を見積もること
* あなたが、今、新たな仕事を引き受けてよいのかを判断しやすくすること

## Schronuの範囲外であること

あるいは、実装予定がない機能。

* チームでのタスク管理
  * チームでのタスク管理を行うツールは既に多数存在する
  * Schronuは、チームでのタスク管理を行った結果としてあなたにアサインされたタスクを、上手く素早く遂行するために用いる
* 通知機能
  * うるさく思ってオフにされるのがオチ。あるいは、通知に気付いても無視するか。
* 複数の独立したタスク保存先の相互同期
  * `schronu-web`のオフライン利用では、ブラウザに保存した作業記録を準備元のSchronuサーバーへ反映する。

## MCP server

Schronuは、ローカルのMCP clientから11個のtask toolを利用できるstdio serverを提供します。network transportや認証機能は持ちません。

### buildと起動

```shell
cargo build --release --bin schronu-mcp
SCHRONU_STORAGE_DIR=/absolute/path/to/tasks SCHRONU_CONFIG_PATH=/absolute/path/to/schronu.yaml ./target/release/schronu-mcp
```

`schronu-mcp`はstdinからnewline区切りのJSON-RPC messageを読み、stdoutにはMCP protocol responseだけを出力します。起動時は保存先pathの検証だけを行い、lock取得やrepository loadは行いません。通常はterminalから直接操作せず、MCP clientからprocessを起動してください。

保存先は`SCHRONU_STORAGE_DIR`で指定します。未指定時は起動時のworking directoryから見た`../Schronu-private/tasks/`です。相対pathの解釈違いを避けるため、MCP clientでは絶対pathを推奨します。同じ環境変数はCLIの`schronu`にも適用されます。

### 保存データの検証

`schronu 検証`は、すべての`project.yaml`を読取専用で検査します。成功時は`検証: OK`を表示し、不正値がある場合はファイルpath、task path、field、原因を表示して失敗します。YAMLを書き換えず、free time設定も読み込みません。

旧形式との互換性のため、fieldの欠落は既定値として読みます。`status`は`todo`、booleanは`false`、秒数・日数は0、見積時間は900秒、反復anchorは`deadline`、日時は`now`または未設定として扱います。`fixed_start`だけは後述する旧data推定を適用します。`id`の欠落時だけは新規UUIDを生成します。一方、fieldが存在する場合の型違い、不正UUID、不正enum、負の秒数、0以下の反復間隔、不正または曖昧なローカル日時はエラーです。

### 設定ファイル

`SCHRONU_CONFIG_PATH`には任意の設定YAMLのabsolute pathを指定できます。CLIの`schronu`は起動時、MCP serverの`schronu-mcp`は起動時と各tool呼び出し時、`schronu-web`は最初のbootstrap時に同じ設定を読み込みます。未指定時は従来の既定値で動作します。指定したfileが読めない、YAMLが壊れている、未知のキーや不正な値がある場合、CLIとMCP serverは起動を停止し、Webは画面へerrorを表示します。MCPの起動後に設定を編集すると次のtool呼び出しへ反映され、再読込に失敗した呼び出しは`configuration_error`を返して保存しません。設定修復後は同じprocessで再試行できます。環境変数やMCP起動設定の変更にはserverの再起動が必要です。

仕事用設定の例です。

```yaml
obsidian_vault_name: Obsidian-Work
busy_time_slots_yaml_path: busy_time_slots.yaml
end_of_day_offset_minutes: -120
calendar_blank_line_weekday: Mon
extrude_skip_weekdays: [Sat, Sun]
default_deadline_time: "19:00"
```

すべてのキーは任意です。相対`busy_time_slots_yaml_path`は、実行時のworking directoryではなく設定YAMLの親directoryから解釈します。

編集用の雛形は[`config/schronu.sample.yaml`](config/schronu.sample.yaml)です。コピーして値を環境に合わせて変更し、`SCHRONU_CONFIG_PATH`でabsolute pathを指定します。

```shell
cp config/schronu.sample.yaml /absolute/path/to/schronu.yaml
SCHRONU_CONFIG_PATH=/absolute/path/to/schronu.yaml cargo run --bin schronu
```

コピー後は`busy_time_slots_yaml_path`を、設定ファイルの親directoryを基準に実在するbusy time slots YAMLへのpathへ変更してください。

| キー | 既定値 | 効果 |
| --- | --- | --- |
| `obsidian_vault_name` | `Obsidian-Work` | `黒`(または`obs`)コマンドのObsidian検索先vault名です。空白や記号を含む名前も利用できます。 |
| `busy_time_slots_yaml_path` | `../Schronu-private/busy_time_slots.yaml` | 毎週定期の行動不能時間を定義するYAMLへのpathです。 |
| `start_of_day_time` | `"06:00"` | 全曜日共通の論理日の開始境界です。`HH:MM`で指定し、日付判定・日次容量・一覧・完了・先送りに使います。 |
| `end_of_day_offset_minutes` | `30` | 当日24:00からの符号付き分オフセットです。`-120`は22:00、`30`は翌日00:30を表し、日次容量・`全`・`暦`・`帯`・`平`・`詰`・日数指定の先送りで使います。 |
| `calendar_blank_line_weekday` | `Mon` | `暦`の出力で、その曜日の直後に空行を入れます。 |
| `extrude_skip_weekdays` | `[]` | `押`で次の割当日として飛ばす曜日です。例の`[Sat, Sun]`では土日を飛ばします。7曜日すべては指定できません。 |
| `default_deadline_time` | 開始時刻の1秒前 | `〆`で時刻を省略した場合の締切時刻です。明示した値を優先し、論理日の開始より前の時刻は翌暦日として扱います。開始06:00なら翌05:59:59、01:00なら翌00:59:59です。 |

曜日は`Mon`、`Tue`、`Wed`、`Thu`、`Fri`、`Sat`、`Sun`のいずれかです。`start_of_day_time`は`00:00`から`23:59`までの`HH:MM`、`default_deadline_time`は`HH:MM`または`HH:MM:SS`で指定します。開始から日次終端までが0時間超・24時間以下となる終了offsetだけを受理します。例えば開始06:00の場合は`-1079`から`360`までです。従来受理した24時間超の組み合わせも設定エラーになります。

旅行中もWeb serverは`TZ=Asia/Tokyo`で動かし、時計の表示だけを現地のタイムゾーンに合わせます。日本時間01:00起床・18:00就寝の生活時間帯なら、次の設定で日次容量の範囲を01:00から18:00にできます。範囲内に固定の行動不能時間がない未来日は17時間です。当日は現在時刻以降の残容量を使います。

```yaml
start_of_day_time: "01:00"
end_of_day_offset_minutes: -360
```

帰国時は開始設定を省略して06:00へ戻し、終了offsetとbusy枠も通常の設定へ戻します。Webでは設定変更後にserverを再起動してページを再読み込みします。オフラインの未同期記録は同期してから準備し直してください。保存bundleは準備時の開始境界を使い続けます。

保存済みの日時は設定変更だけでは書き換えません。01:00から05:59の記録は開始01:00では当日、開始06:00では前日へ分類されます。過去の容量、記録率、ρ推移は現在の開始・終了・busy枠・task情報で再計算し、当時の集計を保存するものではありません。日次終端より後の記録は完了一覧には残りますが、ρグラフの範囲外になる場合があります。

繰返sourceは作成時の開始境界を`repetition_day_start_time`へ保存し、次回生成・予測・スキップ・次周期延期ではその基準とtemplate時刻を維持します。旧データで基準がない場合は従来の06:00です。旅行中に作った01:00基準の繰返は帰国後も01:00基準を維持し、全体設定へ自動追従しません。表示と容量は現在の全体設定を使います。旧stateの欠落した繰返締切は従来どおり05:59:59へ補完し、新規作成の省略値だけを開始直前へ追従させます。

`schronu --print-start-of-day`は同じ設定loaderで解決した開始時刻を`HH:MM`で1行出力します。task storageとbusy枠の読込は行いません。

`〆`で数値の日付 (`M/D` または `YYYY/M/D`) と時刻を両方指定すると、`00:00`〜`23:59`は指定した暦日、`24:00`〜`29:59`は翌暦日です。`〆 1:00 9/21`は9/21の01:00、`〆 9/21 25:00`は9/22の01:00を指定します。日付と時刻はどちらの順序でも指定できます。`今日`・`明日`・曜日を指定した場合と、時刻を省略した場合は設定した開始時刻の論理日を使います。時刻だけなら`〆 今日 <時刻>`と同じで、既定06:00では`〆 1:00`は今日の論理日の25:00を指定します。年なしの日付が現在の論理日より前なら翌年とします。締切の解除は`〆 消`です。

### MCP client設定例

clientごとの設定形式に合わせて、commandと環境変数を次のように指定します。

```json
{
  "mcpServers": {
    "schronu": {
      "command": "/absolute/path/to/Schronu/target/release/schronu-mcp",
      "env": {
        "SCHRONU_STORAGE_DIR": "/absolute/path/to/Schronu-private/tasks",
        "SCHRONU_CONFIG_PATH": "/absolute/path/to/schronu.yaml"
      }
    }
  }
}
```

GUIから起動するclientがshellの環境変数を継承するとは限りません。`SCHRONU_CONFIG_PATH`はCLIと同じ絶対pathをMCP起動設定へ明示してください。設定YAMLで指定した相対busy pathは設定ファイルの親directory基準です。未指定の既定busy pathは作業directory基準なので、異なるdirectoryから使う場合も設定YAMLでpathを指定してください。

設定と全11toolの対応、再読込・失敗時の契約は[MCP設定の共通仕様](docs/design/mcp_configuration.md)を参照してください。

### 余差累を調整するSkill

[schronu-fill-leeway](skills/schronu-fill-leeway/SKILL.md)は、今日から指定日までの各論理日を順に見て、後日のタスクを前倒しする案を提示します。上記のMCP serverをビルドして接続し、リポジトリ直下で次を実行すると他のプロジェクトからも利用できます。既存の同名Skillがある場合は先にリンク先を確認してください。

```shell
mkdir -p ~/.agents/skills
ln -s "$PWD/skills/schronu-fill-leeway" ~/.agents/skills/schronu-fill-leeway
```

例として `$schronu-fill-leeway dist_date=2026-12-25` は、今日から12/25までを調整します。移動先の最終日も移動元も「暦」と同じ今日から28日以内です。移動元は指定日より後も含みます。

Skillは近い日の単発タスクから順に前倒しを試算します。未完了の子がある親も、予定上で全ての子が終わってから実行できれば候補になります。移動対象に連動してその親まで前倒しされ、移動先の余差累が0以上になる場合は、親を移動対象の元の予定日まで保留する案も試します。試算では保存しません。親の保留を含む移動案を承認すると、MCPが再計算し、案が一致した場合にまとめて保存します。案、曜日ごとの利用可能時間、または日次終端が変わった場合は再承認が必要です。

選定規則、親タスクの保留、余差累の判定、MCPの入出力については[fill_leewayの設計](docs/design/fill_leeway.md)を参照してください。

### 利用可能なtool

AI向けの引数一覧は、MCPの`tools/list`で返す各toolの`description`にも記載しています。clientが入力型を汎用objectとして表示する場合も、説明文の`Arguments:`で引数名・型・必須条件・既定値を確認できます。未知の引数名は推測せず、公開されている名前だけを使ってください。optionalは省略可能という意味で、`null`を許すのは明記したfieldだけです。

締切の設定は`update_task`の`deadline_time`です。`deadline`や`deadline_date`という更新引数はありません。`create_task`は締切引数を持たないため、作成結果の`task_id`を使って`update_task`を呼びます。`list_tasks.period.field`の`deadline`は検索対象を選ぶ値です。

設定例 (`arguments`内の`task_id`は対象taskのUUIDへ置き換えます):

```json
{
  "name": "update_task",
  "arguments": {
    "task_id": "80d7db87-324e-4e8d-a5b7-ff78cd5bf39a",
    "deadline_time": "2026-12-25T19:00:00+09:00"
  }
}
```

解除は同じtoolへ`{"task_id": "80d7db87-324e-4e8d-a5b7-ff78cd5bf39a", "deadline_time": null}`を渡します。`deadline_time`の省略は変更なしです。子孫への適用などの詳細は以下を参照してください。

一般の日時fieldは、`2026-08-29T10:00:00+09:00`または`2026-08-29T01:00:00Z`のように、numeric UTC offsetまたは`Z`を含むRFC 3339で指定します。`get_schedule.from`、`get_schedule.until`、`defer_task.pending_until_date`、`fill_leeway.dist_date`は、時刻やtimezoneを含まない`YYYY-MM-DD`形式の日付です。task IDはUUID(例: `80d7db87-324e-4e8d-a5b7-ff78cd5bf39a`)で指定します。categoryは`earning`、`sustaining`、`recovery`、`investment`、`consumption`のいずれかです。

| tool | 主な入力 | 動作 |
| --- | --- | --- |
| `get_focus` | なし | 現在着手すべきtaskを返す。候補がなければ`task: null` |
| `get_task` | `task_id` | UUIDで指定した既存taskの詳細を返す |
| `list_tasks` | optional: `period`、`statuses`、`categories`、`query`、`root_task_id`、`limit`、`cursor`、`unbounded` | project treeのpre-orderでtaskをpage取得し、指定したfilterで絞り込む |
| `get_schedule` | optional: `from`、`until` | 設定した開始時刻のローカル論理日範囲と重なるschedule segmentを返す |
| `fill_leeway` | `dist_date`、optional: `approved_plan` | 指定日までの余差累を調整する前倒し案を試算し、承認済みの案を再検証して反映する |
| `create_task` | `name`、optional: `estimated_work_seconds`、`pending_until` | root project taskを作成する。見積もり省略時は900秒 |
| `breakdown_task` | `parent_id`、`names`、optional: `pending_until` | 入力順に親→子の直列taskを作り、`task_ids`を入力順に返す。指定親のdeadlineを全taskへ継承する |
| `defer_task` | `task_id`、`pending_until`または`pending_until_date`のどちらか一方 | 指定日時または指定論理日から探した最初の空きまでPendingにする |
| `defer_routine_task` | `task_id` | 親の反復設定に従ってdeadlineと開始時刻を次周期へ移し、固定予定を避けた最初の空きまでPendingにする |
| `complete_task` | `task_id`、optional: `finished_at`、`additional_actual_work_seconds` | 未完了の直接の子を持たないtaskを完了し、既存の実作業秒数へ指定値を加算する |
| `update_task` | `task_id`と、`name`、`estimated_work_seconds`、`actual_work_seconds`、`deadline_time`、`category`、`duration_statistics`、`repetition_duration_updates_enabled`のうち1つ以上 | 名前・見積もり・実作業秒数・deadline・root projectのcategory・繰り返し所要時間統計・自動更新設定を更新する |

`list_tasks.period`は必須の`field`、`from`、`until`からなり、RFC 3339日時の`from`以上`until`未満の半開区間です。`field`は`scheduled_start`、`created_at`、`deadline`、`completed_at`のいずれかです。`scheduled_start`では、計算されたschedule segmentの開始時刻が1つ以上この範囲に入るtaskを選びます。`statuses`は`todo`、`pending`、`done`、`categories`は上記categoryまたは未分類を表す`null`を配列で指定します。statusは現在時刻を反映した実効statusで判定します。`query`はtask名をUnicode lowercaseへ変換した部分一致で検索し、Unicode正規化は行いません。空文字列は検索filterなしとして扱います。`root_task_id`は指定task自身とそのsubtreeだけを対象にし、存在しないUUIDは`task_not_found`です。同じ配列内の値はOR、各filter間はANDです。`period`の省略、または`statuses`、`categories`の省略・空配列は、その項目では絞り込みません。

`list_tasks`はproject treeのpre-orderを維持し、既定で最大100件、`limit`指定時は1件から500件までを返します。応答は既存の`tasks`に加えて、続きがある場合はopaqueな`next_cursor`、終端では`next_cursor: null`を含みます。次pageでは同じfilterと`cursor`を渡し、`limit`だけは変更できます。全件取得は明示的な`unbounded: true`だけで有効になり、`unbounded`と`limit`または`cursor`の併用は`invalid_input`です。cursorの形式・version・filter・再開位置が一致しない場合や、前page取得後にrepository revisionが変わった場合も`field: cursor`の`invalid_input`になります。その場合はcursorを省略して先頭pageから取得し直してください。

`get_schedule.from`と`get_schedule.until`は、ローカル時刻設定した開始時刻を境界とする論理日の日付です。両方指定すると`from`の設定開始時刻以上`until`の設定開始時刻未満、`from`だけならその1論理日、`until`だけなら現在以上`until`の設定開始時刻未満、両方省略なら現在以上次の設定開始時刻未満を対象にします。schedule segmentは開始時刻だけでなく、その区間が対象範囲と重なるかどうかで選ばれます。

`get_schedule`の保存済みoccurrenceは変更操作に使える`task_id`を持ちます。繰り返しの将来回を示すread-onlyのprojected occurrenceは、一意な`occurrence_key`と繰り返し元の`source_task_id`を持ち、操作可能な`task_id`を持ちません。CLIの`全`と日付・名前filterでは既存の固定幅10列で表示し、B列へ表示専用のnil UUID(`00000000-0000-0000-0000-000000000000`)を置きます。この行はSpreadsheetのA〜J列へcopyしません。

`create_task.name`と`breakdown_task.names`の各要素は、前後の空白を除いて空でない文字列にします。`123`、`+123`、`-123`のように、数字だけ、または先頭の`+`か`-`と数字だけからなる名前は指定できません。`breakdown_task.names`は1〜64件です。`estimated_work_seconds`は非負の整数秒です。`create_task`では省略時に900秒を使い、`update_task`では省略時に現在の見積もりを維持します。`pending_until`を省略するとoriginal statusはTodo、指定するとPendingです。ただし指定時刻が未来でなければ実効statusはTodoになり得ます。`breakdown_task`では作成する全taskへ同じ`pending_until`を設定し、指定親のdeadline継承によってその時刻が早まる場合があります。

`defer_task.pending_until`はUTC offset付きのRFC 3339日時です。指定時刻はdeadline policyによって早まる場合があり、時刻が未来でなければ実効statusはTodoになり得ます。成功時は`task_id`を返します。

`defer_task.pending_until_date`はサーバーのローカル時刻で解釈する`YYYY-MM-DD`の論理日です。指定日を含む7論理日にわたり、各日の設定開始時刻から日次終端と翌日の設定開始時刻の早い方までで、毎週固定の`busy_time_slot`を避けた最初の空きを探します。当日は操作時刻以降を探し、過去の論理日は入力エラーです。空きがない場合や、その時刻が`deadline - 見積時間 - 5分`を過ぎる場合は保存しません。成功時は`task_id`と、保存したRFC 3339日時の`pending_until`を返します。

`defer_routine_task`の対象には自身のdeadlineと直接の親の反復間隔が必要です。日付指定延期と次周期延期では、実行時に設定先から固定予定を読み込みます。既定・明示のどちらのパスでも、固定予定ファイルの欠落・不正・読取失敗は`configuration_error`を返し、保存しません。繰り返しtaskの`complete_task`と`fill_leeway`も同じ設定と失敗規則を使います。設定を必要としない照会や完全日時指定の延期ではbusyファイルを読みません。

`complete_task.finished_at`の省略時は操作時刻を使い、`additional_actual_work_seconds`の省略時は0を加算します。routine親のchildを完了すると次のoccurrenceを作成して親の見積もりを調整する場合があります。この補正では完了するoccurrenceとその全子孫を対象とし、各taskの実作業秒数が正ならその値を、0なら見積秒数を用いた合計を今回のみなし実績とします。保存済みの実作業秒数は補完値で上書きしません。`complete_task`は非idempotentであり、完了済みtaskへの再実行でも実作業秒数を再加算し、routine occurrenceを再作成する場合があります。

`update_task`へ複数の更新fieldを渡した場合は、見積もり、実作業秒数、deadline、category、所要時間統計、自動更新設定、名前の順に適用します。`name`だけでも指定でき、対象taskのUUIDを維持したまま名前を更新します。前後の空白やUnicode表記は入力どおり保存し、空白だけの名前、符号付きまたは符号なしのASCII整数だけの名前、Unicode control characterを含む名前、`null`は拒否します。`actual_work_seconds`は完了状態にかかわらず対象taskの実作業秒数を非負の絶対値で上書きし、`0`でリセットできます。非`null`の`deadline_time`は、未完了の対象taskと未完了の子孫に上限として適用し、既存のより早いdeadlineは維持します。対象taskが完了済みなら、対象と子孫のdeadlineを変更しません。`deadline_time: null`は対象taskだけのdeadlineを解除します。`category`は対象taskが属するroot projectへ設定され、`category: null`で解除できます。各fieldの省略時はその値を変更しません。

`duration_statistics`は、`repetition_interval_days`を持つtask自身に設定します。`sample_size`、`mean_duration_seconds`、`m2_duration_seconds_squared`をまとめて指定し、全て0で初期化できます。繰り返しの実体回を初めて完了すると、実体回と各子孫の正の実績(0なら見積もり)の合計が正で、全件が集計対象の場合に1件を加えます。統計は繰り返し親のYAMLへ保存します。統計のない既存データは0件から蓄積し、過去履歴や完了後の実績変更は再集計しません。

Webの「計測を破棄して完了」と、CLIでフォーカス開始から60秒以内に実行した引数なしの `終` は、完了したtaskに `duration_statistics_excluded: true` を保存します。実体回の本体・子孫のどこかにこの記録があれば、その回全体を統計から除外します。除外した回も通常どおり次回見積もりの補正に使います。項目を省略した既存のYAMLは集計対象として扱います。

繰り返し親のYAMLまたはMCPの `update_task` で `repetition_duration_updates_enabled: false` を指定すると、完了時の所要時間統計の蓄積と次回見積もりの自動補正を止めます。次回分は親の現在の見積もりで生成します。YAMLでの省略時は有効です。無効中も保存済みの統計を保持し、`duration_statistics` で手動更新できます。`true` に戻すと保存済みの統計から蓄積を再開します。無効期間の完了分は集計対象外です。

例:

```json
{
  "name": "create_task",
  "arguments": {
    "name": "MCPから作成したtask",
    "estimated_work_seconds": 1800,
    "pending_until": "2026-08-12T09:00:00+09:00"
  }
}
```

```json
{
  "name": "list_tasks",
  "arguments": {
    "statuses": ["todo", "pending"],
    "categories": ["recovery", null]
  }
}
```

```json
{
  "name": "list_tasks",
  "arguments": {
    "period": {
      "field": "scheduled_start",
      "from": "2026-08-29T06:00:00+09:00",
      "until": "2026-08-30T06:00:00+09:00"
    }
  }
}
```

```json
{
  "name": "get_schedule",
  "arguments": {
    "from": "2026-08-29",
    "until": "2026-08-31"
  }
}
```

入力schema違反はJSON-RPC `-32602`、実行時の入力error・task不明・未完了child・保存失敗は`isError: true`のstructured tool resultとして返ります。`tools/call`中のrepository load失敗は`repository_load_failed`、lock競合は`repository_lock_contended`、その他のlock取得失敗は`repository_lock_failed`として返ります。これらの失敗はsessionをpoisonせず、修復または競合解消後に同じsessionから再試行できます。

write toolの保存に失敗すると、memory上のrepositoryとfileの状態が一致している保証がありません。失敗したrequestには`repository_save_failed`、同一sessionの後続`tools/call`には`repository_state_uncertain`と`recovery: "restart_server"`を返します。そのsessionを継続利用せず、MCP serverを再起動してrepositoryをfileから読み直してください。

### CLI・MCP・Webの排他lock

CLI、MCP server、Web serverは保存先直下の`.lock`へ同じOS advisory lockを取得します。CLIは起動時、60秒ごとの再描画、command実行時だけlockを取得します。command実行時はrepository cacheの確認、command実行、saveまで保持してから解放し、成功したcommandは即時保存します。MCP serverは`tools/call`ごとにlockを取得し、直前の操作からの短時間なlock引継ぎは最大100ms待機します。100msを超えて競合が続く場合は従来どおり`repository_lock_contended`を返します。取得後はrepository cacheの確認、tool実行、必要ならsave、response構築まで保持してから解放します。Web serverはbootstrap、task一覧取得、自動セッション選定、実績記録、task完了の各操作でlockを取得します。読み取り操作はresponse構築後、変更操作はtransaction保存後にlockを解放します。各processはidle中に共存でき、storage操作だけが直列化されます。`.lock`には`pid`、`started_at`、`mode`(`cli`、`mcp`、`web`)が記録され、`started_at`はそのstorage操作がlockを取得した時刻です。

新規projectのdirectory名は`YYYYMMDD-{project名}-{root UUID}`形式です。project名部分は可読性のための補助情報であり、URL以降の除去、`/`から`-`への置換、filesystemのcomponent長に収めるためのUTF-8境界での短縮を行います。一意なidentityには省略しないhyphenated形式のroot UUIDを使用するため、同日・同名や変換後に同名となるprojectも別directoryへ保存されます。従来の`YYYYMMDD-{project名}`形式もそのまま読み込み、既存directoryを新形式へ自動renameしません。

実際に`project.yaml`を変更する保存は、複数projectを1つのrepository transactionとして扱います。変更されたprojectだけをstagingし、immutable manifestとすべてのstaged fileをwrite・syncした後、liveな`project.yaml`を1件も変更する前に独立したcommit markerをatomicに作成してdirectoryをsyncします。このmarkerがtransactionの唯一のcommit pointです。markerの後に各projectを適用し、全projectの適用後にmanifestにtransaction UUIDとともに記録したrevision値へ`.revision`を最後にatomic更新します。`.revision`はCLI・MCP間でcacheを無効化するための補助metadataであり、commit pointやtask data、`project.yaml`のschemaではありません。既存storageに`.revision`がない場合もそのまま起動でき、最初の変更保存時に作成されます。内容が同じprojectは書き換えず、書き換えるfileの既存permissionは維持します。

各processは起動後の最初のstorage操作では必ずtransaction recoveryを行ってから全projectをloadします。reload時もrevision判定より前にrecoveryを行います。commit markerがない未完transactionは、live targetが未変更のためstagingを破棄して旧snapshotを維持します。markerがあるtransactionはcommit済みとし、project適用の途中や`.revision`更新の前後でprocessが終了していても、manifestに従って常に新snapshotへidempotentにroll-forwardし、最後に`.revision`を対応値へ揃えます。write対象の長さとchecksumはimmutable manifestへ記録され、recoveryは全entryについてlive targetまたはstaged fileの内容を照合してからlive targetを変更します。既に正しい内容のlive targetは適用済みとして扱い、対応するstaged fileが欠落していても残りのentryをroll-forwardできます。2回目以降はrecovery後の`.revision`が前回値と一致すればmemory上のtask treeを再利用し、現在時刻へのclock同期だけを行います。他processが保存して`.revision`が変わった場合は、次のCLI command、MCP `tools/call`、またはCLIの60秒ごとの再描画で全projectを1回loadし直します。稼働中の`project.yaml`直接編集は`.revision`を更新しないため検出対象外です。

CLIはlock競合時に最大1秒、10ms間隔で取得を再試行します。timeoutしたcommandは実行も保存もせず、入力とEnterを押した時点のカーソル位置を保持するため、競合解消後にEnterで再試行できます。この入力状態の保持は、load失敗を含む全Submit Retryに適用します。MCP callはlockの引継ぎを最大100ms待機し、それでも競合が続く場合は`repository_lock_contended`と`recovery: "retry"`を返します。競合中のstorage操作が終わった後に再試行してください。`.lock` fileはprocess終了後も残りますが、fileの存在だけではlock中を意味しません。OS lockを取得できるかどうかで、実際のlock状態を判定します。取得成功時にmetadataは上書きされます。

CLIのCtrl-Cは未送信の入力だけを破棄します。既に成功したcommandは保存済みであり、session全体をrollbackしません。CLI commandのsaveに失敗した場合は、memoryとfileの状態が一致している保証がないためCLIを終了します。保存先を確認・修復してからCLIを再起動してください。

稼働中のprocessがある状態で`.lock`や`.revision`、保存先直下の`.schronu-transactions`を削除・編集すると、排他、cache無効化、またはcrash recoveryが破れる可能性があります。いずれも手動変更しないでください。`.revision`が壊れた場合はCLIと全MCP serverを停止し、`.revision`だけを削除してから再起動すると、次の変更保存時に再作成されます。異常終了後は、まず通常どおり再起動してOS lockが解放済みか確認してください。静止した状態で不正なsymlinkとなっているtransaction用directoryやmaterialは拒否します。

### backupと安全上の注意

稼働中のstorageは手動copyではなく、次のCLI commandでbackupとrestoreを行うことを推奨します。いずれも対話・非対話モードで利用できます。

```shell
schronu backup <snapshot_dir>
schronu backup verify <snapshot_dir>
schronu restore <snapshot_dir> <destination_dir>
schronu restore current <snapshot_dir> <pre_backup_dir> REPLACE_CURRENT_STORAGE
```

`backup`は現在のstorageのexclusive lockを取得し、停止済みtransactionのrecoveryとstrict repository検証を行ってから、`.revision`と全projectが同一時点に揃ったsnapshotを未存在の`snapshot_dir`へ公開します。他のCLI、MCP、Webは停止する必要がありませんが、同じstorageを操作中でlockを取得できない場合は、その操作の完了後に再試行してください。snapshotは`.lock`、transaction用directory、既知のtemporary・staging artifactを含みません。

`backup verify`はsource storageを読まず、manifestとpayloadの構成、revision、file数・長さ・digest、strict YAML、task UUID重複、path traversal、symlink、予約path、fileの欠落・余剰を検査します。作成直後とrestore前に実行してください。

`restore`は検証済みsnapshotを、現在のstorageではない未存在の`destination_dir`へatomicに展開します。これが既定の安全なrestoreです。展開後は`SCHRONU_STORAGE_DIR=<destination_dir> schronu 検証`で製品のrepository検証を通し、内容を確認してからstorageの切替を行ってください。

`restore current`は現在のstorageを上書きする破壊的操作です。完全一致の確認token `REPLACE_CURRENT_STORAGE`、exclusive lock、未存在の`pre_backup_dir`が必要です。snapshotのstrict verifyが成功した後、現在のstorageを`pre_backup_dir`へbackupしてからtransactionで置換します。不正なsnapshot、既存のpre-backup、lock競合では現在のstorageを変更しません。実行後は`backup verify <pre_backup_dir>`で事前backupも検証し、必要になるまで保持してください。

snapshotのretentionは運用者が管理します。Schronuは古いsnapshotやpre-backupを自動削除しません。保持数や保持期間を決め、`backup verify`に成功した別世代を少なくとも1つ残した上で、不要なsnapshotを手動削除してください。

snapshotはtask名、時刻、工数などの`project.yaml`原文を保持するため、機密情報として扱ってください。Unixではpayloadのfileとdirectoryのmodeをsnapshotとmanifestへ保持し、restore時に復元しますが、snapshotを置く親directoryのpermission、access control、暗号化、外部へのcopyは運用者の責任です。信頼できるaccountだけが読める場所を指定してください。

既定のresource limitはmanifest 8 MiB、file 10,000件、1 file 64 MiB、payload合計256 MiB、相対path 4,096 byte、path depth 64です。上限超過時はbackup・verify・restoreを拒否します。manifestの長さ付きFNV-1a 64bit digestは偶発的な破損を検出するためのもので、暗号学的な耐改ざん性や送信者の真正性は保証しません。信頼できない相手から受け取ったsnapshotをrestoreしないでください。

CLIが利用できない場合だけ、offline fallbackとしてCLI、全MCP server、Web serverを停止し、OS lockが解放されたことを確認してから、`.lock`を除く保存先directoryの内容をdirectory構造ごとcopyしてください。異常終了後は、可能な限り先に通常起動してtransaction recoveryを完了させてください。手動復元と`project.yaml`の直接編集は全process停止中に限り、完了後に`schronu 検証`を通してからprocessを再起動してください。`.lock`はtask dataではないためbackup・restore対象外です。

stdio接続を許可したMCP clientはtaskの作成・変更・完了とfile保存を実行できます。信頼できるローカルclientだけに設定し、保存先のfilesystem permissionとbackupを管理してください。repository transactionの脅威modelは、Schronuのadvisory lockに従うprocess同士の併用とprocess crashです。path検証後に外部processがfilesystem entryを悪意的に差し替えるsymlink TOCTOUには完全な保護を提供せず、transactionに限らないrepository全体の将来のsecurity debtとして扱います。初版の対象外は、team共有、端末間同期、network transportです。

## CLI

``` shell
schronu
```

起動すると、デフォルトでは最も優先度が高いタスクにフォーカスが当たり、それが表示されます。
対話モードで最後のキー入力から60秒間操作がない場合、進捗表示を含む画面全体を自動更新します。入力途中のコマンドとカーソル位置は維持されます。

### フォーカス中のタスクのタイマーを起動する

macOSの対話モードで`計`または`timer`を入力すると、ショートカット`TimerForSchronu`を起動します。ショートカットへのテキスト入力は、見積秒数から記録済み実績秒数と今回のフォーカスで経過した完了済み整数秒を引いた残り秒数です。たとえば見積901秒、実績182秒、今回のフォーカス123秒なら`596`を渡します。残りが0秒以下、またはフォーカス中のタスクがない場合は起動せず、理由を表示します。実績とフォーカス状態は変更しません。

対話セッション中は、Schronuが起動したタイマーの予定終了時刻をタスクごとに記録します。同じタスクのタイマーが実行中と推定される間は再起動せず案内します。別タスクのタイマーが実行中なら、併走を案内して新たに起動します。記録はSchronuを終了すると消え、非対話実行にも引き継がれません。時計アプリで手動キャンセルした場合や、`open`の成功後にショートカット内で失敗した場合は検知できないため、表示は推定です。フォーカスを外しても時計アプリのタイマーは自動削除されません。

対話モードで`計 忘`または`timer forget`を入力すると、フォーカス中のタスクに対するSchronuのタイマー起動記録だけを消します。次の`計`は、その時点の残り秒数で通常どおり起動を判定します。記録がない場合や非対話実行ではその旨を表示します。時計アプリのタイマーは停止しないため、元のタイマーが残っていると2本動く可能性があります。残り秒数が0以下なら記録を消しても起動しません。

### タスクを選択してTodoへ戻す

``` shell
schronu> 選
schronu> 選 00000000-0000-0000-0000-000000000001
schronu> pick
schronu> pick 00000000-0000-0000-0000-000000000001
```

`選 [task_id]`または`pick [task_id]`は、対象タスクを選択してTodo状態へ戻します。
task_idを省略した場合は、現在フォーカスが当たっているタスクを対象にします。フォーカスしているタスクがなければ何も変更しません。
複数の引数を渡した場合は、先頭のtask IDだけを受理し、2個目以降を無視します。

### タスクを細分化する

``` shell
schronu> 下 段階A 段階B 段階C
```

フォーカス中のtaskから`段階A`→`段階B`→`段階C`と、入力順に親子の鎖を作ります。`breakdown`と`bd`も同じ動作です。名前は1〜64件指定でき、作成した全taskのIDを入力順に表示します。フォーカスは末端の`段階C`へ移ります。親の作業は子の作業後に予定されるため、着手順は`段階C`→`段階B`→`段階A`です。

`下`と`割` (`split`、`sp`) は、親の実効ステータスが`Pending`なら、作成するすべての子taskに親の有効な`pending_until`を引き継ぎます。開始時刻によって保留中の場合は、親の開始時刻まで子taskを保留します。子taskの締切と見積もりに応じて、保留期限が前倒しされる場合があります。

`刻 [minutes]`または`slice [minutes]`は、現在のフォーカス時間を完了子タスクとして記録します。対話モードで分数を省略するとフォーカス開始からの完了済み整数秒、指定するとその分数を使用します。非対話モードではフォーカス開始と実行時刻が同じため、分数を指定してください。子の名前は`元の名前-YYYYMMDD-HHMM`で、元taskの既存実績は維持します。0秒、完了済みtask、繰り返し設定を持つtask自身、フォーカスなしはエラーです。成功時だけフォーカスを解除します。

### 今フォーカスしているタスクの名前を変更する

```text
schronu> 名   新しいタスク名
schronu> 名 "スペースが 入った名前"
```

`名 <name>`は現在フォーカスしているtaskの名前だけを変更します。UUID、親子関係、フォーカス、作業開始時刻は維持します。フォーカスがない場合は何も変更しません。同じ名前を指定した場合は永続変更として扱いません。

名前は1引数で指定し、空白を含む場合は既存のCLI規則に従ってsingle quoteまたはdouble quoteで囲みます。commandと名前の間の空白は区切りとして扱い、quote内の先頭・末尾・連続する空白は保持します。名前の省略、quoteなしの複数引数、未閉鎖quoteは入力errorです。空白だけ、optional sign付きASCII整数だけ、Unicode control characterを含む名前は既存のtask名規則により拒否します。

非対話実行でも名前を1つのOS argvとして渡します。

```shell
schronu 名 "スペースが 入った名前"
```

### 今フォーカスしているタスクをしばらく先送りにする
``` shell
schronu> defer 5 minutes
```

今フォーカスが当たっているタスクを指定した期間Pending状態とします。

### 親タスクを段階的に先送りする

``` shell
schronu> 押 2
schronu> extrude 2
```

`押 n`または`extrude n`は、フォーカス中のTodoタスク自身を変更せず、コマンド実行時刻を基準に、直接の親を`n`日後、次の祖先を`2n`日後、以降も同じ間隔でPending状態にします。祖先の`start_time`は変更しません。`extrude_skip_weekdays`に指定された曜日へ当たった場合は次の許可曜日まで進め、その日時から次の`n`日を数えます。

フォーカス中のタスクがPendingの場合は、従来どおり対象自身の着手可能時刻から対象と祖先を順に先送りします。Doneの場合、引数を省略した場合、またはフォーカス中のタスクがない場合は何も変更しません。

### 指定日の予定枠を空ける・集める

``` shell
schronu> 空 13:00
schronu> 集 120
schronu> clear 13:00 8/15
schronu> gather 24:00 8/15
schronu> 空 13:00 明
schronu> 集 24:00 月
```

2引数の`空|clear <時刻または分>`と`集|gather <時刻または分>`は従来どおり、現在のタスク状態を対象に処理します。

3引数の`空|clear <時刻> <月/日|明|曜日>`と`集|gather <時刻> <月/日|明|曜日>`は、実行時の予定表から、指定日に配置された未完了の葉タスクを選びます。分割されたタスクは、指定日に始まるセグメントが1つでもあれば1回だけ処理します。再計算で別の日から繰り上がるタスクは今回の処理に含めません。

指定時刻との比較にはタスク自体の着手可能時刻を使います。Todoでは`start_time`、Pendingでは`start_time`と`pending_until`の遅い方です。どちらのコマンドも`start_time`を維持し、締切による保留期限の補正や固定予定の配置規則は従来どおり適用します。

- `空`は、指定時刻より前に着手できるタスクを指定時刻までPendingにします。たとえば`空 13:00 明`は、明日09:00から着手でき、優先順位で14:00に配置されたタスクも13:00まで保留します。
- `集`は、指定時刻までに着手できるPendingタスクの`pending_until`を、指定論理日の設定開始時刻に移します。状態はPendingのままです。`集 13:00 明`は明日13:00ちょうどに着手できるタスクも含みます。

`<月/日>`が過去なら翌年として解釈します。`明`は次の論理日、曜日は`月`から`日`のうち明日以降で最も近い論理日です。当日と同じ曜日を指定した場合は翌週になります。Schronu論理日は設定した開始時刻(既定06:00)に始まります。指定日の設定開始時刻より前の時刻は翌暦日の時刻として扱い、`24:00`以降も受け付けます。既定06:00では、たとえば`8/15`の`03:00`は8月16日03:00、`24:00`は8月16日00:00です。不正な時刻や、論理日の開始ちょうどのような空区間は何も変更しません。

### 今フォーカスしているプロジェクトのカテゴリを設定する

``` shell
schronu> 類 資
schronu> 類 _
```

今フォーカスが当たっているタスクが属するプロジェクトにカテゴリを設定します。

`獲`、`維`、`回`、`資`、`消`、または `earning`、`sustaining`、`recovery`、`investment`、`consumption` を指定できます。

`_`、`none`、`clear` を指定すると未分類に戻します。

### 繰り返しタスクを作る

```text
繰 <名前> <見積分> <繰返間隔> [開始時刻] [締切時刻]
繰 定期点検 15 2 06:00:00 09:00:00
```

`繰` (英語形は `repeat`) は、フォーカス中のタスクの下に繰り返し親を作ります。間隔は正の整数の日数です。1〜7日なら、今日から指定間隔ごとに `floor(7 / 繰返間隔)` 件を作り、各回が7日ごとに繰り返します。8日以上なら今日の1件を作り、指定の日数で繰り返します。例では今日・2日後・4日後に15分の実タスクができます。

時刻は `1:00`、`01:00`、`1:00:30`、`01:00:30` のように指定します。時は1〜2桁、分と秒は2桁です。時刻を1つ指定すると開始時刻になり、開始の既定値は設定した開始時刻、締切は明示したdefault_deadline_timeまたは開始の1秒前です。Schronu日は設定開始時刻区切りで、開始時刻より前は翌暦日です。初回は指定時刻を過ぎていても今日に作ります。開始時刻は着手可能時刻です。締切は同じSchronu日の開始時刻より後に指定してください。

将来分は一覧に見込みとして表示します。実タスクを完了すると、その回の締切日を起点に次回の実タスクが1件作られます。作成成功後は繰り返し親にフォーカスします。

完了時に生成する次回タスクは、`後 <開始日>`相当のPendingで作成します。`start_time`が属する論理日(設定開始時刻区切り)から、毎週固定の`busy_time_slot`を除いた最初の空きを探し、`pending_until`へ保存します。締切が12/14で`days_in_advance: 3`なら12/11から探します。

検索は各日の設定開始時刻から日次終端と翌日の設定開始時刻の早い方まで、対象日を含む7論理日です。当日は現在時刻以降、過去日は既存の日付指定と同じく指定日の開始時刻の1秒後を使います。開始時刻は着手の下限として維持し、締切による保留期限の補正も`後`と共通です。

7論理日すべてに空きがない場合は、完了を記録し、次回タスクは保留期限を自動設定せず従来どおり生成します。この動作はCLI・MCP・Webの完了とWebのオフライン完了再送に共通です。

### 繰り返しタスクの見積もりを揃える

``` shell
schronu> 揃
schronu> 揃 15
schronu> 揃 15 全
```

繰り返しタスクにフォーカスした状態で引数なしの `揃` を実行すると、未完了かつ見積もりが0ではない直下の子タスクの見積もりの平均を計算し、対象の子タスクをその値に揃えます。平均は秒単位で計算し、1秒未満を切り捨てます。例えば10分と15分は、どちらも12分30秒になります。対象がない場合は変更しません。英語形では `arr` または `arrange` を使用します。

繰り返しタスクにフォーカスした状態で `揃 15` を実行すると、未完了の直下の子タスクの見積もりを15分に揃えます。見積もりが0の子タスクは変更しません。

明示指定できる見積もりは0分以上1439分以下です。範囲外または数値でない場合、見積もりは変更されません。この範囲制限は、引数なしの平均計算には適用しません。

`揃 15 全` と指定すると、見積もりが0の子タスクも15分に変更します。英語形では `arr 15`、`arr 15 all` を使用します。いずれの場合も、完了済みの子タスクは変更しません。

### 今フォーカスしているタスクを完了する

``` shell
schronu> 終
```

今フォーカスが当たっているタスクをDone状態とします。  
引数なしの `終` は、現在時刻を完了時刻として記録します。フォーカス開始から60秒以上なら、経過した整数秒を実作業時間に加算します。繰り返しの所要時間統計には60秒を超えた場合に計上します。60秒ちょうどでは実績に60秒を加算し、その回は統計から除外します。

実作業時間を自動加算せずに完了時刻だけを指定する場合は、以下のように入力します。

``` shell
schronu> 終 今
schronu> 終 14:30
schronu> 終 14:30:45
schronu> 終 14:30 明
schronu> 終 14:30 7/4
schronu> 終 14:30 2026/7/4
schronu> 終 14:30 月
schronu> 終 14:30:45 2026/7/4
```

`終 今` と時刻指定の `終` は、フォーカス時間にかかわらず通常の集計対象です。
`終 今` は実作業時間を加算せず、現在時刻を完了時刻として記録します。  
`終 14:30` は実作業時間を加算せず、今日の14:30を完了時刻として記録します。秒まで指定したい場合は `終 14:30:45` のように入力します。日付指定は `始` コマンドと同じ形式で解釈されます。

### 日付や日数を指定して先送りにする

`d` と `後 明` は翌論理日から、`後 3日`、`後 3 日`、`defer 3 days` は3論理日後から、毎週固定の `busy_time_slot` を除いた最初の空き時刻を探します。対話モードの `w` は `後 7日` と同じく、7論理日後から最初の空き時刻を探します。

`後 月` などの曜日指定は次の該当曜日を使い、現在論理日が同じ曜日なら翌週です。0以下の日数指定では現在時刻を延期処理に渡します。

`後 12/5` は今年の指定日の設定開始時刻までは今年を使い、その時刻を過ぎていれば翌年を選びます。`後 2026/12/05` は年付きの日付を指定します。現在論理日を指定した場合は現在時刻以降を探し、過去の論理日を指定した場合は指定日の設定開始時刻直後を延期処理に渡します。`後 9:30` や `後 25:30` は時刻指定で、`25:30` は翌暦日の01:30を指します。

空き時刻の検索は各日の設定開始時刻から日次終端と翌日の設定開始時刻の早い方までです。空きがない日は翌日へ進み、対象日を含む7論理日に空きがなければ、その理由を表示して先送りを見送ります。

### 低優先度タスクを連続して先送りにする

``` shell
schronu> 低
schronu> defer 7 days
schronu> defer 7 days
schronu> 高
```

起動中に `低` または `low` を入力すると、フォーカスの自動選択を低優先度モードに切り替えます。
`低 0` のように日数を指定すると、低優先度モードで最近扱いする着手可能日の範囲を変更できます。
日数を省略した場合は0日として扱います。
`defer` 後も低優先度モードが維持されるため、低優先度タスクを順に後ろ倒しできます。
`高` または `high` で通常の高優先度モードに戻ります。

### 現在のタスクを一時的に伏せる

```shell
schronu> tuck
schronu> 伏
schronu> t
```

`TuckAway`は、現在のタスクを現在の高・低優先度モードの自動フォーカス候補から一時的に外し、次の候補へ進む対話モード専用コマンドです。canonical inputは`tuck`、aliasは`伏`と`t`です。taskのstatus、優先度、着手可能時刻、`pending_until`は変更しません。

伏せたtask IDは同じモードの間だけCLI process内に保持されます。`高`または`低`を切り替えた場合だけでなく、同じコマンドを再入力した場合も伏せた一覧をresetします。CLIを再起動した場合も伏せた状態は残りません。task一覧やscheduleからはtaskを隠しません。

`見 <task_id>`を使うと、伏せたtaskにも明示的にフォーカスできます。`見`、`focus`、`fc`に複数の引数を渡した場合は、先頭のtask IDだけを受理し、2個目以降を無視します。この明示フォーカスは元の高・低モードと伏せた一覧を変更しません。`外`または`tuck`(`伏`または`t`)で明示フォーカスを終了すると、元のモードと伏せた一覧から自動選択し直します。

`終`で子タスクを完了したときは、自動選択でも`見`による明示選択でも、親に未完了の子が残っていれば元のモードと伏せた一覧から自動選択し直します。繰り返しの次回分が生成された場合もこれに含みます。最後の子が完了して未完了の子がなくなれば、親タスクにフォーカスが移ります。

### 先送り中のタスクを余差累に合わせて前倒しする

`詰 [最終日] [試算]` または `pack [最終日] [preview]` を対話・非対話の両方で使えます。日本語と英語の別名は組み合わせられます。

| コマンド | 動作 |
|---|---|
| `詰` | 今日を含む7日間を即反映 |
| `詰 12/16` | 今日から12/16までを即反映 |
| `詰 試算` | 既定の7日間を保存せずに確認 |
| `pack 12/16 preview` | 今日から12/16までを保存せずに確認 |

最終日も対象に含みます。`M/D`、`YYYY/M/D`、`YYYY-MM-DD` が使えます。設定開始時刻を境界とする今日から28日間の範囲で、年を省略した過去の月日は翌年として解釈します。

「暦」の余差累が負の日に、近い日から単発タスクを前倒しして余差累を負のまま0に近づけます。同じ移動元で残作業時間が同じときだけ優先度の高い候補を先に試します。未完了の子がある親も依存順を守れる場合は対象です。繰り返し作業は除外します。

移動行に続いて必要な親の保留、日付別の余差累の変化、移動件数と合計時間を表示します。`試算` を外して実行すると、その時点の最新状態から再計算して保存します。提示した案との一致を確認して反映するには[MCPとSkill](#余差累を調整するskill)を使います。詳細は[前倒しの共通仕様](docs/design/fill_leeway.md)を参照してください。

### 過負荷を翌日へ平坦化する

``` shell
schronu> 平
```

`平`は、現在のSchronu日(設定開始時刻区切り)から28日後までを調べ、日次の確保時間を100%超えている日のタスクを翌日へ押し出します。押し出し先が過負荷になった場合も同じ処理を繰り返すため、途中の日を飛び越えずに負荷が後方へ伝播します。`busy_time_slot`で表される毎週定期的な行動不能時間も確保時間へ反映されます。

延期候補は、葉よりも着手可能になるのが遅い親タスクを優先します。同じrankでは期限がない、または期限が遅いタスク、優先度が低いタスク、現在の予定開始が遅いタスクの順です。親を延期しても子孫の状態は変更しません。タスクは分割せず、残作業時間0、待っていることを表すタスク、1日の最大容量を超えるタスク、現在の予定が論理日境界をまたぐタスクは対象外です。

`end_of_day_offset_minutes`で定めた日次終端より後でも、次の論理日開始より前の予定は直前の論理日に属する延期候補として扱います。日次終端の前後に分割されたタスクも、全ての作業が同じ論理日内ならタスク単位で翌日へ押し出します。

28日後の過負荷からあふれたタスクは、29日後から34日後を使わず、35日後の設定開始時刻へ退避します。この退避先には日次容量の上限を適用しないため、実際の予定は35日後以降へ展開されます。通常延期と退避のどちらでも、仮予定によって親子や既存タスクに新たな期限超過が生じないことを確認します。

延期可能なタスクがない過負荷日は未解消として残し、翌日以降の平坦化を続けます。一部の日を解消できなくても、成立した移動は保存します。未解消日については、超過時間、延期不能となった理由別の件数、その理由を代表するtaskを1件表示します。全ての過負荷日が延期不能で移動が0件の場合も、警告付きで正常終了します。

同じタスクが複数日押し出された場合も、出力と保存は最初の延期元から最終延期先への1回にまとめます。移動件数に固定上限はありません。

移動結果の各行は`平 <延期元> <延期先> <見積時間> <優先度> <task ID> <task名>`の列順で表示します。延期元はコマンド実行開始時の予定日、延期先は連鎖後の最終日です。

英語形では`flatten`または`flat`を使用します。

### タスクツリーを表示する
``` shell
schronu> tree
```

今フォーカスが当たっているタスクのタスクツリー全体を表示します。


### 完了したタスクを表示する

```shell
schronu> 済
schronu> 済 8/11
schronu> 済 2026/8/11
```

`済 [日付]`は指定logical dateの設定開始時刻から翌日の設定開始時刻未満に完了したtaskを、完了、実績、見積、実績と見積の差、task_id、プロジェクト、project_id、タスク名の固定幅表で表示します。英語形は`completed [日付]`です。完了taskの実績が0秒の場合は見積時間を実績として扱います。現在logical dateでは、今日のschedule segmentを1つ以上持つ未完了の実taskをUUIDで重複排除し、各taskの生の`actual_work_seconds`合計を「進行中」として表示します。表の後に空行を1行挟み、進行中を加えた実績合計、`busy_time_slot`を除いた利用可能時間、実績合計が利用可能時間に占める記録率を表示します。過去日と明示した未来日は進行中を表示または合計しません。現在logical dateの利用可能時間は設定した開始時刻から現在時刻と日次終端の早い方まで、過去日と明示した未来日は設定した開始時刻から日次終端までです。利用可能時間が0秒なら記録率は`--`です。日付省略時は現在logical date、年を省略した`M/D`は現在logical date以前の直近の同月日、`YYYY/M/D`は指定年として扱います。閏日の年省略は直近の有効年まで遡り、明示年の将来日も受理します。

完了時刻は秒を切り捨てたlocal `HH:MM`、実績・見積は秒精度で100時間以上も省略しない`HH:MM:SS`、差は0を含め必ず符号を付けた`+/-HH:MM:SS`です。プロジェクト列は表示幅20に収まらない場合だけ末尾を`…`にし、task_idとproject_idはハイフン付きUUIDを省略せず表示し、project_idは所属projectのroot task UUIDです。タスク名は省略しません。該当taskがなければ見出しの後に「完了したタスクはありません。」と表示します。

### タスク一覧を表示する

```shell
schronu> all
schronu> 全 9/26
schronu> 全 2026/09/26
```

タスクの一覧を以下のように表示します。
`全 9/26` のように年を省略した日付を指定すると、`後 9/26` と同じく、現在から未来方向で直近の9月26日を年付きの日付へ補完して、その日の予定を表示します。例えば現在が2026年8月なら `全 2026/09/26`、現在が2026年10月なら `全 2027/09/26` として扱います。英語形では `all 9/26` を使用します。
年を固定したい場合は `全 2026/09/26` のように指定してください。

`全 <分>`は、指定分数より残作業時間が短い着手可能なleaf taskから、残作業時間が最大のものを1件表示します。予定が分割されていてもtask全体で比較します。残作業秒は通常`見積秒 - 実績秒`、実績が見積を超えた場合は`2 × 見積秒 - 実績秒`とし、負値は0秒にします。

`全`は設定した開始時刻を境界とするlogical dateごとに予定開始時刻の降順で表示します。1つのtaskまたは繰り返し予測が複数segmentへ分割された場合、task名の先頭へ`<segmentの分数/全体見積もり分数>`を表示します。`全 <pattern>`のどの絞り込みも、まずtaskを選別し、選別済みの`TaskListDisplayRow`を予定順へ並べた後、隣接する表示taskだけから日付区切りを計算します。隣り合うtaskのlogical dateが翌日に変わる場合はtask名欄の直前までの88マスの横線、2日以上離れる場合は88本の横線に続けて間に予定のない日数を「N日間の空き時間」と表示し、後ろを横線で埋めて全体を157マスに揃えます。いずれも後続taskの直前へ表示し、検索不一致taskの日付は日数計算に含めません。`単`も`全 単`と同じ日付区切りを表示し、反復taskを除外した後の表示taskだけで区切りと空き日数を計算します。

task一覧は、標準出力が端末の場合にtask名をANSI 256色で表示します。固定taskは濃いマゼンタ(127)、繰返taskは青(33)、単発taskは橙(208)です。予定上の締切超過`v`のiconと締切列は赤(196)、超過せず着手予定logical date内に締切が来る`!`のiconと締切列は黄(214)、犠牲候補`A`のiconは濃紫(129)、それより先の締切列は明緑(34)で表示します。通常の`-`と今日着手予定の`/`は無色です。この配色は`全`、`今`、`尾`とそれらのfilter表示に共通です。色は付加情報であり、既存の`【繰】`、`!`、`v`、`A`、`/`、`-`は維持します。パイプ・リダイレクト時はANSI escape sequenceを含まず、A〜J列のtask行と日付境界の非task行をプレーンテキストで出力します。read-onlyの繰り返し予測も同じ固定幅10列で表示し、J列のtask名は実体回と同じ`【繰】(N)`prefix付き、task ID列には表示専用のnil UUIDを置きます。内部のoccurrence keyと元taskのUUIDは通常のCLI表示へ露出しません。`shell/copy_for_spreadsheet.sh`はnil UUID行をparse後に除外するため、SpreadsheetのA〜J列定義は変わりません。

`【前N】`はleafかつ相手待ちでないtaskに表示します。実taskのNは、最速着手可能日時のlogical dateから、`start_time`と現在の同期日時の遅い方のlogical dateを引いた日数です。保留を解除して早められる日数を表し、混雑によって実際の予定開始が遅れた日数は含めません。繰り返し予測では、予測回の予定開始日から着手可能日を引いた日数です。いずれも設定開始時刻区切りで計算し、正の日数だけ表示します。`暦`・`帯`の前倒し可能負荷も同じ判定を使います。

末尾側から犠牲候補を確認したい場合は、以下のように表示します。

```shell
schronu> 尾
```

`尾` は `尾 今` として扱われます。予定計算は `all` と同じまま、今日のタスクについて低優先度のタスクほど下側に表示します。同じ優先度の場合は、作業予定時刻が遅いタスクほど下側に表示します。見積もりより長くなったり割り込みタスクが発生したりした場合に、後ろへ押し出されやすい候補を確認するために使います。
`尾 週` のように指定すると、`全 週` と同じ絞り込みをこの順序で表示します。

`今`、`today`、`全 今`、`尾`、`尾 今` のように今日のタスクを絞る表示では、一覧の末尾に「残り拘束時間」「完了見込み日時」、`rep ρ` と `Lq`、`one ρ` と `Lq` を、`暦`・`帯` と同じ形式で表示します。

`暦`と`帯`の締切警告は、タスクごとの最終予定終了時刻が実際の締切を超えた場合に表示します。今日まで、明日、2日後から6日後までの3区分で、対象task数、最初の対象日、最大超過時間を要約し、予定上の締切超過(`v`)だけの確認には`全 超`を使用します。`全 v`も互換aliasとして使用できます。`全 〆`は、各taskの着手予定logical date内に締切が来る`!`と予定上の締切超過`v`をまとめた締切注意一覧です。予定終了時刻と締切が同時刻なら警告しません。`暦`の`〆差`と`〆差比`は、締切が属する論理日ごとの見積作業量と日次容量を比較します。容量は`end_of_day_offset_minutes`の終端 (既定は翌00:30) までなので、深夜の締切に間に合う予定でも容量不足が出る場合があります。

終了予定時刻の警告も、今日、明日、2日後から6日後までのローリング7日間を対象にします。今日と明日は当日の超過時間を表示し、週次警告は累積の空き時間を超過した日数、最初の超過日、期間内の最大超過時間を要約します。今日の候補は`尾`、明日は`尾 明`、週次は`尾 週`で確認し、週次の調整では7日後以降を延期先にします。容量と見積作業量が等しい日は警告しません。

### 直近の負荷を帯で表示する

```shell
schronu> 帯
schronu> band
```

`帯` は `暦` と同じ直近28日の日次集計を、1文字15分、96文字で24時間を表すASCIIの積み上げ棒として表示します。日付の後ろには余差累と空差累をこの順に、符号付きの `HH:MM` 形式で表示します。時と分は2桁にゼロ埋めされ、正の余差累・空差累は赤、負は緑、余差累0だけは黒、空差累0は緑で表示されます。タスクが24時間に収まらない場合は、超過時間を15分単位に丸め、閉じ括弧の右側へ `>` を表示します。標準出力が端末の場合、帯と凡例の記号はANSI 256色で表示されます。

```text
# 利用不可  x 経過済み  = 繰返  - 単発  : 余差  . 空き  > 超過  (1文字=15分)
```

色は順に、利用不可が淡青(110)、経過済みが灰(244)、繰返が青(33)、単発が橙(208)、余差が暗緑(28)、空きと負の累積差分・空差累0が明緑(34)、余差累0が黒(0)、超過と正の累積差分が赤(196)です。標準出力が端末の場合にだけANSIエスケープシーケンスを含め、パイプ・リダイレクト時は無色で出力します。

`#` は24時間からその日の全日空き時間を引いた利用不可時間です。`x` は当日だけに表示され、同日の全日空き時間から現在以降の空き時間を引いた、既に経過した空き時間を表します。`:` はrho 0.7に対する当日の余裕です。

15分未満の端数は区分ごとに丸めず、先頭からの累積時間を15分単位へ四捨五入して各区分の境界を決めます。このため短い区分が0文字になる場合はありますが、閉じ括弧内は常に96文字になります。

### 繰返負荷を集計表で表示する

```shell
schronu> 荷
schronu> routine-load
```

`荷`は現在logical dateから27日後までの連続28 logical datesのscheduleを、実taskは最寄りの繰返祖先、予測回は繰返元taskごとに集計します。繰返間隔、28日合計、発生日数、1日平均を出力内の最大表示幅で右揃えし、可変長のプロジェクト名と繰返名を末尾列へ表示します。発生日数は予定が発生するlogical dateの異なり数で、同じ日の複数segmentは1日として数えます。1日平均は合計時間を発生日数で割り、1分未満を切り捨てた`HH:MM`です。CLIとWebは同じapplication層の集計を使います。

対話モードを起動せずに、1つのコマンドだけを実行して標準出力へ出すこともできます。

```shell
schronu 今
schronu 尾
schronu 尾 週
```

この非対話実行では、第1 argvをcommand、後続argvをその引数として扱います。各argvの境界と内容は維持され、結果は標準出力へ出し、成功した更新コマンドはタスクファイルへ保存されます。
`tuck`、`伏`、`t`は対話モード専用のため、非対話実行では入力errorになり、taskの状態もfileも変更しません。

コマンド入力が不正な場合は、`[Error] 入力エラー: <field>: <理由>`を表示します。対話モードではエラーを表示して入力待ちへ戻り、非対話実行では標準エラーへ表示して非0で終了します。不正入力ではタスクの状態を変更せず、保存も行いません。タスクが見つからない、未完了の子があるなどの操作拒否も診断として表示されます。browserまたはObsidianの起動に失敗した場合は外部起動エラーとして表示されます。

標準出力の受け手が先に終了した場合(`BrokenPipe`)は、対話・非対話のどちらでもパイプライン利用時の正常終了として扱います。それ以外のterminal出力失敗とraw mode初期化失敗は、原因を保持したI/O errorとして非0で終了します。対話モードでraw modeの開始に成功した後は、通常終了、command処理失敗、terminal出力失敗のいずれでも終了時にterminal状態を復元します。

対話モードでCtrl-DまたはDeleteキーを押すと、カーソルのすぐ右の1文字を削除します。カーソル位置はそのままで、入力がある状態で行末にいる場合は何も起きません。入力が空の場合は、どちらのキーでも終了します。

対話モードの更新commandは、成功するたびにrepository transaction内で保存されます。その後にterminal出力が失敗しても追加保存は行わず、まだ送信していない入力だけを破棄します。raw mode初期化失敗でも追加保存は行いません。入力が空の状態でのCtrl-DまたはDeleteキー、標準入力の切断、標準入力の読込失敗では、repositoryを再読込してから保存を試みます。
スプレッドシートに貼る形式へ整形する場合は、以下のように使います。

```shell
schronu 尾 | ~/projects/sakabar/Schronu/shell/copy_for_spreadsheet.sh | pbcopy
```

`SCHRONU_CONFIG_PATH`を指定した場合、copy scriptも同じ環境変数を受け取り、`SCHRONU_BIN`(未指定なら`schronu`)の`--print-start-of-day`で開始境界を解決します。CLIがPATHにない場合は`SCHRONU_BIN`に実行fileのabsolute pathを指定してください。設定読込に失敗した場合はtask行もpaddingも出力しません。設定未指定時は追加のCLI実行を行わず06:00を使います。

`copy_for_spreadsheet.sh`は、設定した開始時刻(既定06:00)を論理日の境界として、入力内で新しい論理日へ移った最初のタスクのP列へ睡眠時間420分を算入します。設定した開始時刻より前のタスクは前の論理日として扱います。コピー対象の先頭行には算入しません。G列の見積もり分数は変更せず、P列の予定完了時刻の計算だけに420分を加えます。対象行のN列には`F`を設定するため、Spreadsheetから戻す際に`終`コマンドは生成されません。R列が`W`または`d`の行は、タスクの見積もりと睡眠時間のどちらもP列へ加算しません。

スプレッドシートから作業実績をコマンドへ戻す場合は、シートをコピーしてから以下のように使います。

```shell
~/projects/sakabar/Schronu/shell/generate_command_from_spreadsheet.sh
```

R列には、タスクの処理時期を変更するときに実行するコマンド、またはSpreadsheet上の表示制御に使う値を入力します。

- 空白: 通常どおりQ列の抽出対象を処理する
- `W`: `W` コマンドで延期する
- `d`: `d` コマンドで翌論理日以降の最初の空き時刻まで延期する
- `t`: Spreadsheet上の表示制御にのみ使い、コマンド生成では無視する(CLIの`TuckAway`短縮入力`t`とは別機能)

`W` または `d` が入力された行は、Q列が `TRUE` でなくても抽出されます。`t` を含むそれ以外の値はR列としては無視され、Q列が `TRUE` の場合だけ通常処理されます。同じタスクが複数行に分かれている場合、R列の `W` と `d` を混在させないでください。

完了対象の行では、P列に `2026/07/04 9:23:45` のような完了時刻、S列に `0:23:45` のような実作業時間を入れてください。生成される `終` コマンドにはP列の完了時刻が渡されます。

新規タスクを仮登録する場合は、B列を空欄のままJ列にタスク名を入力してください。Q列の抽出フラグに関係なく、`新 "<task名>"`、仮の説明、見積もり3分のコマンドが生成されます。J列の原文はtrimせず、double-quoted argv内のbackslashとdouble quoteをescapeするため、生成commandをinteractive CLIへ入力しても同じtask名になります。

generatorは、空でない各physical rowがA-Sの19列であることと、J列のtask名がCLIと同じvalidation契約を満たすことを全行について確認してからcommandを出力します。完全な空行とA-Sがすべて空の行は無視し、CRLFの行末だけを正規化します。列数不正はline番号付きで、J列にcontrol character、blank、optional sign付きASCII整数だけのtask名がある場合はline番号とJ列付きで拒否し、部分的なcommandをstdoutへ出しません。

SpreadsheetのA-S列は[spreadsheet_columns.tsv](spreadsheet_columns.tsv)を正本とします。A-J列はSchronuの`全`出力、K-S列はSpreadsheet上の補助列です。同じexport snapshotではA列`ind`とB列`task_id`の組が予定segmentを識別します。L/P列は相手シートの対応segmentだけへ、N/R列は編集元を含む両シートの同一task全segmentへ同期します。identity欠落、対応segmentなし、A+B重複では書き込まずToastで診断します。P列は完了時刻、Q列は抽出対象、S列は実作業時間です。

(例)

```
0001 ff0a6947-cefb-4401-917c-7766035c4aa3 ! ____-01:20 06/21(土)-18:40~19:20 0 40 01 維 夕食
0000 7942713f-f9c2-4a3a-b251-b3f384e3f820 ! ____-00:00 06/21(土)-18:00~18:40 0 40 01 維 夕方の料理
```

各列はスペース区切りです。内容は以下の通りです。

#### 通し番号

0000から始まる通し番号です。

#### タスクID

タスクを指し示す一意のUUIDです。

#### アイコン

タスクの状況を示すアイコンです。

* `!` : 着手予定のlogical date内が締切であり、タスクの完了予定時刻が締切以前である
* `v` : 締切のlogical dateにかかわらず、タスクの完了予定時刻が締切を過ぎている
* `A` : そのタスクを諦めないと、その日までの累積作業量が時間枠に収まらない
* `/` : すぐ着手できるタスクであり、かつ、今日着手する予定のタスク
* `-` : その他 (特徴なし)

#### 締切

締切と完了予定時刻が同じlogical dateにある場合は時間差を、異なるlogical dateにある場合は日付差を表示します。logical dateは設定した開始時刻に切り替わります。

* `____/__/__` : 締切なし
* `____-HH:MM` : 同じlogical date内で、完了予定時刻は締切のHH時間MM分前である
  * (例) `____-00:30` : 完了予定時刻は締切の30分前である
* `+HH:MM____` : 同じlogical date内で、完了予定時刻は締切をHH時間MM分超過している
  * (例) `+01:30____` : 完了予定時刻は締切を1時間30分超過している
* `+HH:MMASAP` : 締切が既に最終同期時刻より前であり、完了予定時刻は締切をHH時間MM分超過している
* `_____-001D`など : 完了予定のlogical dateは締切のlogical dateよりDDD日前である
  * (例) `_____-001D` : 完了予定のlogical dateは締切のlogical dateより1日前である
* `_____+001D`など : 完了予定のlogical dateは締切のlogical dateよりDDD日後である
  * (例) `_____+002D` : 完了予定のlogical dateは締切のlogical dateより2日後である

`DDD`は最低3桁で表示し、1000日以上の場合は桁数を増やします。締切と完了予定時刻が完全に一致する場合は`____-00:00`です。

#### 作業予定時刻

`MM/DD(a)-HH:MM~HH:MM`

(例) `06/21(土)-18:00~18:40` : 6月21日(土曜日)の18時から18時40分まで作業予定

作業予定時刻は、単に着手可能時刻の早い順には並びません。

各タスクには、`start_time`、`pending_until`、親子関係を考慮した「最速着手可能時刻」があります。タスク一覧では、この時刻を「それ以前には開始できない」という制約として扱います。

着手可能なタスクは通常、優先度が高いものから配置します。ただし、ある締切までに必要な残作業量に対して空き時間が尽きる時点では、その締切を守るために必要なタスクへ切り替えます。したがって、締切が近いという理由だけで重要な長期タスクが常に後回しになることはありません。同時に、締切を守るための時間も使い切る前に保護されます。

`約`または`appointment`で開始時刻を設定したタスクは`fixed_start: true`かつ`atomic: true`の予定となり、priorityや締切にかかわらず指定時刻から分割せずに実行します。`始`または`start`で開始時刻を設定し直すと`fixed_start`だけを解除してflexibleへ戻り、`atomic`は保持します。fixed予定同士が重なる場合は重複したまま表示し、その他のタスクはその予約時間を避けます。

ただし、自身に`repetition_interval_days`を持つ繰り返し親taskでは、`fixed_start`と`atomic`は次回子taskを生成するための既定値です。繰り返し親task自身はfixed予定にならず、新しく生成される子だけが親の値を継承します。繰り返し親の直接の子に`約`を使うと、その子と親の両方の`fixed_start`と`atomic`がtrueになり、次回以降の子も両属性を継承します。既存の他の子は変更しません。個別の子に対する`始`は親の値を変更しません。

`repetition_interval_days`を持つtaskは、各回のtaskを生成する繰り返し親taskです。繰り返し親task自身は子の有無、status、`pending_until`、日時にかかわらず予定候補にならず、未完了の各回のtaskだけを予定します。繰り返し親taskは予定依存の境界となり、それより上の通常祖先も予定候補になりません。通常祖先のdeadlineは従来どおり各回のtaskへ継承します。

繰り返し親taskのYAMLでは、次回taskの壁時計時刻を`repetition_start_time: "HH:MM:SS"`と`repetition_deadline_time: "HH:MM:SS"`で保存します。旧YAMLは`start_time`と`deadline_time`の時刻部分から自動移行し、`repetition_deadline_time`と旧`deadline_time`の両方を省略すると、翌暦日の`05:59:59`を使います。繰り返し親taskに通常のdeadlineは設定できません。

繰り返しの開始時刻と締切時刻は、sourceに保存した開始基準の対象論理日に割り当てます。保存基準が06:00の場合、`repetition_start_time: "01:00:00"`、`repetition_deadline_time: "05:00:00"`なら、9/21分は9/22の01:00に開始可能、05:00が締切です (`days_in_advance: 0`)。`days_in_advance`は開始日だけを前倒しします。完了後の次回生成と予定の予測はこの割り当てを共有します。保存済みの各回は読み込み時に元の日時を保持します。

`W`、MCPの`defer_routine_task`、Webの次周期延期は、繰返sourceに保存した開始基準で開始と締切の論理日を反復間隔ぶん進め、親のテンプレート時刻を適用します。移動後の開始時刻が空いていれば、その論理日の設定開始時刻から開始時刻までの最初の空きを`pending_until`へ保存します。例えば、固定予定が07:55まで続き、開始が08:00なら、`pending_until`は07:55、`start_time`は08:00です。開始が固定予定中なら、開始以降で`移動後の締切 - 見積時間 - 5分`までの最初の空きを保存します。日次終端後も候補に含め、開始から締切上限までに空きがなければ移動を見送ります。締切が迫ると実効statusは早めにTodoに戻る場合があります。

旧dataに`fixed_start`がない場合だけ、`deadline_time == start_time + estimated_work_seconds`と完全一致するタスクを従来の予定としてfixed扱いします。明示的な`fixed_start: false`は推定で上書きしません。

選択規則、slackの定義、fixed・atomic・依存関係の扱いは[予定配置policyの設計](docs/design/scheduling_policy.md)を参照してください。

親タスクは、子タスクが実際に割り当てられた作業予定時刻で完了した後にのみ配置されます。つまり、子タスクが他のタスクとの衝突回避によって後ろにずれた場合、親タスクもその子タスクの実際の完了予定時刻以降にずれます。

長いタスクは、fixed予定の開始、別taskがreleaseされて実際に選択が切り替わる時刻、またはslackが0になる時刻で再選択するため、表示上の複数セグメントに分かれる場合があります。現在taskに勝たない候補の着手可能時刻は分割境界にならず、60分ごとに分割する規則もありません。分割された各セグメントの合計時間は元タスクの残作業時間と一致し、fixed予約や実際に保護が必要になった締切taskを押し出しません。原則として、分割後の前半または後半のどちらかが15分以下になる分割は避け、次の十分な空き時間で再評価します。ただし、slack guardで保護するtaskがその境界で着手可能になる場合は、締切容量を失わないために境界までの短いsegmentを残します。

#### タスクの深さ

* 深さ0 : すぐに着手できる
* 深さ1 : 深さ0のタスクが終わったら着手できる
* 深さ(N+1) : 深さNのタスクが終わったら着手できる

#### 見積もり

そのタスクの推定所要時間 (分)

#### 累計時間 (hour)

タスクリストの先頭から見て、そのタスクまでは多くとも何時間あれば終わるか

#### カテゴリ

プロジェクトカテゴリを表す1文字です。

* `獲` : 金銭獲得
* `維` : 生活維持
* `回` : 体調回復
* `資` : 自己投資
* `消` : 消費
* `_` : 未分類

#### タスク名

そのタスクの内容を表す文字列。

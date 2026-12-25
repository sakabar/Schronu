# MCP設定の共通仕様

CLIとMCPは共通のSchronu設定loaderを使います。同じstorage、設定、時刻で対応する操作を実行した場合、設定による計算結果の差を生じさせません。余差累調整では、CLIの`詰`とMCPの`fill_leeway`が共通の計画処理を呼びます。

## 設定の選択と更新

`SCHRONU_STORAGE_DIR`と`SCHRONU_CONFIG_PATH`はMCP起動環境へ明示します。特にGUI起動ではshellのexportが継承されるとは限りません。privateな絶対pathはローカルの起動設定にだけ記載します。

Schronu設定は起動時に検証し、各`tools/call`で同じpathから再読込します。未指定時はCLIと同じ既定値を使います。設定YAML内で指定した相対busy pathは設定ファイル基準、未指定の既定busy pathは作業directory基準です。内容の編集に再起動は不要ですが、環境変数の変更には再起動が必要です。

1操作では1回読み込んだSchronu設定を使います。busyを必要とする操作では、その設定が選んだbusyファイルを1回読み、同じ結果で試算・反映します。読込失敗時に古い設定や空の設定へ戻しません。

Schronu設定の再読込失敗は全toolで`configuration_error`(`field: SCHRONU_CONFIG_PATH`)を返します。busyファイルの欠落・不正・読取失敗は関連toolで同じcode(`field: busy_time_slots_yaml_path`)を返します。どちらも保存せず、修復後は同じprocessで再試行できます。busyを使わない操作はbusyファイルを読みません。

## 全設定の適用範囲

| 設定 | MCPへの適用 |
| --- | --- |
| `busy_time_slots_yaml_path` | 日付延期、次周期延期、繰り返し完了、余差累調整の毎週定期の行動不能時間です。 |
| `start_of_day_time` | 日付範囲、一覧、日付延期、日次容量の現在の論理日境界です。省略時06:00です。繰返の発生基準はsourceに保存した値を使います。 |
| `end_of_day_offset_minutes` | 日付延期、繰り返し完了、余差累調整の日次容量に使います。開始から0時間超・24時間以下となる組み合わせだけを受理します。 |
| `obsidian_vault_name` | CLIのObsidian検索用です。対応するMCP操作はありません。 |
| `calendar_blank_line_weekday` | CLIの暦表示用です。MCPはstructured dataを返します。 |
| `extrude_skip_weekdays` | CLIの`押`用です。対応するMCP操作はありません。 |
| `default_deadline_time` | CLIの締切時刻省略用です。MCPの締切指定は完全なRFC 3339日時です。 |

## 全toolの対応

| tool | 設定適用 |
| --- | --- |
| `get_focus` | CLI固有の表示設定を直接使う機能はありません。 |
| `get_task` | 同上です。 |
| `list_tasks` | 同上です。 |
| `get_schedule` | CLIと共通のschedule生成と設定した日付境界を使います。繰返の発生日時はsourceの保存基準で生成します。busy容量を入力する契約はありません。 |
| `create_task` | CLI固有の表示・省略入力設定に対応する機能はありません。 |
| `breakdown_task` | 同上です。 |
| `update_task` | 締切を完全日時で指定し、省略時刻を補いません。 |
| `defer_task` | 日付指定時だけbusy設定と日次終端を使います。完全日時指定時はbusy設定を使いません。 |
| `defer_routine_task` | 次周期の最初の空きをbusy設定で決めます。日次終端による制限はCLIの対応操作と同様にありません。 |
| `complete_task` | 繰り返し回を生成するときbusy設定と日次終端を使います。通常の完了にはbusy設定を使いません。 |
| `fill_leeway` | busy設定、開始境界、日次終端で余差累を計算します。承認時も最新設定で再計算します。 |

## 試算の承認と互換性

`fill_leeway`は移動内容と計算に効く設定を承認確認へ含めます。busyの実効時間、開始境界または日次終端が変わった場合は、移動内容が同じでも再承認が必要です。名前・コメント・順序や重複枠の表現だけの違いは、実効時間が同じなら承認を失効させません。時間経過による余差累の変化自体を照合しない既存契約は維持します。

旧版で成功していた「既定busyファイル欠落」はエラーになります。旧版の`plan_id`は再利用せず、更新後に試算し直してください。

## 回帰検証

`tests/mcp_stdio/configuration.rs`で同一process内の再読込・失敗・修復・設定変更後の再承認を検証します。全11toolでSchronu設定エラー時に保存しないこと、busyを使う4toolの失敗経路を確認します。

`tests/mcp_stdio.rs`のCLI/MCP比較は、同じtask identityと日時のfixtureに対して移動・親保留・日次余差累の表示を比較し、反映後の保存内容も照合します。非既定の日次終端、busy時間、相対busy path、異なる作業directoryを含めます。余差累の比較対象を未来日に置き、process間の実行時差を判定へ混入させません。

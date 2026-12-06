# MCP `defer_routine_task` 設計

## 1. Summary

- 目的: 通常延期の`defer_task`に加えて、CLIの`W`と同じ次周期延期をMCPに提供する。
- 方針: raw CRUD ではなく、既存 CLI の意味論を保持した高レベル操作を公開する。
- 契約: `task_id` を受けて対象 task が「ルーチン延期可能」であれば次周期へずらす。

## 2. Public API / Interface changes

- MCP Tool 名: `defer_routine_task`
- 入力: `task_id`: `uuid`。必須で、unknown fieldを拒否する。
- 成功レスポンス: `{"task_id": "<uuid>"}`
- 失敗:
  - `task_not_found`
  - 対象条件を満たさない場合は`task_id`の`invalid_input`、次周期に空きがない場合は`busy_time_slot`の`invalid_input`を返す。
  - 明示した固定予定を読み込めない場合は設定エラーを返す。
  - 既存 MCP と同様の `repository_save_failed` / `repository_state_uncertain`
- `tools/list` と契約 fixture を更新
- 対象条件はtask自身のdeadline、直接の親、親自身の`repetition_interval_days`とする。祖先から継承せず、leaf制約は追加しない。

## 3. 実装方針

- `src/application/task_use_case.rs`
  - `defer_routine_task_at_first_available`をMCPとCLIの`W`から呼ぶ。
  - エラー:
    - 取得失敗: `TaskNotFound`
    - `deadline_time` 未設定: `InvalidInput`
    - 親なし: `InvalidInput`
    - `repetition_interval_days` 未設定: `InvalidInput`
  - 開始と締切の論理日を反復間隔ぶん進め、親のテンプレート時刻を適用する。
  - 移動後の開始から`移動後の締切 - 見積時間 - 5分`までで空きを確認する。開始が空いていれば、その論理日の06:00から開始までで、毎週の固定予定を除いた最初の空きを使う。開始が固定予定中なら、開始以降で期限上限までの最初の空きを使う。日次終端後も候補に含める。
  - 全日時を計算してからmutationする。日時範囲外、曖昧・存在しないlocal日時、task tree errorは`ApplicationError`の情報を保持して伝播する。
  - 対象 task:
    - `orig_status`を`Pending`にし、移動後の開始・締切と、空き時刻の`pending_until`を保存する。`pending_until`が開始より前なら、開始時刻が着手の下限となる。締切は既存のルールで子孫へ伝播する。
    - 開始から期限上限までに空きがない場合は変更しない。締切優先による実効ステータスの早期`Todo`復帰は維持する。

- `src/adapter/mcp/input.rs`
  - `DeferRoutineTaskInput { task_id: UuidValue }` を追加
- `src/adapter/mcp/registry.rs`
  - ツール定義を追加
- `src/adapter/mcp/handler.rs`
  - dispatch 追加
  - `call_defer_routine_task` を追加
  - 成功時レスポンスに `task_id` を返却
  - `tool_call_succeeded_with_mutation` に `defer_routine_task` を追加

- CLI 側 `W` との一貫性:
  - `execute_defer_routine` は application use case 呼び出しへ集約する。
  - focus未設定・対象なし・非ルーチン時のno-opと、成功時のfocus解除はCLI adapterで維持する。

## 4. テスト設計

- `src/application/task_use_case_tests.rs`
  - 成功:
    - 親 `deadline_time` あり・なしの両ケース
  - 失敗:
    - 非ルーチン条件(親なし/締切なし/反復間隔なし)で`InvalidInput`
    - 日時範囲外とdeadline伝播失敗でtask snapshotとmutation revisionを維持
- `src/adapter/mcp/input_tests.rs`
  - スキーマ検証: required、型、UUID、unknown field
- `src/adapter/mcp/protocol_contract_tests.rs`
  - `tools/list` と `defer_routine_task` の名前・properties・required の一致
- `src/adapter/mcp/tool_contract_tests.rs`
  - 成功1件(保存1回、deadline/start/status更新、`pending_until`に空き時刻を保存)
  - schema違反、不正UUID、未知ID、対象不成立(save 0)
  - 保存失敗(`repository_save_failed` + uncertain)
- `tests/mcp_stdio.rs`
  - 10 toolを実filesystem repositoryで実行
  - 専用testでprocess再起動後のdeadline/start/status永続化を検証
- `tests/fixtures/mcp/tools-list.json`
  - ツール定義を追加
- `README.md`
  - MCP tool 一覧に `defer_routine_task` を追記

## 5. 前提

- `focused` の概念は MCP では扱わず、`task_id` を明示指定する。
- ルール成立しない場合は MCP 側で明示 error を返却する。
- 次周期延期の入力は`task_id`のみとする。

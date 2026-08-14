# Auralia v0.4.4 Editor 機能実装計画

Status: **Implementation Plan / Planning Only**  
作成日: **2026-08-12**  
対象: **AuraliaEditor / Auralia Studio v0.4.4**  
この版の変更範囲: **計画書の作成のみ。コード、fixture、生成物には手を加えない。**

---

## 0. 結論

現状の AuraliaEditor は、実プロジェクトを読む部分と Bank build の一部を除き、多くの画面が固定値、プロセス内だけの状態変更、またはイベント処理のない操作要素で構成されている。外観上は操作可能でも、`*.aur`、`.aem.json`、`Auralia.toml`、Preview Runtime、生成 `.abank` のいずれにも作用しない機能が多い。

本計画では、画面を横に作り足す方法を採らない。次の縦方向の経路が最後まで成立した単位だけを「実装済み」とする。

```text
Project source
  -> lossless parse / semantic index
  -> typed query model
  -> GUI preview
  -> semantic transaction
  -> validation / Work Unit preflight / P4
  -> atomic source commit
  -> compiler / linker
  -> long-lived Preview Runtime または .abank
  -> telemetry / diagnostics / GUI feedback
  -> Editor 再起動後も同じ結果
```

最優先事項は、見かけと機能の不一致をなくすことである。

- 有効表示する操作には、必ず実データに対する query または command を持たせる。
- 未実装機能は有効に見せず、`Disabled`、理由、参照仕様、予定 milestone を表示する。
- production path で固定 profiler 値、固定 Bank サイズ、固定 MIDI note、架空 resource、テスト用 plugin fallback を使わない。
- screenshot が撮れること、button を click できること、Svelte state が変わることだけでは完成としない。
- 永続編集はすべて同じ Semantic Transaction 経路を通し、Editor 独自の正本データベースを作らない。

---

## 1. 目的と完成の定義

### 1.1 目的

1. GUI から Auralia authoring project を実際に作成・変更・検証・build・試聴できるようにする。
2. CLI、Editor、automation が同じ compiler、semantic edit、Runtime のサービスを使うようにする。
3. Content、Mixer、Controls、MIDI、Spatial、Banks、Profiler の表示を実 project / Runtime データへ接続する。
4. GUI 操作が source、Preview Runtime、Bank artifact のどこへ作用したかを利用者が確認できるようにする。
5. エラー、競合、P4 checkout 失敗、missing asset、plugin fault を隠さず、復旧可能な状態で示す。

### 1.2 本計画で使う状態分類

| 状態 | 定義 |
|---|---|
| `REAL` | 実 project / compiler / Runtime に接続され、永続化または session effect、再読込、失敗処理、自動試験まで完了している |
| `PARTIAL` | 経路の一部だけが実装されている。release UI では完成表示しない |
| `STUB` | 固定値、無処理、メモリ内だけの疑似動作。production UI では有効表示しない |
| `FUTURE` | v0.4.4 対象外。無効状態、理由、参照仕様を明示する |

`PARTIAL` と `STUB` は開発管理上の分類であり、利用者に動作可能と誤認させてはならない。

### 1.3 GUI 機能の共通 Definition of Done

有効化する各操作は、最低限、次を満たす。

1. 実 project または明示された session state から初期値を取得する。
2. 操作対象を安定した ResourceId / AuthoringId で特定する。
3. 永続操作は `command_id`、`expected_project_revision`、expected file hashes を持つ。
4. Preview 時点では disk と project revision を変更しない。
5. Apply 前に差分、diagnostics、全 affected Work Units、P4/writeability 結果を表示する。
6. Apply は全対象を atomic commit し、部分成功を残さない。
7. source のコメント、未知 field、format、AuthoringId を不要に変更しない。
8. commit 後に再 parse、再 index、再 validate し、GUI を同じ semantic snapshot から更新する。
9. Editor を閉じて再度開いても同じ値になる。
10. Undo/Redo が disk と semantic state の両方を復元する。
11. 外部変更時は無言で上書きせず、structured conflict と差分を返し、編集中 draft を保持する。
12. Preview/Runtime に関係する操作は、実際の音、transport、meter、voice decision、DSP state の変化で確認できる。
13. loading、empty、error、conflict、offline、no-audio の各状態を持つ。
14. stable `data-testid`、ARIA role/name、keyboard 経路を持つ。
15. unit / integration / E2E の少なくとも該当する層で結果を検証する。

---

## 2. 仕様基準と優先順位

実装判断は次の順で行う。v0.4.4 delta は v0.4.3 の変更対象を明示的に override し、変更されていない領域では v0.4.3 normative を適用する。回答文書は delta の未確定事項を確定する。informative 文書はこれらを補助する。

1. [Auralia_v0_4_4_Project_Editor_Bank_Update.md](Auralia_v0_4_4_Project_Editor_Bank_Update.md) の明示的な delta
2. [Auralia_v0_4_4_Editor_WebCLAP_暫定仕様への回答.md](Auralia_v0_4_4_Editor_WebCLAP_暫定仕様への回答.md) およびそこから分離された次の仕様
   - [WebClap1_Wasm32_ABI_Appendix.md](WebClap1_Wasm32_ABI_Appendix.md)
   - [schemas/webclap-plugin-v1.schema.json](schemas/webclap-plugin-v1.schema.json)
   - [AEM1_Wire_Spec.md](AEM1_Wire_Spec.md)
   - [editor-automation-openapi.yaml](editor-automation-openapi.yaml)
3. `Auralia Specification v0.4.3 Review Integrated` の、delta で変更されていない normative 38–55、58–65、67–79 と schemas
4. informative UI / architecture / priority documents
   - `spec/informative/34_auralia_studio_v04_ui.md`
   - `spec/informative/37_v04_implementation_priority.md`

特に次の normative contract を implementation requirement と test case に対応付ける。

| 領域 | 主な仕様 |
|---|---|
| Semantic edit / Work Unit / P4 | normative 61、75 |
| Debug / property breakdown / voice decision | normative 70 |
| 共通 query language | normative 71 |
| Symbols / diagnostics / capture | normative 72 |
| Session / audition / tabs / shortcuts | normative 73 |
| Live connection / tuning | normative 74 |
| Media import / cook / missing asset | normative 76 |
| Interactive music / MIDI | normative 77、AEM1 Wire Spec |
| Localization / LSP / migration | normative 78 |
| Mixer / media contract | normative 60 |
| Bank / build / project boundary | normative 62、v0.4.4 delta |
| WebCLAP bundle / ABI / UI bridge | WebCLAP schema、ABI appendix、v0.4.4 回答 |

[Auralia_v0_4_4_Editor_WebCLAP_Spec_Gaps.md](Auralia_v0_4_4_Editor_WebCLAP_Spec_Gaps.md) の「回答反映済み」は、仕様判断が確定したことを示すだけであり、実装済みの証拠には使わない。

---

## 3. 現状監査

監査対象は 2026-08-12 時点の `src/editor_host.rs`、`src/editor.rs`、`src/semantic.rs`、`src/lsp.rs`、`src/midi.rs`、`src/runtime`、`editor/ui`、`editor/ui/e2e` である。

### 3.1 監査結果の要約

- `App.svelte` の button template 64 件中、イベント処理あり 22 件、明示的 disabled 2 件、有効表示のまま処理なし 40 件。
- Host の実 API は bootstrap、transaction、build、WebSocket/session、plugin asset serving に限られる。
- project discovery、source/media/plugin 探索、起動時 diagnostics、WebCLAP bundle validation、Bank build には再利用可能な実装がある。
- GUI transaction は `src/semantic.rs` の実 Semantic Transaction を呼ばず、`EditorSnapshot` のプロセス内コピーだけを変更している。
- Inspector property、MIDI、transport、audition、theme、undo/redo は source や Runtime に反映されない。
- project に plugin がない場合、`tests/fixtures/webclap` の plugin を自動表示する production fallback がある。
- MIDI note、Profiler、Bank サイズ、effective breakdown、Event graph、Mixer、Spatial、Why Included などに固定値がある。
- Build は実処理だが HTTP request 内で完了まで待ち、profile/target/bank の UI 選択を使わず、詳細 progress/cancel/diff/error を提供しない。
- WebCLAP fixture UI は CBOR `ArrayBuffer` bridge を使うが、Editor は JSON object/string だけを処理し、Host から iframe への初期 parameter snapshot も送らない。そのため UI は `Waiting for host` のままである。
- E2E は主に DOM の存在、click、screenshot を確認し、source byte、再起動後の永続性、非ゼロ audio、Bank 内容、WebCLAP DSP 変化を検証していない。

代表的なコード根拠は次の通りである。行番号は本計画作成時点のものとする。

- fixture plugin fallback: `src/editor_host.rs:245-255`。
- 固定 MIDI/property/profiler snapshot: `src/editor_host.rs:472-519`。
- memory snapshot transaction/undo: `src/editor_host.rs:609-643`、`861-951`。
- blocking/default-only build path: `src/editor_host.rs:660-735`。
- reusable Semantic Transaction: `src/semantic.rs:15-69`、`305-407`。ただし現状の `base_revision` は prepare で実検査されず、Host からも未接続。
- fixed/no-op frontend areas: `editor/ui/src/App.svelte:395-725`、`:763-770`、`:886-934`。
- WebCLAP fixture CBOR bridge: `tests/fixtures/webclap/z-audio-bitcrusher.wclap/ui/zui.js:17-97`。Editor JSON bridge: `editor/ui/src/lib/webclapBridge.ts:38-69`。
- appearance-oriented E2E: `editor/ui/e2e/editor.e2e.mjs:34-82`。

### 3.2 現状機能マトリクス

| 領域 | 現状 | 問題 | 必要な状態 |
|---|---|---|---|
| Project open / initial index | `PARTIAL` | 初回 discovery は実装済みだが file watcher と commit 後 reindex がない | 外部変更検知、revision 更新、incremental reindex、conflict 通知 |
| Resource Tree | `PARTIAL` | source/media のファイル列挙で、semantic resource tree ではない | Program/LSP index 由来の typed resource tree と stable ID |
| Resource selection | `PARTIAL` | snapshot selection だけ | details、references、source span、editor tab と連動 |
| Inspector | `STUB/PARTIAL` | 5 property の固定 schema。SetProperty は snapshot map だけを更新 | registry 由来 descriptor、local/inherited/effective/runtime、atomic edit |
| Property Matrix | `STUB` | 固定 4 行。cell を読まず、Inspector draft を送信 | query result、virtual rows、batch preview/commit、copy/paste、Work Unit mapping |
| Undo / Redo | `STUB` | memory snapshot だけ | inverse semantic transaction または before blob journal による disk 復元 |
| Diagnostics | `PARTIAL` | 起動時 LSP diagnostics のみ | commit/build/runtime/plugin/file watcher の structured diagnostics を統合 |
| Event Structure | `STUB` | 固定 node/wire、操作無処理 | real Event/Playable model、tree/list editor、typed node operations |
| Waveform | `STUB` | 固定 waveform/loop/sample rate | decoded media data、non-destructive trim/loop/fade/source replace、preview |
| References | `STUB` | 空または固定 | semantic index由来のinbound/outbound graphと、`.asym`由来のRuntime ResourceId source解決/jump |
| Mixer | `STUB` | 固定 bus、meter、DSP、snapshot | real bus graph、send/insert/fader、session solo/mute/bypass、Runtime meter |
| Controls / States / Switches | `STUB` | 共通の固定 7 行 | type-specific CRUD、reference impact、preview bindings |
| Categories / Snapshots | `STUB` | typed semantics なし | modifier rows、stack、effective stage breakdown |
| Localization | `STUB` | type-specific data なし | language Work Unit、matrix、fallback、diagnostics |
| Timeline / MIDI | `PARTIAL` | quantize/transpose/delete が memory note に作用 | `.aem.json` canonical persistence、全 v0.4.4 MIDI operations、instrument audition |
| Spatial | `STUB` | 固定 scene/curve/input | emitter/listener/attenuation edit、distance scrub、actual spatial preview |
| Banks | `PARTIAL` | Build だけ実処理。表示値は固定 | named/all Bank、exports/default/closure、artifact readback、diff、size |
| Why Included | `STUB` | 固定 path | compiler closure edge 由来の説明可能な inclusion path |
| Build | `PARTIAL` | blocking、固定 profile/default Bank、詳細 error なし | async job、profile/target/banks、progress/cancel/artifacts/diagnostics |
| Transport / Audition | `STUB` | snapshot bool/string だけ | long-lived Runtime、actual render、clock、loop/seek/A-B/context |
| Profiler / Meter | `STUB` | 固定値または起動時値 | Runtime ring buffer 由来、stale/offline 表示、voice decision |
| WebCLAP catalog | `PARTIAL` | validation は実在するが fixture fallback が混入 | project roots だけを表示し、empty/error/import state を正しく扱う |
| WebCLAP UI / parameters | `STUB` | CBOR 不一致、初期 snapshot なし、Runtime instance なし | secure handshake、same preview instance、parameter/state persistence |
| P4 | `STUB/PARTIAL` | availability probe のみ | status、全 affected file preview、checkout、partial failure handling |
| Live Tuning | `STUB` | 表示のみ | protocol state machine、temporary override、commit/discard/clear |
| Search / Query | `STUB/PARTIAL` | plugin filter のみ | normative query language を Content/References/Profiler/Bank で共有 |
| Session restoration | `STUB` | automation token 以外なし | versioned `.auralia/session/editor.json`、tabs/pins/layout/selection/theme |
| Command palette / shortcuts | `PARTIAL` | 少数 command の click のみ | keyboard navigation、complete command registry、rebind/conflict UI |

### 3.3 再利用する既存基盤

次は捨てずに共通 service として接続・拡張する。

- `EditorProject::open/check/build` の project discovery と compiler 呼出し。
- `src/semantic.rs` の hash conflict、lossless edit、prepare、multi-file atomic commit/rollback。
- `src/lsp.rs` の definition、references、rename transaction、diagnostics。
- `src/property.rs` の static/effective property resolution。
- `src/midi.rs` の `.aem.json` canonical model と AEM1 encode/decode。
- `src/webclap.rs` の bundle validation と project plugin roots。
- `src/webclap_runtime.rs` と `src/runtime` の WASM DSP、transport、live tuning、snapshot、voice decision、render。
- `src/toolchain.rs` と compiler の Bank build、closure、size report、artifact validation。
- loopback host、automation authentication、CSP、safe plugin asset serving。

---

## 4. 実装原則

### 4.1 Capability truthfulness

全 UI action を registry 化し、次の情報を持たせる。

```text
action_id
label
capability
enabled
disabled_reason
spec_reference
backend_command_or_query
session_or_persistent
required_selection_kind
required_connection_state
```

実装されていない handler を持つ button、dummy link、編集不能な `contenteditable` を production DOM に出さない。開発用 demo data が必要な場合は `--demo-fixtures` のような明示的な opt-in に隔離し、通常起動や automation acceptance test では禁止する。

CI に次の監査を追加する。

- enabled action に action ID と command/query contract があること。
- `STUB` action が production capability manifest に入らないこと。
- production bundle に既知の固定 meter/Bank/MIDI fixture 値が入らないこと。
- FUTURE action は disabled reason と spec reference を持つこと。

### 4.2 一つの正本

永続 authoring state の正本は次だけとする。

```text
Auralia.toml
Cargo.toml（必要な project）
*.aur
*.aem.json
media/plugin source files
```

`.auralia/session` は selection、tabs、pins、layout、theme、filter、audition context、session-only solo/mute/bypass/live tuning などの local state に限定する。EditorSnapshot、Svelte store、Preview Runtime override を authoring source の正本にしない。

### 4.3 一つの mutation 経路

永続 mutation は、Inspector、Matrix、MIDI、WebCLAP UI、Mixer、P4、automation の入口に関係なく同じ transaction coordinator を通す。

```text
GUI gesture
  -> typed command
  -> lower to semantic/sidecar operations
  -> preview patch
  -> parse + schema + reference + compiler validation
  -> affected Work Units / expected hashes
  -> P4 or writeability preflight
  -> explicit Apply
  -> atomic commit
  -> reindex + ProjectRevision
  -> Preview generation update
  -> WebSocket result
```

drag、連続 knob、Matrix paste も、一回の logical gesture を一つの undo unit とする。drag 中は coalesced live preview、pointer-up で一つの preview operation を確定し、Escape/cancel で preview clear とする。

永続化 mode は一意にする。通常の authoring editor では pointer-up は一つの `TransactionPreview` を確定するだけで disk へ書かず、利用者が affected Work Units と diagnostics を確認して `Apply` した時に一回 commit する。明示的に `Immediate Apply` mode を将来導入する場合だけ pointer-up commit を許し、既定値、表示、Undo policy を別仕様として定義する。v0.4.4 の既定は Preview -> Apply とする。

### 4.4 実測値だけを表示する

- Meter は rendered buffer 由来の peak と 300 ms RMS を表示する。
- CPU は render callback の測定定義を明示し、更新が止まった場合は `stale` とする。
- Voice count と physical/virtual/killed reason は Runtime debug API 由来とする。
- Bank size、hash、exports、dependency count は生成 artifact/report を再読込して表示する。
- Why Included は compiler closure の edge trace を表示する。
- connection、P4、audio device、build 状態は service state machine 由来とする。

### 4.5 Loopback Host の security boundary

loopback bind だけを認証とみなさない。通常 Tauri 起動でも window ごとの短命 session secret を発行し、mutation、build、preview、P4、WebSocket を保護する。automation bearer とは別 credential とし、次を必須とする。

- strict `Host` / `Origin` 検証と、許可された Editor window/plugin origin の allowlist。
- mutation request の session secret、`command_id`、revision、body size、rate、concurrency 検査。
- WebSocket の first-message authentication、sequence、expiry、reconnect 処理。
- plugin iframe credential と Editor API credential の分離。
- arbitrary filesystem path、shell、external network interface を API に公開しない。
- native file dialog は one-shot opaque file grant を発行し、Host が canonical path、grant lifetime、size/typeを検査してproject内stagingへcopy/importする。browser modeでは利用不可理由を返す。
- VS Code 等の外部Editor起動は allowlisted executable と固定形式のpath/line/column引数だけを受ける専用commandにし、汎用shellを作らない。
- Host は loopback 以外へ bind せず、終了時に credential/session file を無効化する。

---

## 5. 完成アーキテクチャ

### 5.1 依存構造

```text
Project discovery / source watcher
              |
              v
Lossless source documents + Semantic graph + Schema/Property registry
              |
       +------+-------------------+
       |                          |
       v                          v
Typed query/read models     Semantic Transaction Coordinator
       |                          |
       |                    validate / P4 / atomic commit / undo
       |                          |
       +-------------+------------+
                     v
             Compiler / Linker service
                 |             |
                 v             v
          Preview generation   .abank + build report + .asym
                 |             |
                 v             v
       Long-lived Runtime      Bank Inspector / Why Included
                 |
                 v
      audio / meter / voice / fault / transport telemetry
                 |
                 v
          Typed HTTP + WebSocket API
                 |
                 v
      Svelte stores -> dedicated functional editors
```

### 5.2 Rust Host の分割

現在の単一 `src/editor_host.rs` を、責務ごとの module へ段階的に分ける。

| module | 責務 |
|---|---|
| `editor_host/api` | versioned DTO、routing、structured errors、auth、idempotency |
| `editor_host/project_model` | source documents、compiled Program、resource/reference/property index、revision |
| `editor_host/watcher` | source/media/plugin 外部変更、debounce、reindex、conflict event |
| `editor_host/transactions` | preview/validate/preflight/commit/undo/redo、command lowering |
| `editor_host/build_jobs` | async build queue、progress、cancel、artifact/report/diff |
| `editor_host/preview` | Runtime mount、generation swap、transport、audio/no-audio pump、audition context |
| `editor_host/telemetry` | meter、CPU、voice decision、fault、transport event aggregation |
| `editor_host/p4` | status、fstat、checkout、partial result、fallback writeability |
| `editor_host/session` | versioned atomic session persistence |
| `editor_host/plugin_ui` | origin/CSP/assets、CBOR bridge、parameter/state revisions |

Host が保持する authoritative read state は概ね次とする。

```text
ProjectModel {
  authoring_revision,
  asset_catalog_revision,
  build_input_revision,
  source_documents,
  current_authoring_model,
  current_compile_status,
  last_good_compile_output,
  mounted_preview_generation,
  last_successful_build,
  diagnostics,
  resource_index,
  reference_index,
  property_registry,
  media_catalog,
  plugin_catalog,
  bank_graph,
  build_generations
}
```

`EditorSnapshot` は ProjectModel と Preview/Session state から生成する read model であり、直接 mutation する object にはしない。

`current_authoring_model` は diagnostics を含む invalid state も保持する。compiler error や外部 editor の一時的な不正 source で tree を空にせず、`last_good_compile_output` と `mounted_preview_generation` を維持して `stale` と表示する。last successful build も別 revision とし、invalid current source を成功 artifact と混同しない。

### 5.3 Frontend の分割

monolithic `App.svelte` から次へ分離する。

- application shell、route/workspace registry、capability registry。
- project、selection、transactions、build、preview、telemetry、session の stores。
- Content、Property Matrix、Mixer、Controls、Timeline/MIDI、Spatial、Banks、Profiler の dedicated components。
- 共通 Inspector、Reference Drawer、Source View、Diagnostics View。
- typed command dispatcher。component が fetch や revision 処理を個別実装しない。
- optimistic draft と committed state を分離し、conflict 後も draft を保持する。

Rust DTO から TypeScript 型と runtime schema を生成する。現在の手書き mirror は廃止し、CI で生成差分を検査する。

### 5.4 Browser mode と Tauri mode

両 mode とも同じ実 Host URL へ接続する。browser mode のために成功を返す mock backend は作らない。audio device、外部 editor、native dialog など利用不能な capability は、Host が `available=false` と理由を返し、UI が明示的に disabled にする。

---

## 6. 共通サービス契約

### 6.1 Query/read model

最低限、次の read model を実装する。

- `ProjectSummary` / `ProjectRevision` / capabilities。
- typed `ResourceTree` と paged/filterable resource list。
- `ResourceDetails`、source span、diagnostics、references。
- `PropertyDescriptor`、raw local value、inherited value、effective value、origin、editability。
- full effective breakdown: StaticBase、LiveTuning、Binding、Instance、Category、Snapshot、Spatial、Bus、Effective。
- Event/Playable structure、Mixer graph、Control/State/Switch/Category/Snapshot/Localization models。
- Media metadata、decoded waveform overview、missing/cook state。
- MIDI document、tracks、notes、CC、pitch bend、sustain、loop、routing。
- Spatial listener/emitter/attenuation model。
- Bank definition、build artifact、exports/default、closure trace、size/hash/diff。
- Preview transport、audition context、active voice/plugin state。
- Profiler frame、per-bus meter、voice decision、fault state。

### 6.2 Transaction request/preview/result

```text
TransactionRequest {
  command_id,
  expected_project_revision,
  expected_file_hashes,
  operations[],
  reason,
  author
}

TransactionPreview {
  normalized_operations,
  source_diffs,
  affected_work_units,
  diagnostics,
  reference_impact,
  p4_preflight,
  preview_revision
}

TransactionResult {
  status,
  project_revision,
  committed_hashes,
  diagnostics,
  undo_id,
  preview_generation
}
```

operations は Set/UnsetProperty、Set/UnsetFolderDefault、Display Rename、Symbol Rename、Create/Delete/Move、reference edit、reorder、subtree edit、sidecar edit を typed operation として持つ。`ReplaceRange` は内部 fallback に限定し、GUI が source offset を直接組み立てない。

Preview の full validation には compiler/LSP/media/plugin resolver が disk だけを読む現状を変更する必要がある。`SourceProvider` / VFS overlay を compiler、parser、LSP、manifest、media metadata、plugin resolver に注入し、未commitの patched documents を一貫して読む。実装リスクが高い場合は安全な隔離 shadow workspace を同じ interface の provider として使う。実 project file を一時書換えして Preview validation してはならない。

### 6.3 Commit lifecycle

1. `command_id` の reuse/hash を検査する。
2. project revision と全 expected file hashes を検査する。
3. operations を正規化し、対象 ResourceId を再解決する。
4. lossless source patch と sidecar patch を memory 上に生成する。
5. parse、schema、symbol、reference、property、compiler validation を行う。
6. affected Work Unit 一覧と diff を返す。
7. Apply 時に P4 checkout confirmation または writeability check を行う。
8. WAL/transaction manifest、temporary files、backup、fsync boundary を使って全 file を論理 atomic commit する。
9. 失敗時は rollback し、部分変更を残さない。
10. project を再 index し、新 revision を発行する。
11. inverse transaction/before blob を undo journal に保存する。
12. Preview generation を compile/hot-swap し、結果 event を配信する。

起動時に未完了 WAL と stale temporary/backup を検出し、transaction phase に応じて roll-forward または rollback する。process kill/power loss を fault injection し、部分的な multi-file authoring state を利用者へ見せない。

revision は用途別に分ける。

- `AuthoringRevision`: `*.aur`、`.aem.json`、Auralia.toml と authoring metadata。
- `AssetCatalogRevision`: media source と plugin bundleの content hash/catalog。
- `BuildInputRevision`: Authoring/Asset revisionに加え、buildに影響する Cargo.toml/Cargo.lock、extension source/toolchain inputs。
- `PreviewGeneration`: last-good compileをmountしたRuntime generation。

各 transaction/job は必要な revision/hash を明示し、外部 WAV/WASM/Cargo 変更が同 revision のまま出力だけを変える状態を作らない。`.auralia/session` はこれらから除外する。

### 6.4 Undo/Redo

- 一つの logical gesture / Matrix paste / multi-file rename を一つの undo entry とする。
- disk byte と semantic state の両方を復元する。
- undo 前にも current hashes を検査し、外部変更があれば conflict とする。
- journal は crash-safe、versioned、project-scoped とする。
- retention と上限は Decision Log で固定し、無制限に memory へ蓄積しない。

### 6.5 Async jobs と WebSocket

Build、media cook/import、large reference query は job とする。create は即座に job ID を返し、query/cancel を別 API にする。

WebSocket event は少なくとも次を typed event として配信する。

```text
project_changed
external_change_detected
diagnostics_changed
transaction_previewed / committed / conflicted
build_stage / build_diagnostic / build_completed
transport_changed / position
meter_frame / profiler_frame / voice_decision
plugin_state / plugin_fault
audio_device_state
live_connection_state
p4_state
session_changed
```

Frontend store は raw event を Console に追加するだけでなく、該当 state へ適用する。sequence gap や reconnect 後は snapshot resync を行う。

### 6.6 API surface

実装時に OpenAPI/JSON schema と生成 TypeScript を更新する。想定 surface は次の通り。

| 種別 | API |
|---|---|
| bootstrap | project、capability、session、revision、connection summary |
| resources | tree/list/details/source/references/query |
| properties | descriptors/effective breakdown/matrix/query presets |
| transactions | preview/commit/undo/redo/conflict resolution |
| media | import preview/import/replace/cook/waveform/missing repair |
| MIDI | document/routing、transaction による batch edit |
| mixer/spatial/typed resources | typed query、共通 transaction |
| preview | load/audition/play/pause/stop/seek/loop/context/live override/reset fault |
| builds | create/list/get/cancel/artifacts/report/diff |
| banks | definitions/closure/why-included/size/artifact inspection |
| plugins | catalog/manifest/parameters/state/UI session/fault |
| profiler | frames/voice decisions/captures/source resolution |
| P4 | availability/status/preflight/checkout result |
| session | tabs/pins/layout/theme/shortcuts/selection |

---

## 7. 実装 milestone

各 milestone は前段の exit criteria を満たしてから次へ進む。画面だけを先行して完成扱いにしない。

### M0 — Truth Audit と capability gate（P0）

依存: なし。

実施内容:

- 全 interactive element と `data-testid` の inventory を生成する。
- action ごとに `REAL/PARTIAL/STUB/FUTURE`、data source、command/query、persistence、Runtime effect、test を記録する traceability table を作る。
- fixture plugin 自動 fallback、固定 MIDI、固定 profiler、固定 Bank size、固定 effective breakdown を production path から除く計画を適用する。
- 未接続 control は disabled + reason + spec reference に切り替える。
- loading/empty/error/offline/FUTURE の共通 presentation を作る。
- fresh project、empty plugin catalog、missing media を最初の test fixture として固定する。
- frontend toolchain/lockfile を再現可能にし、現在壊れている test setup を含め lint/check/unit/component/E2E baseline を green にする。

Exit criteria:

- enabled だが handler/contract のない action が 0 件。
- production 起動で project に存在しない resource/plugin/metric を表示しない。
- 以降の milestone で機能を有効化するための capability gate が存在する。

### M1 — ProjectModel と real read model（P0）

依存: M0。

実施内容:

- project discovery を Auralia.toml、source roots、media roots、plugin roots、必要に応じた Cargo metadata へ統合する。
- 起動引数なしの start screen、Create/Open/Close/Recent、invalid/migration-required/read-only project、未保存 draft を持つ project 切替を実装する。
- lossless source document、compiled Program、LSP/symbol/reference/property index を ProjectModel にまとめる。
- source file 名ではなく semantic type と ResourceId による tree/list/details を作る。
- file watcher を実装し、外部変更、rename、delete、plugin/media 更新で revision/reindex を行う。
- source span、references、diagnostics、property descriptors、Bank definitions を typed query で返す。
- Rust -> TypeScript DTO generation と schema validation を導入する。
- `.auralia/session/editor.json` の versioned atomic load/save を導入する。
- Preview/Draft の Cancel/Revert、selection/tab/project 切替・window close 時の保護、crash 後の draft recovery/discard policy を実装する。

Exit criteria:

- fresh project と既存 project の tree/details/source/references が実 source と一致する。
- source を外部 editor で変えると GUI が更新され、未保存 draft がある場合は conflict state になる。
- Editor 再起動後に selection、tabs、theme、layout が復元されるが authoring state と混同されない。
- Create/Open/Close/Recent、invalid/read-only/migration-required、draft付き切替が GUI/API/E2E で安全に動作する。

### M2 — Durable Semantic Transaction kernel（P0）

依存: M1。

実施内容:

- Host command を `src/semantic.rs` の prepare/commit へ接続する。
- Create/Delete/Move、reference/reorder/subtree、sidecar edit を typed operation として追加する。
- Inspector、Matrix、MIDI、Mixer など複数入口で共通の preview/commit coordinator を使う。
- touched hash、expected revision、idempotency、full compile validation、P4/writeability preflight を実処理にする。
- P4 の最小 status/preflight/checkout service をこの段階で実装し、P4なし/read-only fallbackを persistent commit gate にする。
- multi-file atomic commit、rollback、disk Undo/Redo journal を完成させる。
- project ごとの single-writer scheduler と一意な temporary/backup path を使い、同時 transaction と sidecar/config write を安全に直列化する。
- Display Rename と Symbol Rename を分離し、後者は全参照を同一 transaction で更新する。
- diagnostics を object、Matrix cell、Console、Source View に同じ code/span で投影する。

Exit criteria（M5/M6 実装前は StaticBase/Binding/Instance/Category/Snapshot 等の利用可能 stage を実値で返し、未利用 dynamic stage は `unavailable` と理由を返す。M6 完了時に full breakdown gate を再評価する）:

- property 一件の vertical slice が Preview -> diff -> Work Units -> Apply -> disk -> reopen -> Undo/Redo まで通る。
- comment、format、unknown field、AuthoringId が保持される。
- stale revision/hash は structured 409 を返し、部分書込みがなく、GUI draft が残る。
- Matrix paste または multi-property edit が一つの command/revision/undo entry になる。

### M3 — Content / Inspector / Property Matrix（P0）

依存: M2。

実施内容:

- Event/Playable/Node の typed tree/list editor を作り、Graph は同じ model の optional view とする。
- node create/delete/move/reorder/reference edit を semantic operation に接続する。
- Inspector を local/inherited/effective/runtime と property registry に接続する。
- Folder defaults、明示的 Promote、reference impact preview を実装する。
- Property Matrix に direct local override、absolute/relative edit、`~` unset、fill/paste、preset、keyboard-only navigation を実装する。
- 10k rows を virtualize し、selection と Work Unit/P4 badge を対応付ける。
- References drawer、source jump、query filter を実装する。

Exit criteria:

- Content の create/edit/rename/move/delete/reference が source へ正しく保存され、再 build できる。
- Inspector、Matrix、Tree、Reference、Source が同一 revision の値を表示する。
- 利用可能な property effective stage が実値で説明され、未実装 stage を固定値で補わない。
- 10k row Matrix の操作、paste、undo、external conflict が性能目標内で通る。

### M-W0 — WebCLAP bundle / ABI foundation（P0、M4より前）

依存: M1。

実施内容:

- project roots、directory/archive schema、path/size/link、duplicate ID、UI declaration、WASM export を canonical validator で検査する。
- `WebClapLegacy0` と `WebClap1` ABI discriminator、normalized manifest、all-file/bundle SHA-256 を read/build model に入れる。
- project に plugin がない場合は正しい empty catalog を返し、test fixture fallback を使わない。
- 代表3 fixture（Synth/EQ/Drums）の manifest/hash/export/UI consistency と malicious bundle negative test を行う。

Exit criteria:

- M4 の compiler/linker が未検証 bundle を Bank へ含めず、ABI discriminator と normalized manifest を artifact/report で検証できる。
- configured roots、duplicate/error/empty state が Editor query と CLI で一致する。

### M4 — Async Build / Bank Inspector（P0）

依存: M1、M-W0。永続 Bank 定義編集には M2/M3。MIDI/Mixer/music authoringが未実装の間も既存sourceをcompiler closureとして正しく読む。

実施内容:

- UI の target/profile/bank selection を build request へ渡す。
- named Bank、一括 build、implicit default compatibility を CLI と同じ service で実装する。
- build create を即時 job 化し、stage progress、diagnostics、cancel、artifact paths を配信する。
- 同期compiler/media cook/linkへstage event sinkとcancellation tokenを伝播し、安全点で中断する。atomic publish直前にもcancel fenceを検査し、last-good artifactを維持する。
- Actions、Plugin state、Parameter/State/Switch、Category、Snapshot、Attenuation、Presentation、Localization、External Bank ResourceId、MIDI/music、media、plugin、shared Mixer contribution の全tableについてclosure edge、reachability、prune/remap、explicit includeを実装する。
- compiler closure reason を `ClosureEdge { from, to, kind, source_span }` のtraceとして保持する。
- `.abank` と size/report を build 後に再 parse/validate し、Inspector に表示する。
- exports、default、全table closure、hash、byte size を実データ表示する。
- Why Included、Build diff、source jump、failed/cancelled/partial artifact cleanup を実装する。
- Presentation metadata、SELF_PLAYABLE Player（title/author/artwork、default-entry parameter widgets、export selection、volume、seek/loop）を artifact/runtime data に接続する。
- Bank Inspector に Patchable/Not Patchable と、その理由・dependency path を表示する。
- Bank definitionのexports/default/explicit include/dependency CRUDをSemantic Transactionへ接続し、build viewer止まりにしない。
- source spansからSymbolRecordを生成して`.asym`をatomic出力・readbackする。reference graphは`.asym`ではなくsemantic indexから得る。
- `implementation_id`、`implementation_version`、`temporary_spec_version`、ABI discriminator、bundle/source payload versionをBank metadataへ保存・検証する。

Exit criteria:

- UI で選んだ target/profile/bank と artifact manifest/path が一致する。
- Bank Inspector の合計 size が artifact/report と一致し、Why Included の全 item に実 closure path がある。
- SELF_PLAYABLE Player と Presentation metadata が実 Bank/default entry を使い、Patchability 判定が compiler/link report と一致する。
- compiler error の code/span/message が Build、Console、Source に一致して出る。
- cancel/失敗時に成功表示や有効な release artifact を残さない。

### M5 — Long-lived Preview Runtime / Audition（P0）

依存: M4。source hot-swap には M2。

実施内容:

- Host が Runtime、mounted preview generation、transport handles、audio output thread を所有する。
- Windows default audio device と `--no-audio` の明示 state/offline render pump を実装する。
- play/pause/stop/seek/loop、selected Event/Playable/default Bank、sequential audition を実動作にする。
- Isolated/Game-Accurate、A/B saved context、Parameter/State/Switch/Snapshot/locale/listener/scope を Runtime request に反映する。
- source commit 後に preview generation を compile し、安全な generation swap/hot reload を行う。
- authoring commit と temporary Live Tuning override を明確に分離する。
- position、per-bus peak/RMS、render CPU、xrun、voice decisions、fault を WebSocket 配信する。
- render block 終端で bounded/lock-free に publish する `RuntimeTelemetryFrame` を追加し、audio callback が GUI lock や network I/O を待たないようにする。

Exit criteria:

- 既知 event を audition して非ゼロ audio buffer、期待 duration、transport position を検証できる。
- pause/seek/loop/A-B/context 差が Runtime output または state で確認できる。
- meter/profiler は synthetic timer や固定値を使わず、known signal/voice load に追従する。
- audio device lost、no-audio、plugin fault、stale telemetry を GUI が区別する。

### M6 — Mixer / Controls / Categories / Snapshots（P0/P1）

依存: M2、M5。

実施内容:

- Runtime-owned bus graph と authoring mixer graph を同じ ResourceId で結ぶ。
- bus/aux create/delete/reorder、fader、send、pre/post、builtin DSP、DSP graph を実装する。WebCLAP chain slotはM8のruntime/parameter service完了後に同じMixer modelへ追加する。
- solo/mute/bypass は session-only、persistent defaults は semantic transaction として区別する。
- Controls、States、Switches、Categories、Snapshots を type-specific editor にする。
- Snapshot modifier row、stack order、effective stage contribution を表示・編集する。
- meter、clip、builtin fault/bypass/latency を実 Runtime state から表示する。WebCLAP固有fault/latencyはM8 gateで追加する。

Exit criteria:

- fader/send/builtin DSP parameter の preview で音と meter が変わり、Apply 後 source/reopen で保持される。WebCLAP insertの同一条件はM8で満たす。
- solo/mute/bypass は project source を汚さず session restore policy に従う。
- Control/State/Switch/Category/Snapshot の CRUD と reference impact が build/runtime まで通る。
- StaticBase/LiveTuning/Binding/Instance/Category/Snapshot/Spatial/Bus/Effective の full breakdown が実 Runtime/authoring data で説明される。

### M7 — Media / Waveform / Timeline / MIDI（P1）

依存: M2、M4、M5。

実施内容:

- media import preview、hash、duplicate detection、random group offer、cook stages/cache hit を実装する。
- missing media の locate/replace/repair、preview silence warning、release build error を実装する。
- Waveform は実 decoded overview を表示し、v0.4.4 範囲の source replacement、trim/loop/fade、preview gain/pitch、marker metadata を編集する。
- Timeline に audio/MIDI/action clip と transport synchronization を実装する。
- MIDI は PPQ=960、half-open range、canonical `.aem.json` を正本とする。
- `.aur` MIDI declaration parser/resolver、sidecar loadとunknown-field保持、GUI noteとNoteOn/Off pair/note_id変換、Program/IR EventStream table、Bank AEM1 payload/closure、Runtime sample-offset deliveryの全経路を実装する。
- note add/delete/move/resize、velocity、channel、CC、pitch bend、CC64 sustain、quantize、transpose、Humanize、loop を batch transaction 化する。
- instrument routing と actual audition、AEM1 exact 40-byte record build を接続する。builtin instrument で先に M7 exit を満たし、WebCLAP instrument の同一試験は M8 exit で追加する。

Exit criteria:

- 全 MIDI gesture が一 transaction/undo entry で canonical JSON に保存される。
- reopen、AEM1 roundtrip、same-tick ordering、Bank build、instrument render が一致する。
- media replace/loop/fade が Preview と Bank へ反映され、元 PCM を破壊しない。
- missing/duplicate/cook failure が明示され、release build policy と一致する。

### M8 — WebCLAP Runtime / UI end-to-end（P1。bundle/ABI foundation は M-W0）

依存: M4、M5。M6とは循環させず、WebCLAP runtime/parameter serviceを先に完成してからM6のWebCLAP insert capabilityを有効化する。

実施内容:

- project の configured plugin roots だけを catalog に出し、fixture fallback を廃止する。
- directory/archive schema、path、size、symlink、duplicate ID、UI、WASM export、ABI discriminator を検証する。
- 保持するlegacy fixtureは `WebClapLegacy0`、canonical `clap_entry() -> i32` は `WebClap1` として明示する。
- WebClapInstance の parameters/ranges/state/latency/fault/reset を Preview service に公開する。
- opaque stateは最大4 MiBとし、plugin ID/version/ABI/state SHAを保存する。major mismatchは拒否し、manifestで宣言されたcompatibilityだけを許可する。
- UI bridge を fixture 互換 CBOR `ArrayBuffer` と versioned native envelope の両方で正規化する。
- iframe `ready` 後に Host -> iframe parameter snapshot を送り、origin/source/lifetime/revision/rate/size を検査する。
- Host -> iframe の initialize/state/parameter_changed/transport と、iframe -> Host の ready/set/begin_gesture/end_gesture を version/revision 付きで定義する。
- UI drag は同一 Preview plugin instance へ coalesced update し、明示 Apply で一 semantic transaction にする。
- Bank には reachable WASM と normalized manifest だけを入れ、Editor UI asset を含めない。

Exit criteria:

- iframe が `ready -> parameter snapshot -> UI edit -> Host readback` を完走し、`Waiting for host` が消える。
- Synth note-on/off non-zero、EQ parameter difference、Drums note routing、state roundtrip、fault -> bypass/silence -> reset が通る。
- UI parameter change が同じ Preview instance の DSP output を変え、Apply/reopen/Bank build まで保持される。
- origin/CSP/rate/size/revision/security negative tests が通る。

### M9 — Spatial / Profiler / P4 / Live（P1）

依存: M2、M5。P4 preflight/checkout の最小実装は M2 の persistent commit gate として先行し、本 milestone で panel、changelist status、recovery を完成させる。

実施内容:

- listener/emitter、position、distance、cone、Gain と optional LPF/HPF/Spread/ReverbSend/PriorityOffset attenuation curves、distance scrub、3D audition、channel-bed spatial preview を実装する。
- Voice Decision、effective property、physical/virtual/killed reason、plugin fault、capture/frame/source jump を debug API へ接続する。
- P4 status/preflight/checkout と、P4 なしの writeability fallback を実装する。
- Apply 前に全対象 Work Unit を表示し、partial checkout failure では source commit しない。
- Live connection state machine、handshake/capabilities/namespace、temporary tuning、commit/discard/disconnect clear を実装する。
- Automation bearer、Live transport、将来 MCP の token/transport を共有しない。

Exit criteria:

- emitter/listener/curve edit が actual spatial output と source に反映される。
- voice decision と profiler data を known load に対して検証でき、source/Why Included へ辿れる。
- P4 あり/なし/read-only/他 user/partial checkout failure を自動試験する。
- Live override は source を変えず、commit 時だけ Semantic Transaction となり、disconnect で policy 通り clear される。

### M10 — Production workflow / UX / release hardening（P1/P2）

依存: M0–M9、M-W0、M-AUTO。

実施内容:

- normative query language を Content、References、Profiler、Bank で共有する。
- Localization matrix、interactive music segment/transition/stinger を対象 capability に応じて完成させる。
- command palette、keyboard navigation、rebindable shortcuts/conflict UI、tab pin、session restore を完成させる。
- Source View、VS Code/Codex 外部 workflow、Copy project context を限定された capability で接続する。
- `.asym` JSONL と `.acapture` exact wire roundtrip、truncated capture recovery、frame/source resolution を完成させる。
- LSP completion、hover、go-to-definition、references、Rename、AuthoringId Code Actions と、`auralia migrate`、mixed-version read-only flow を GUI へ接続する。
- built-in AI provider/API/MCP server は追加せず、外部 workflow の実 action だけを表示する。
- dark/light、100/125/150% DPI、主要 viewport、screen reader、keyboard-only を検証する。
- Browser と Tauri/WebView2 で同じ functional scenario を実行する。

Exit criteria:

- release gate 12章をすべて満たす。
- Core/Production Extension として UI 上 claim する全機能に requirement/test/evidence がある。
- screenshot だけでなく source、artifact、audio、Runtime telemetry を含む evidence bundle が生成される。

### M-AUTO — Editor Automation conformance（M0/M1から並行するP0）

依存: 共通 query/transaction/build/preview services。Live protocol と将来 MCP には依存しない。

実施内容:

- `--automation` の時だけ automation bearer を発行し、`automation.json` に URL、PID、ISO-8601 expiry を安全な権限で保存し、終了時に削除/無効化する。
- HTTP Bearer、WebSocket first-message auth、command idempotency/reuse、revision conflict を OpenAPI と一致させる。
- 8 MiB request、16 concurrent、10k transaction ops、1 concurrent build、120 requests/s の limit を contract test する。
- expiry、stale PID、abnormal termination、session file permission、token redaction、reconnect を検証する。
- Browser/Tauri scenario が同じ public service を使い、automation-only interface が通常UIやplugin iframeへ漏れないことを検証する。

Exit criteria:

- [editor-automation-openapi.yaml](editor-automation-openapi.yaml) の全 operation/error/security contract test が通る。
- bearer なし、expired token、別session、cross-origin、WS auth bypass、command-id reuse が規定どおり拒否される。
- lifecycle test 後に有効 credential/session file が残らない。

---

## 8. Studio 領域別の必要機能と受入証跡

| GUI 領域 | 実装する query/data | 実装する action | 完成証跡 |
|---|---|---|---|
| Project lifecycle | project validity/version/recent/read-only/draft state | Create/Open/Close/Switch/Migrate/Recover | real generated/opened project、safe switch/recovery |
| Top Transport / SELF_PLAYABLE Player | Preview state、Presentation、exports/default、parameter widgets、position/loop/audio device | export select、parameter、volume、play/pause/stop/seek/loop | real default-entry audio、metadata、clock、WS state |
| Target/Profile/Build | compiler targets、profiles、Bank definitions、jobs | target/profile/bank 選択、build/cancel | artifact path/manifest/hash 一致 |
| Live/P4 | connection state、capabilities、file status | connect、tune、commit/discard、checkout | protocol/P4 integration tests |
| Global Search | common query result、diagnostics | search、filter、open result | normative query conformance |
| Navigation | typed resource counts/tree | select/create/move/delete/open | source/index/reopen consistency |
| Content | Event/Playable/node graph/tree | typed CRUD、reference、reorder | source diff、compile、audition |
| Waveform | decoded samples/overview、metadata | replace、trim、loop、fade、preview gain/pitch、markers | non-destructive metadata + preview |
| Property Matrix | descriptor/local/effective/origin/WU | edit/unset/fill/paste/promote | one atomic txn、10k keyboard test |
| Mixer | bus/send/insert/DSP/runtime meter | graph CRUD、fader/send/DSP、session controls | source + audible/meter change |
| Controls/States/Switches | typed declarations、uses | CRUD、rename、value edit | references + Runtime behavior |
| Categories/Snapshots | modifier rows、stack/effective stages | CRUD、reorder、apply | effective breakdown + audition |
| Localization | language Work Units/fallback/diagnostics | edit/import/validate | language build/audition |
| Timeline/MIDI | clips、notes、events、routing | full v0.4.4 edits（Humanize含む） | canonical sidecar/AEM1/render |
| Spatial | listener/emitter/cone/全 attenuation curve/runtime distance | position/curve/scrub/3D audition | spatial render + persistence |
| Banks | definitions/Presentation/artifact/report/closure/patchability | CRUD、exports/default、build/diff/SELF_PLAYABLE | parsed artifact/Why/size/player |
| Inspector | details/properties/effective/runtime/refs/source | preview/apply/unset/rename/jump | transaction/reopen/conflict |
| Profiler | real callback/meter/voice/fault frames | filter/capture/open source/reset | known-load telemetry assertions |
| Build panel | live job stages/diagnostics/artifacts | cancel/retry/open/diff | async job tests |
| Console | structured compiler/runtime/P4/plugin events | filter/copy/jump | same code/span across views |
| Source | actual source text/span/read revision | jump/open external editor | selected resource/span一致 |
| AI panel | external workflow capability | copy context/open VS Code/Codex | actual command result、no fake AI |
| Bank Size | artifact section sizes/hash | select/diff/open inclusion | byte sum/artifact readback |
| LSP/Migration | symbols/versions/completion/hover/references | go-to/rename/code action/migrate | protocol tests、mixed-version safety |
| Capture/Symbol | `.asym`/`.acapture`/frame/source data | capture/open/recover/jump | exact roundtrip、truncation recovery |

---

## 9. Test と evidence 計画

### 9.1 Rust unit / property tests

- VFS/SourceProvider overlayが未commit source、manifest、media/plugin metadataを一貫して読み、real diskを変更しないこと。
- SemanticOperation の全 variant、lossless rewrite、comment/unknown field preservation。
- revision/hash/idempotency/conflict、multi-file rollback、undo journal recovery。
- process kill/power-loss injection後のWAL roll-forward/rollback、stale temp/backup recovery。
- property effective resolution と Matrix absolute/relative/unset/promotion。
- MIDI canonical JSON、AEM1 encode/decode、range、same-tick ordering。
- Bank closure reason、size total、artifact validation。
- all-table Bank closure/prune/remap、Presentation/Patchability、migration metadata、`.asym` emission/readback。
- WebCLAP schema/path/archive/ABI、fuel/memory/range/fault/reset。
- WebCLAP state identity/version/ABI/hash、4 MiB limit、major mismatch/declared compatibility。
- session schema migration と corruption recovery。

### 9.2 Host integration tests

temp project を使い、API request 前後の file bytes、hash、ProjectRevision、compiled Program を検査する。

- project open / external edit / reindex / conflict。
- preview は disk 不変、Apply は revision が一回だけ増加。
- property、rename、create/delete/move、multi-file reference edit、undo/redo。
- P4 available/unavailable/read-only/partial checkout failure。
- async build progress/cancel/error/artifact/report/diff。
- Preview render、transport、meter、voice decision、audio device/no-audio。
- plugin UI revision/state と same Runtime instance。

### 9.3 Frontend tests

- generated API schema と store reducer。
- capability/disabled reason と action registry completeness。
- draft/committed/preview/conflict state separation。
- keyboard-only Matrix、clipboard、command palette、shortcut conflict。
- loading/empty/error/conflict/offline/missing/plugin-fault/no-audio states。
- accessibility name/role/focus order。
- WebCLAP CBOR/native bridge、origin/source/revision/rate limit。
- cross-origin loopback request、missing/expired session secret、WebSocket auth bypass の negative test。

### 9.4 Audio / Runtime assertions

視覚表示ではなく buffer と telemetry を検証する。

- known event の non-zero output、duration、channel layout。
- gain/pitch/spatial/DSP parameter 前後の signal difference。
- synth note-on/off、drum routing、effect bypass、fault silence/reset。
- peak/RMS と known input の許容差。
- voice budget に対する physical/virtual/killed decision。
- render path allocation、fuel、memory、finite output、xrun reporting。

### 9.5 Browser/Tauri E2E canonical scenario

同一 scenario を frontend browser mode と実 `AuraliaEditor.exe` で行う。

1. fresh `cargo create-auralia` project を開く。
2. Content resource を作成・選択する。
3. Inspector property を Preview し、disk/revision 不変を確認する。
4. affected Work Units と diff を確認して Apply する。
5. source byte と revision が一回だけ変わることを確認する。
6. Property Matrix で複数 cell を一 transaction で変更する。
7. MIDI note を add/move/resize、velocity/CC/loop edit する。
8. WebCLAP Synth UI の handshake 後に parameter を変更する。
9. audition し、非ゼロ audio、transport、meter、voice decision を確認する。
10. target/profile/Bank を選択して build する。
11. artifact を parse し、exports/default/plugin/MIDI/size/hash を確認する。
12. Why Included、source jump、Profiler を確認する。
13. GUI の Undo/Redo を実行し、source bytes、revision、compiled result、audition output が戻ることを確認する。
14. Editor を終了・再起動し、authoring edit と session state をそれぞれ確認する。
15. 外部 source 変更を加え、409 conflict と draft preservation を確認する。
16. fetch/WS/audio device/plugin/build failure を起こし、Retry/Resync/Reset/Cancel 後に draft を失わず正常復帰する。
17. Create/Open/Close/Recent、read-only/invalid/migration-required、draft付き project 切替を確認する。
18. dark/light、主要 workspace、empty/error/offline state の screenshot を取得・比較する。

E2E は failed fetch、WebSocket sequence gap、console error、unhandled rejection、残留 error banner、build failure を test failure とする。positional selector ではなく stable `data-testid` と ARIA name を使う。

さらに、release で enabled にする各 workspace について、最低一つは `create/edit -> preview -> apply -> reopen -> Runtimeまたはbuildへの反映` を通す E2E を持つ。Mixer、typed resource editors、Localization、Media、Spatial、P4、Live、Source/external workflow を canonical scenario の表示確認だけで代用しない。

### 9.6 Performance / stability

仕様に数値がない項目は normative と呼ばず、計測後に provisional budget を Decision Log で承認する。

- 10k-row Property Matrix scroll/edit/paste。
- large project initial index と incremental reindex。
- build中の GUI responsiveness と cancel latency。
- preview startup、hot-swap interruption、meter event backpressure。
- long session の job/event/undo cache upper bound。
- 100/125/150% DPI と複数 viewport。

### 9.7 Evidence bundle

各 milestone の CI artifact に次を残す。

- requirement -> test -> code の traceability report。
- source before/after diff と committed hashes。
- diagnostics JSON、build job log、Bank manifest/report/hash。
- deterministic offline preview audio hash または signal metrics。
- WebCLAP handshake/parameter/state/fault trace。
- Browser/Tauri E2E log と screenshots。
- accessibility report と action registry audit。

---

## 10. WebCLAP 固有の完了条件

1. plugin catalog は project の `[plugins].roots` と明示 import だけを使用する。
2. `.wclap` directory と `.wclap.tar.gz` の canonical validation を行う。
3. path traversal、absolute/drive path、symlink/hardlink、case collision、size/file count を拒否する。
4. `WebClapLegacy0` と `WebClap1` を Bank metadata で区別する。
5. Host は manifest parameter descriptor、range/default、state、latency、fault を GUI へ返す。
6. iframe は別 loopback origin、`allow-scripts` のみ、限定 CSP/resource serving を使う。
7. `event.source`、origin、session lifetime、message size/rate、revision を検査する。
8. fixture が使う CBOR `ArrayBuffer` の `ready/set/params` と native versioned envelope を互換 layer で扱う。
9. `ready` 受信後、同一 Preview instance の parameter snapshot を送る。
10. UI edit は Preview instance に即時反映し、authoring commit は明示操作として区別する。
11. one drag = one semantic commit/undo entry とする。
12. state blob の保存先と authored parameter default/binding の選択を UI で明示する。
13. Bank には reachable WASM と normalized manifest だけを含め、HTML/CSS/JS を含めない。
14. 代表3 fixtureのmanifest/hash/export/UIを検査し、Synth/EQ/Drumsの実DSP testを行う。

---

## 11. Decision Log と仕様確認事項

次は実装前または該当 milestone 開始前に決定し、必要なら Spec Gaps 文書へ追記する。暫定案は実装を進めるためのものだが、normative 値として扱わない。

| ID | 論点 | 暫定方針 | 決定期限 |
|---|---|---|---|
| D-01 | Cargo.toml の必須性 | v0.4.4 canonical project は delta に従い Cargo.toml と Auralia.toml の両方を要求する。Auralia.toml-only legacy project を read-only compatibility で開く案は未承認の仕様拡張であり、承認までは実装/claimしない | M1 前 |
| D-02 | 製品名 | UI/CLI/docs で `AuraliaEditor` と `Auralia Studio` の関係を一つに固定 | M0 前 |
| D-03 | source production grammar | Folder/Work Unit、typed resource、Timeline metadata、Bank include の writer fixture/appendix を先に追加し、独自構文を先行させない | M2/M3 前 |
| D-04 | ProjectRevision 範囲 | `.aur`、`.aem.json`、Auralia.toml、plugin authoring source は含む。session は除外 | M2 前 |
| D-05 | continuous drag | pointerdown で base revision、drag中 coalesced preview、pointerupで一つの preview operationを確定、Applyで一回commit、Escapeでclear | M2 前 |
| D-06 | P4 confirmation | Preview 後の Apply で全 file を提示し、明示 confirmation 後に checkout | M2 前 |
| D-07 | audio backend | Windows default device を完成環境とし、device lost と `--no-audio` offline pump を明示 | M5 前 |
| D-08 | session schema | version、migration、削除/移動 ResourceId の復元 policy を定義 | M1 前 |
| D-09 | legacy WebCLAP UI | canonical strict が default。compatibility は bundle 単位の明示 warning/capability | M8 前 |
| D-10 | plugin UI 永続先 | preview-only、authored parameter default/binding、opaque preset state を別 command として選択 | M8 前 |
| D-11 | Localization/music release scope | enabled 表示するなら完了させ、延期する場合は capability disabled。曖昧な partial 表示は禁止 | M0/M10 |
| D-12 | performance budget | 実 project 計測から暫定 budget を設定し、根拠と環境を記録 | 各 milestone |
| D-13 | build cancel / partial output | cancel 後の temp/partial artifact cleanup と last-good artifact policy を固定 | M4 前 |
| D-14 | undo retention | crash-safe journal の件数/容量/保持期間と cleanup を固定 | M2 前 |
| D-15 | browser parity | browser も実 Host に接続。native capability 不可なら mock success ではなく reason 付き skip/disabled | M0 前 |
| D-16 | P4でのfile lifecycle | v0.4.4の自動連携は`fstat/edit`まで。新規/削除/移動sourceや`.aem.json`/mediaは操作前にuntracked/pending-delete警告を出し、`p4 add/delete/move`を実装範囲へ加えるまでは自動実行しない | M2/M7 前 |

次は回答文書で既に確定済みのため、未確定扱いに戻さず直接 test へ落とす。

- canonical `WebClap1` の `clap_entry() -> i32`。
- plugin.json schema、path/size/archive limits、named plugin roots。
- Bank default は explicit export に含めること、dependency closure 規則。
- AEM1 の 40-byte record layout。
- automation bearer、WebSocket first-message auth、idempotency、rate/size limits。
- P4 partial checkout を自動 revert しないこと。

---

## 12. Release gate

以下の gate を一つでも満たさない build は「機能実装完了」としない。

### G0 — Truthfulness

- enabled だが無処理の control が 0 件。
- production path の架空 resource、fixture fallback、固定 Runtime/Bank metric が 0 件。
- FUTURE は disabled reason と spec reference を持つ。

### G1 — Durable authoring

- 全 persistent action が Semantic Transaction を通る。
- Preview/diff/Work Unit/P4/atomic commit/reopen/Undo/Redo/conflict の共通試験が通る。
- comment、format、unknown field、AuthoringId を保持する。
- Create/Open/Close/Recent、read-only/invalid/migration-required、draft cancel/recovery/safe project switch が通る。

### G2 — Real build and Bank evidence

- 選択 target/profile/bank で実 `.abank` を生成する。
- artifact を再 parse し、exports/default/closure/size/hash を GUI と照合する。
- Why Included と Build diff が実 compiler report 由来である。
- Presentation/SELF_PLAYABLE Player と Patchable/Not Patchable の理由・dependency path が実 artifact/report と一致する。

### G3 — Real preview and telemetry

- play/pause/stop/seek/loop/audition が long-lived Runtime を操作する。
- actual audio buffer、meter、voice decision、CPU/fault telemetry を試験する。
- stale/no-audio/device lost/offline を成功状態と混同しない。
- cone、Gain/LPF/HPF/Spread/ReverbSend/PriorityOffset curve、distance scrub、3D audition を実 spatial render で検証する。

### G4 — WebCLAP end-to-end

- 代表3 fixture validation と Synth/EQ/Drums DSP test が通る。
- UI handshake、snapshot、edit、Host readback、DSP difference、persistence が通る。
- CSP/origin/rate/size/revision negative test が通る。

### G5 — Studio workflows

- Content、Inspector、Matrix、Mixer、typed editors、MIDI、Spatial、Banks、Profiler の enabled action に source/Runtime/artifact evidence がある。
- P4、Live、session、source jump、query、shortcuts が capability claim と一致する。
- enabled にした各 workspace に最低一つの create/edit/apply/reopen/Runtime-or-build E2E がある。
- `.asym`/`.acapture`、LSP completion/hover/go-to/references/Rename/Code Actions、migration/mixed-version flow が claim と一致する。

### G6 — Automation conformance

- `--automation` 限定 lifecycle、session file権限/expiry/PID/終了時無効化が通る。
- OpenAPI の HTTP Bearer、WS first-auth、idempotency、revision、size/concurrency/ops/build/rate limit が通る。
- automation、通常Editor、plugin iframe、Live、将来MCPのcredential/transportが分離されている。

### G7 — Regression and conformance

- Rust、runtime-only、frontend unit/component、Browser E2E、Tauri E2E、security、accessibility が通る。
- normative use cases 65 の Footstep、Gunfire、Music、Standalone、P4/AI conflict、hot reload、WASM fault 等を requirement/test matrix に trace する。
- console error、failed request、unhandled rejection、残留 error state が 0 件。
- failure後のRetry/Resync/Reset/Cancelでdraftを保持して正常復帰する。

### G8 — Visual quality

- dark/light、100/125/150% DPI、主要 viewport、loading/empty/error/conflict/offline を screenshot diff で確認する。
- clipping、overlap、unreadable contrast、missing focus、iframe overflow を修正する。
- **G8 の screenshot 合格だけでは、G0–G7 の代わりにならない。**

---

## 13. v0.4.4 の FUTURE 境界

次は今回の実装対象外とし、UI に残す場合は disabled、理由、target version または参照仕様を表示する。

- Rooms / Portals、geometry propagation、diffraction、reflection。
- destructive PCM edit: cut/join/normalize/denoise/reverse/sample paint。
- full DAW automation lane、advanced notation、groove editing。
- built-in AI provider/API、MCP server。
- direct object-audio output。
- native plugin ABI standard。
- Bank signature algorithm。
- automatic plugin delay compensation。
- 2D Blend Space。
- dynamic sentence/phrase assembly。
- custom channel layouts。

Spatial Core の emitter/listener/cone、Gain/LPF/HPF/Spread/ReverbSend/PriorityOffset attenuation curves、distance scrub、3D audition、channel-bed は FUTURE ではなく、本計画の実装対象である。AI panel は外部 VS Code/Codex workflow の実 action と将来拡張状態だけを扱い、Editor automation や Live protocol と権限・transport を共有しない。

---

## 14. 主なリスクと対策

| リスク | 影響 | 対策 |
|---|---|---|
| UI を先行して再び stub が増える | 見かけと機能が再乖離 | M0 capability gate、vertical slice、enabled action CI audit |
| lossless writer と grammar が不足 | source を壊す、comment 消失 | grammar fixture/appendix を先行し、Semantic Transaction test を gate 化 |
| Editor/CLI compiler semantics が分岐 | GUI build と CLI build が不一致 | compiler/linker service を共有し、同一 fixture artifact/hash を比較 |
| Preview と authored state が混同 | 一時 tuning が source を汚す | preview/session/persistent command を型で分離 |
| external edit / P4 race | user data loss | expected hashes、全 file preflight、atomic commit、draft preservation |
| Runtime telemetry が UI を詰まらせる | audio glitch、GUI lag | bounded ring、rate limit、coalescing、stale detection |
| WebCLAP legacy compatibility が security を弱める | sandbox escape/不整合 | canonical strict default、bundle単位 compat、negative tests |
| async job/undo/event が蓄積 | memory/disk growth | bounded retention、cleanup policy、long-session tests |
| browser mode の mock が false positive | Tauri でだけ失敗 | 両 mode とも実 Host、native unavailable は明示 disabled |

---

## 15. 実装開始時の作業単位

各 milestone は小さな review unit に分けるが、merge の完了条件は vertical slice で判定する。

1. requirement/test trace を先に追加する。
2. Rust domain/query/command と integration test を実装する。
3. generated API schema/type を更新する。
4. Svelte store/component を実 command へ接続する。
5. Browser E2E で source/artifact/audio evidence を確認する。
6. Tauri/WebView2 E2E と screenshot で実アプリを確認する。
7. capability を `disabled` から `enabled` へ変更する。

「UI が完成してから backend を接続する」状態を作らず、capability の有効化を最後に行う。

---

## 16. 計画承認後の最初の実装対象

最初の delivery track は M0–M5 を横断する次の一本に限定する。各基盤 milestone は順番に実装するが、この縦切りが Runtime と再起動まで到達する前に別画面を有効化しない。

```text
実 source の Event を Tree で選択
  -> Inspector で gain を変更
  -> Preview diff と affected Work Units を表示
  -> Apply で .aur を atomic commit
  -> compiler diagnostics を更新
  -> Preview Runtime generation を更新
  -> Editor 再起動後も値を保持
  -> Undo/Redo で source と音を復元
  -> 外部変更競合を安全に表示
```

この一本で共通基盤を実証してから、同じ経路を Property Matrix、typed resources、MIDI、Mixer、WebCLAP UI へ広げる。

本書の作成時点では、上記のコード実装には着手していない。

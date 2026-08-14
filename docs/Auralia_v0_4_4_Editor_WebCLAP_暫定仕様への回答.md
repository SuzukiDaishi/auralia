# Auralia v0.4.4 Editor / WebCLAP 暫定仕様への回答

Status: **Review Response / Adoption Decision**

対象文書:

```text
Auralia v0.4.4 Editor / WebCLAP 暫定仕様と未確定点
```

前提仕様:

```text
Auralia Specification v0.4.3 Review Integrated
Auralia v0.4.4 Project / Editor / Bank Boundary Update
```

---

# 0. 総合回答

提示された暫定仕様は、v0.4.4の実装を先行させるための互換レイヤとして妥当であり、基本方針を採用する。

特に以下の判断はAuraliaの既存方針と整合している。

- WebCLAP bundleをEditorで検証し、Runtimeへは実行に必要なWASMと正規化metadataだけを渡す
- WebCLAP UIをBankへ入れず、Editor専用資産として分離する
- `.aur`の`plugin` / `instrument` / `bank`宣言からBankの依存closureを構築する
- MIDI編集を完全なDAWへ拡張せず、限定されたcanonical modelを定義する
- Waveform編集を非破壊metadata編集に限定する
- Editor Automationを明示起動・loopback限定・token必須にする
- P4連携をpreflightとcheckoutまでに限定する
- 内蔵AI/MCPとEditor Automationの権限境界を分離する

一方で、以下は暫定仕様のまま実装すると、実装間互換またはsecurity上の差異が発生する。

1. WebAssembly上の`clap_entry`の**export種別とmemory layout**
2. `plugin.json`の**完全なfield schema**
3. WebCLAP host callbackとfunction pointerの**WASM呼び出し規約**
4. MIDI `AEM1`の**正確なbyte layout**
5. deterministic JSON metadata blockの**格納位置とcanonical encoding**
6. Editor Automationの**HTTP/WebSocket endpointと認証伝達方法**
7. Bank closureにおける**Mixer contributionとshared dependency**
8. UI bridge messageの**size / rate / revision conflict**
9. migration時の**診断コードと失敗単位**

したがって、文書全体は次の状態として採用する。

```text
auralia.editor/v1
    条件付き採用

auralia.webclap/v1
    条件付き採用
    ABI Appendixの追加が必須

auralia.bank-authoring/v1
    採用
    closure規則の補足が必要
```

---

# 1. 採用判断一覧

| 節 | 判断 | 実装着手 | 追加固定事項 |
|---|---|---:|---|
| 1. WebCLAP bundle schema | 条件付き採用 | 可 | `plugin.json` schema、path正規化、`clap_entry` export型 |
| 2. Runtime ABI adaptation | 条件付き採用 | Core adapter着手可 | wasm32 ABI appendix必須 |
| 3. UI bridge / security | 条件付き採用 | sandbox部分は可 | message上限、revision conflict、asset serving |
| 4. Authoring grammar / Bank partition | 採用 | 可 | Mixer/shared dependency/default export規則 |
| 5. MIDI persistence | 条件付き採用 | Editor modelは可 | AEM1 binary spec、source格納形式 |
| 6. Waveform editing | 採用 | 可 | metadata単位とpreview挙動 |
| 7. Editor automation | 条件付き採用 | loopback server着手可 | endpoint、token伝達、file permission、idempotency |
| 8. P4 preflight | 採用 | 可 | 部分checkout後の失敗表示 |
| 9. FUTURE項目 | 採用 | 可 | capability/disabled reasonの共通表現 |

---

# 2. WebCLAP Bundle Schemaへの回答

## 2.1 採用する内容

次をそのまま採用する。

```text
.wclap directory
.wclap.tar.gz
```

必須ルートファイル:

```text
plugin.json
module.wasm
```

制限:

```text
展開後合計     64 MiB
単一file       32 MiB
file数         2048
symlink        禁止
hardlink       禁止
絶対path       禁止
path traversal 禁止
drive prefix   禁止
重複path       禁止
```

UI:

```text
has_ui=true
→ ui/index.html 必須
→ UI assetはEditor専用
→ Bankへ格納しない
```

---

## 2.2 追加すべきpath規則

Archive内pathは、検査前に以下へ正規化する。

```text
separator      /
Unicode        NFC
`.` segment    除去
空segment      除去
`..` segment   reject
NUL            reject
control char   reject
```

Windows互換のため、次もrejectする。

```text
大文字小文字だけが異なる重複path
末尾のdot/spaceによる衝突
予約device名:
CON PRN AUX NUL COM1..COM9 LPT1..LPT9
```

Directory bundleでも同じlogical path検査を行う。

Tar entryはregular fileとdirectoryだけを許可する。

次をrejectする。

```text
character device
block device
FIFO
socket
sparse/特殊entry
PAXによる外部path参照
```

---

## 2.3 `plugin.json` v1の最低schema

現在の暫定仕様は必須fieldの一部だけなので、次を固定する。

```json
{
  "manifest_version": 1,
  "id": "com.example.simple-synth",
  "name": "Simple Synth",
  "vendor": "Example",
  "version": "1.0.0",
  "license": "MIT",
  "abi": "webclap1",
  "plugin_kind": "instrument",
  "has_ui": true,
  "entry": {
    "module": "module.wasm",
    "clap_entry_export": "clap_entry"
  },
  "ui": {
    "entry": "ui/index.html",
    "width": 760,
    "height": 480,
    "resizable": true
  }
}
```

必須:

```text
manifest_version
id
name
version
license
abi
plugin_kind
entry.module
entry.clap_entry_export
has_ui
```

`plugin_kind`:

```text
audio-effect
instrument
audio-generator
note-processor
note-generator
```

`id`はreverse-DNS形式を推奨し、ASCII lower-caseとして比較する。

```text
[a-z0-9][a-z0-9._-]{2,127}
```

Bundleの同一性は次で管理する。

```text
Plugin ID
Semantic Version
Bundle SHA-256
ABI discriminator
```

未知fieldはlosslessに保持する。

既知fieldの型違い、未知`manifest_version`、未知`abi`はhard errorとする。

---

## 2.4 `clap_entry` exportの重要な補足

「`clap_entry`をexportする」だけでは、WASM exportが次のどれなのか決まらない。

```text
function
global
memory内structへのpointer
```

v1では次へ固定することを推奨する。

```text
export function:
clap_entry() -> i32
```

戻り値は`clap_plugin_entry_t`互換structへのwasm32 linear-memory offsetである。

```text
0
→ invalid / initialization failure

1..0xFFFF_FFFF
→ module memory offset
```

これによりnative CLAPのexported data symbolをWASM上で再現する。

別案として`global i32`も可能だが、function exportの方がloader実装と初期化順を明確にしやすい。

---

## 2.5 `module.wasm`検証

Bundle load時:

1. WASM binary validation
2. import一覧検証
3. `clap_entry` export検証
4. export function signature検証
5. memory export/取得検証
6. initial/max memory page検証
7. Plugin IDとCLAP descriptor IDの一致検証
8. bundle size/hash保存

`has_ui`の有無に関係なく、audio instantiate対象ではmemoryを必須とする。

---

# 3. WebCLAP Runtime ABI Adaptationへの回答

## 3.1 基本方針

採用する。

ただし、これはAuralia native WASM Processing ABIとは別adapterであることを明記する。

```text
Auralia Native WASM ABI
    PluginAbi::AuraliaV1

WebCLAP Adapter
    PluginAbi::WebClap1
```

Bankはdiscriminatorを保存し、Runtimeが対応adapterを選択する。

---

## 3.2 v1 execution model

WebClap1は次へ固定する。

```text
pointer width       wasm32 / u32 offset
endianness          little-endian
audio sample        f32
audio buffer        planar
process thread      single Auralia Render Thread
plugin main thread  control thread emulation
plugin audio thread Render Thread
```

WebClap1ではplugin-created threadを許可しない。

WASM threads / shared memoryを要求するbundleはrejectする。

---

## 3.3 C struct layout

CLAP structはWASM memory内で次の規則を使う。

```text
pointer       u32
function ptr  u32 table index
size_t        u32
intptr_t      i32
uint64_t      8-byte alignment
double        IEEE-754 little-endian
struct align  field最大alignment、上限8
```

この規則はABI Appendixに、使用する全CLAP structのoffset tableとして記録する必要がある。

C compiler任せにせず、adapter testでlayoutを照合する。

---

## 3.4 Function pointer

CLAP function pointerはWASM indirect function table indexとして扱う。

Hostがplugin functionを呼ぶ場合:

```text
struct field u32
→ table index
→ call_indirect
```

Pluginがhost callbackを呼ぶ場合も同じ。

Host callback trampolineはWASM tableへ登録し、host object pointerはWASM memory上のhost proxy structを指す。

---

## 3.5 対応extension

v1必須解決対象:

```text
plugin factory
audio ports
note ports
params
state
latency
```

任意:

```text
tail
render
voice-info
timer-support
thread-check
```

GUI extensionはRuntime Bank側では使用しない。

Editor UIはbundle `ui/` bridgeを使う。

Pluginが要求した未知host extensionはnullを返す。

Pluginが必須とみなすextensionを得られずactivate/processに失敗した場合は、明示的diagnosticを返す。

---

## 3.6 RT制約

activate後のprocess pathで禁止:

```text
host heap allocation
WASM memory.grow
filesystem
network
wall-clock
system random
blocking lock
Editor/UI message dispatch
state save/load
plugin rescan
```

process内parameter/note eventはpreallocated bufferを使う。

---

## 3.7 fuel / budget

fuelはplugin instanceごと、render blockごとに補充する。

```text
fuel_per_frame
base_fuel_per_block
maximum_fuel_per_block
```

実際の既定値はRuntime profileで設定し、Bankには最低要求値を保存できる。

fuel exhaustionはtrapと同じfault処理を行う。

ただしfuel metering自体のコストが大きいRuntimeでは、開発/debug profileのみ必須、shippingではwall-clock以外の事前検証・host watchdogへ置換可能とする。

これは実装capabilityとして明示する。

---

## 3.8 非有限値

process後、出力sampleを検査する。

```text
NaN
+Inf
-Inf
```

を検出した場合:

```text
effect
→ current blockをbypassまたは0
→ fault

instrument/generator
→ current blockをsilence
→ fault
```

検査コストが問題になるshipping profileでは、plugin trust policyによりsampling検査または検査省略を許可してよいが、そのcapability/policyを記録する。

---

## 3.9 fault recovery

fault状態からの回復:

```text
Editor/host:
Reset Plugin

Runtime:
old instance destroy
new instance create
activate
optional saved state restore
次block境界で差し替え
```

state restoreが失敗した場合はdefault stateで復旧し、warningを返す。

---

## 3.10 state

opaque bytes、最大4 MiBを採用する。

state取得/設定はcontrol threadのみ。

Bank metadataへ保存するとき:

```text
plugin id
plugin version
ABI discriminator
state schema opaque
state bytes SHA-256
state bytes
```

を関連付ける。

異なるplugin IDへstateを適用してはならない。

major version違いはwarningではなく、plugin側が明示的互換を宣言しない限りrejectを推奨する。

---

# 4. WebCLAP UI Bridge / Securityへの回答

## 4.1 採用するsandbox

採用:

```text
random loopback origin
sandbox iframe
allow-scripts only
```

iframeには以下を付けない。

```text
allow-same-origin
allow-forms
allow-popups
allow-downloads
allow-top-navigation
allow-modals
allow-pointer-lock
```

Pointer操作が必要なplugin UIについては、将来個別capabilityとして検討する。

---

## 4.2 Asset serving

Editorはbundle UI assetを専用loopback serverから配信する。

URL例:

```text
http://127.0.0.1:<random-port>/<session-id>/<bundle-hash>/ui/index.html
```

request pathは展開済みbundle file indexだけから解決し、OS filesystem pathを直接joinしない。

MIME typeはallowlist方式:

```text
text/html
text/css
application/javascript
application/wasm
image/png
image/jpeg
image/webp
image/svg+xml
font/woff2
application/octet-stream
```

SVGはscript/external referenceを含む可能性があるため、v1では禁止してもよい。許可する場合はsanitizeが必要である。

---

## 4.3 CSP

最低:

```text
default-src 'none'
script-src 'self'
style-src 'self'
img-src 'self' data:
font-src 'self'
connect-src 'none'
media-src 'none'
object-src 'none'
frame-src 'none'
base-uri 'none'
form-action 'none'
navigate-to 'none'
```

inline script/styleを必要とする既存bundleがある場合でも、v1は原則禁止し、nonce付きcompatibility modeを明示的に有効化する。

---

## 4.4 Message validation

受信時に検証:

```text
event.source === iframe.contentWindow
event.origin === exactExpectedOrigin
message byte size <= 1 MiB
decoded nesting depth <= 32
array/map items <= 65536
parameter updates/message <= 4096
message rate <= 240 messages/sec
```

上限超過はbridgeをfault状態にし、UIへdiagnosticを表示する。

---

## 4.5 Message normalization

互換入力:

```text
"ready"
{params:{id:value}}
{set:[id,value]}
```

内部canonical:

```json
{
  "version": 1,
  "type": "set-parameter",
  "payload": {
    "parameter_id": 1024,
    "value": 0.5
  }
}
```

Parameter IDはPluginManifestのparameter ID空間を使用する。

未知messageはignoreではなくdebug warningとする。ただし将来version messageはbridge version negotiationに従う。

---

## 4.6 Revision semantics

UI bridge sessionは次を保持する。

```text
authoring_revision
preview_revision
plugin_state_revision
```

変更要求:

```text
expected_revision
command_id
changes
```

revision mismatch時:

```text
適用しない
current revisionを返す
UIへresync要求
```

Preview適用とauthoring Semantic Transaction作成は同一logical commandとして追跡するが、source commit前はLive Tuning/Preview Layer上の未確定変更である。

---

# 5. Authoring Grammar / Bank Partitionへの回答

## 5.1 提示syntax

基本採用する。

```auralia
plugin SimpleSynth "plugins/z-audio-simple-synth.wclap";

instrument Lead {
    processor SimpleSynth;
}

bank Main {
    default Main.Play;
    export Main.Play;
    export Lead;
}
```

---

## 5.2 plugin declaration

pathはProject root相対ではなく、`Auralia.toml`のnamed plugin rootから解決することを推奨する。

```toml
[plugins]
roots = { local = "plugins" }
```

```auralia
plugin SimpleSynth "@local/z-audio-simple-synth.wclap";
```

複数rootに同名pathがある曖昧性を防ぐ。

Compilerはplugin宣言へ次を関連付ける。

```text
AuthoringId
symbol
logical plugin ID
bundle path
bundle SHA-256
ABI discriminator
selected plugin entry
normalized manifest
```

---

## 5.3 default規則

Bank `default`:

- 最大1個
- Eventまたは直接再生可能なexportを参照
- `default`対象は暗黙にexportされるのではなく、**明示export必須**とする

理由:

```text
default = Player entry
export  = public API
```

を一貫させるため。

Compilerはdefaultがexportに存在しなければerror。

---

## 5.4 closure規則

Bank roots:

```text
default
export
explicit include
```

そこから次をたどる。

```text
Playable/Event references
Actions
Media
MIDI/EventStream
Instrument/Generator
Plugin
Plugin state
Parameter/State/Switch definitions
Category membership
Snapshot references
Attenuation
Presentation metadata
Localization entry
External Bank ResourceId reference
```

Mixerについては、Auralia Runtime-owned Mixer modelに合わせる。

Bankには次のどちらかを格納する。

```text
1. Eventから参照するBus ResourceId
2. そのBankが提供するMixer contribution definitions
```

共有Mixer Bankへ依存する場合は、Bus definitionを複製せずdependencyとして記録する。

---

## 5.5 implicit default Bank

Bank宣言なし:

```text
bank default
```

を生成する。

roots:

```text
全public Event
全明示export属性付きresource
Projectのcanonical Mixer contribution
```

implicit Bankには、非公開かつ到達不能なassetを含めない。

警告:

```text
Implicit bank generated.
Add an explicit bank declaration for stable deployment partitioning.
```

---

## 5.6 build command

採用:

```bash
cargo auralia build --bank Main
cargo auralia build
```

指定なしは全明示Bankをbuild。

implicit Bankだけの場合は`default.abank`。

未知Bankは候補一覧付きhard error。

---

# 6. MIDI Persistenceへの回答

## 6.1 Editor canonical model

提示仕様を採用する。

```text
PPQ              960
note interval    [start,end)
channel          0..15
note/velocity    0..127
CC               0..127
pitch bend       -8192..8191
```

追加:

```text
tick              u64
note_id            u64
CC value           0..127
sustain            CC64としてcanonicalize
```

同一tick順:

```text
NoteOff
CC / Pitch Bend
NoteOn
ResourceId
insertion serial
```

---

## 6.2 Source persistence

「deterministic JSON metadata block」は、格納位置を固定しないとParser/Editor実装が分岐する。

v1は次のどちらかへ固定する必要がある。

### 推奨: sidecar source resource

```text
audio/music/bass.aur
audio/music/bass.aem.json
```

`.aur`:

```auralia
midi Bass "@source/bass.aem.json";
```

利点:

- 大量eventで`.aur`が肥大化しない
- Piano Roll編集とtext semantic fileを分離
- P4差分をMIDI専用fileへ閉じる

### 代替: `.aur` raw block

独自raw string/block grammarが必要になるためv1では非推奨。

---

## 6.3 Canonical JSON

`.aem.json`:

```json
{
  "schema": "auralia.midi-source/v1",
  "ppq": 960,
  "events": [
    {
      "tick": 0,
      "type": "note_on",
      "channel": 0,
      "note": 60,
      "velocity": 100,
      "note_id": 1
    }
  ]
}
```

Canonical writing:

```text
UTF-8
BOMなし
LF
object key orderをschemaで固定
2-space indent
末尾改行あり
整数のみ
未知field保持
eventsはcanonical順
```

JSONのbyte-identical性が必要ならRFC 8785相当のcanonical JSONを採用してもよいが、人間diffを優先するなら上記writer固定で十分である。

---

## 6.4 AEM1 wire layout

現状の記述だけではBank writer/loaderを一致させられないため、最低限次を固定する。

Header 32 bytes:

| Offset | Size | Field |
|---:|---:|---|
| 0 | 4 | magic `AEM1` |
| 4 | 2 | version = 1 |
| 6 | 2 | header_size = 32 |
| 8 | 4 | ppq = 960 |
| 12 | 4 | event_record_size = 32 |
| 16 | 8 | event_count |
| 24 | 8 | reserved = 0 |

Event record 32 bytes:

| Offset | Size | Field |
|---:|---:|---|
| 0 | 8 | tick u64 |
| 8 | 2 | type u16 |
| 10 | 1 | channel u8 |
| 11 | 1 | flags u8 |
| 12 | 4 | id_or_note u32 |
| 16 | 4 | value0 i32 |
| 20 | 4 | value1 i32 |
| 24 | 8 | insertion_serial u64 |

Type:

```text
1 NoteOn
2 NoteOff
3 CC
4 PitchBend
5 ChannelPressure
6 PolyPressure
7 ProgramChange
```

Encoding例:

```text
NoteOn:
  id_or_note = note
  value0 = velocity
  value1 = note_id low32
  flags bit0 = note_id present

CC:
  id_or_note = controller
  value0 = value

PitchBend:
  value0 = -8192..8191
```

64-bit NoteIdが必要な場合はevent record v2またはextension tableが必要になる。v1で完全な64-bit NoteIdを維持するならrecordを40 bytesへ拡張する方が安全である。

したがって実装前に次のどちらかを選ぶ。

```text
AEM1 32-byte record
→ NoteId u32へ制限

AEM1 40-byte record
→ NoteId u64を保持
```

Auralia EventStreamとの整合を重視し、**40-byte recordを推奨**する。

---

## 6.5 Editor operations

Quantize/Transpose/Humanize:

```text
Preview modelをclone
↓
変更
↓
差分表示
↓
Semantic Transactionとしてcommit
```

Undoは1操作1transaction。

---

# 7. Waveform Editingへの回答

提示仕様を採用する。

v0.4.4で実装:

```text
source replacement
trim start/end
loop start/end
fade in/out
preview gain/pitch metadata
marker metadata
```

実装しない:

```text
切断
結合
normalize書き込み
sample直接編集
destructive denoise
destructive reverse
```

元assetを変更しない。

---

## 7.1 Metadata単位

```text
trim/loop
→ source sample index

fade
→ Auralia TimeTick

marker
→ source sampleまたはTimeTickを明示
```

Media SRC後もloop/trimはsource coordinateを保持する。

---

## 7.2 Undo

Metadata変更のみSemantic Transactionでundo。

Source replacementは参照変更としてundo可能だが、新旧external file本体の復元はAuraliaの責務外。

---

# 8. Editor Automation Protocolへの回答

## 8.1 採用する基本方針

採用:

```text
--automation明示時のみ
random loopback port
256-bit token
session file
expected_revision
command_id
shell/filesystem/network非公開
```

---

## 8.2 Token伝達

URL fragmentはHTTP requestへ自動送信されない。

したがってbootstrapは:

1. Browserがfragmentからtokenを読む
2. `history.replaceState`でfragmentを除去
3. 以後のfetchにAuthorization headerを付ける

```http
Authorization: Bearer <token>
```

WebSocketの場合:

- 最初のauthenticated message
- または`Sec-WebSocket-Protocol`の専用token scheme

を使う。

Query parameterへtokenを入れてはならない。

---

## 8.3 session file

```text
.auralia/session/automation.json
```

例:

```json
{
  "schema": "auralia.editor-automation/v1",
  "url": "http://127.0.0.1:49152/",
  "pid": 12345,
  "issued_at": "2026-08-12T13:00:00Z",
  "expires_at": "2026-08-12T21:00:00Z",
  "token": "base64url..."
}
```

File permission:

```text
Windows:
  current userのみACL

Unix:
  mode 0600
```

Token plaintext保存はlocal automation discoveryのため許容するが、expiryを短くし、Editor終了時に削除する。

---

## 8.4 Origin/CORS

Server response:

```text
Access-Control-Allow-Origin
```

を一般公開しない。

Automation bootstrap originだけを許可するか、同一loopback originでUIをserveする。

`Origin: null`を無条件許可してはならない。

---

## 8.5 Endpoint最小集合

Read:

```text
GET /v1/project
GET /v1/revision
GET /v1/query
GET /v1/diagnostics
GET /v1/transaction/{command_id}
```

Write:

```text
POST /v1/transaction/preview
POST /v1/transaction/apply
POST /v1/build
POST /v1/audition
POST /v1/live-tuning
```

公開しない:

```text
generic file read/write
generic process spawn
generic shell
arbitrary URL fetch
arbitrary plugin install
P4 submit/revert/resolve
```

---

## 8.6 Idempotency

`command_id`はUUID。

同一token/session内で同じ`command_id`を再送した場合:

```text
同じrequest hash
→ 以前のresultを返す

異なるrequest hash
→ COMMAND_ID_REUSE error
```

Automation clientのretryで二重適用されるのを防ぐ。

---

## 8.7 Revision

Write API:

```text
expected_revision
touched_file hashes
command_id
```

Semantic Transaction v1に委譲する。

Revision conflictは自動上書きせず、409相当のstructured errorを返す。

---

## 8.8 Rate / body limits

```text
request body        8 MiB
concurrent requests 16
transaction ops     10000
build requests      1 concurrent
request rate        120/sec
```

Plugin bundle upload/installはAutomation v1へ含めない。

---

# 9. P4 Preflightへの回答

提示仕様を採用する。

v0.4.4が行う:

```text
p4 fstat
p4 edit
writable/read-only検査
transaction preview
owner/changelist情報表示
```

行わない:

```text
submit
revert
resolve
integrate
shelve
unshelve
changelist作成/移動
```

---

## 9.1 Atomicity

Semantic Transaction対象の全Work Unitについてpreflightする。

一部だけ`p4 edit`成功し、その後別fileで失敗した場合:

- Semantic Transactionは適用しない
- 成功済みfileはcheckoutされたまま
- 自動`p4 revert`しない
- どのfileがcheckout済みになったか明示する

自動revertは既存編集を壊す可能性があるため禁止する。

---

## 9.2 P4未導入時

```text
p4 commandなし
P4 workspace外
```

では通常filesystem writeabilityへfallbackする。

P4なしをerrorにしない。

---

# 10. FUTURE項目への回答

提示された対象外を採用する。

```text
Rooms/Portals
geometry propagation
destructive waveform editor
full DAW automation lane
built-in AI provider/API
MCP server
```

Editor表示:

```text
Disabled
Reason
Target version / reference specification
```

Automation APIと将来MCPは別capability、別token、別transportを維持する。

内蔵AIが将来追加されても、Automation bearer tokenを流用してはならない。

---

# 11. Compatibility / Migration

## 11.1 Version precedence

暫定metadata:

```text
auralia.editor/v1
auralia.webclap/v1
auralia.bank-authoring/v1
```

各resourceまたはproject metadataへ保存する。

---

## 11.2 Unknown fields

```text
unknown field
→ preserve
→ no warning by default

known field wrong type
→ hard error

future major manifest_version
→ hard error

known newer minor feature
→ capability negotiationまたはexplicit unsupported diagnostic
```

---

## 11.3 Diagnostic code family

推奨:

```text
AUR-WCLAP-BUNDLE-xxxx
AUR-WCLAP-ABI-xxxx
AUR-WCLAP-UI-xxxx
AUR-MIDI-AEM1-xxxx
AUR-EDITOR-AUTO-xxxx
AUR-BANK-AUTH-xxxx
AUR-P4-xxxx
```

Migration停止時:

```text
file
source span
old version
target version
reason
manual choices
```

を返す。

---

# 12. 実装優先順位

## P0

1. `plugin.json` schema
2. bundle validator / secure extractor
3. WebClap1 `clap_entry() -> i32`規約
4. wasm32 CLAP struct/function-pointer ABI appendix
5. Bank plugin discriminator
6. `.aur` plugin/instrument/bank grammar
7. dependency closure
8. Automation token/session/idempotency
9. P4 preflight

## P1

1. CLAP params/audio/note/state/latency adapter
2. fault/bypass/silence
3. Editor UI sandbox/bridge
4. MIDI canonical Editor model
5. `.aem.json`
6. AEM1 exact binary record
7. non-destructive Waveform metadata

## P2

1. plugin UI compatibility shims
2. multi-plugin bundle selector
3. advanced state migration
4. automation client SDK
5. future MCP boundary

---

# 13. 最終結論

提示された暫定仕様は、v0.4.4実装の基盤として採用する。

ただし次の4点は、互換実装を名乗る前に必ず文書化する。

```text
1. WebClap1 wasm32 ABI Appendix
2. plugin.json JSON Schema
3. AEM1 exact wire format
4. Editor Automation OpenAPI/Protocol schema
```

それらが未定義の間も、単一実装内の暫定機能として開発を進めることは可能である。

その場合、生成Bank/metadataへ必ず次を保存する。

```text
implementation_id
implementation_version
temporary_spec_version
ABI discriminator
bundle/source payload version
```

これにより正式仕様へのmigration時に、旧データを黙って誤読せず、明示的なdecoder選択と診断を行える。

採用する全体像:

```text
Cargo Auralia Project
      ↓
Auralia Editor
      ↓
WebCLAP / MIDI / Audio Authoring
      ↓
Compiler + Bank Partition
      ↓
*.abank
      ↓
Auralia Runtime / Web / Game
```

WebCLAP UI、Automation、P4、AI/MCPはこの中核経路の外側にあるEditor/Development capabilityとして分離する。

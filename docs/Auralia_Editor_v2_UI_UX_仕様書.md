# Auralia Editor v2 UI / UX 仕様書

状態: 実装計画用の提案仕様

作成日: 2026-08-15

対象: ゲーム向け効果音、台詞、環境音、インタラクティブ音楽のデスクトップオーサリング

> 本書では、現行Editorの画面、コンポーネント構造、Svelte/Tauriを含むUI技術選定を設計上の前提から外す。引き継ぐのはAuraliaの非UI契約だけであり、既存画面を整える仕様ではなく、Editorを再設計するための仕様である。

---

## 0. 結論

Auralia Editorは、**選択連動型・ドキュメント中心・マルチペイン型のプロフェッショナル音響オーサリングツール**とする。

ユーザーが一つのオーディオオブジェクトを中心に、次の作業を画面遷移なしで反復できることを最優先する。

~~~text
探す → 選ぶ → 構造を作る → 属性を調整する → 即試聴する
     → 原因を診断する → BankをBuildする
~~~

標準画面は次の骨格とする。

~~~mermaid
flowchart TB
    Top["Project・履歴・Transport・Target・Build"]
    subgraph Main["オーサリング領域"]
        direction LR
        Browser["Resource Browser"]
        Document["Document Area\nEvent・Music・Waveform・Mixer"]
        Inspector["Selection Inspector"]
    end
    Bottom["Problems・Build・Profiler・Meter・Log\n通常は折り畳み"]
    Status["Revision・Source Control・Audio Device"]
    Top --> Main --> Bottom --> Status
~~~

重要な判断は次の通り。

1. 左側は機能メニューではなく、Event、Music、Asset、Bus、Parameter、Bankなどの実データを探すResource Browserとする。
2. 中央は常に編集対象そのものを表示する。説明カードやダッシュボードを標準画面にしない。
3. 右側は現在の選択型に必要なPropertyだけを表示するInspectorとする。
4. 効果音の日常編集は、時間レーンと意味付きContainerを組み合わせた **Semantic Event Canvas** で行う。
5. 音楽はDAWの模倣ではなく、Section、Stem、Transition、Ruleを扱う **Interactive Music Editor** で編集する。
6. 自由配線Node Graphは標準にしない。DSP、Routing、参照関係など、本当にGraphである領域だけに使う。
7. 通常編集は即時反映とUndo/Redoで安全にする。巨大なPreview/Applyボタンは置かない。
8. 試聴は再生ボタンではなく、Parameter、State、Switch、3D位置、Locale、Random Seedを含む **Audition Context** とする。
9. raw JSON telemetryは通常UIに出さない。診断は対象、原因、修正方法、人間向けメッセージを持つ。
10. UI実装はRust側のAuthoring Domainを所有しない。Projectの正はAuralia Coreとソースファイルに置く。

---

## 1. 目的、対象、非対象

### 1.1 目的

- 一つのWAVからOne-shot Eventを作る最短操作を極端に短くする。
- 足音、銃声、UI音、環境音、車両、台詞の複雑な分岐まで同じモデルで段階的に拡張できるようにする。
- ループ音楽だけでなく、Section遷移、Stem変化、Stinger、条件分岐を音楽的時間で設計できるようにする。
- 選択、Inspector、試聴、Meter、Profiler、Referencesを一つのSelection Modelで同期する。
- 小規模な個人制作と、Work Unit・Source Control・大量Assetを使う大規模制作を両立する。
- CLIとEditorでBuild結果が一致し、Editor固有の隠れたauthoring stateを作らない。

### 1.2 対象ユーザー

| ユーザー | 主な仕事 | 解消すべき問題 |
|---|---|---|
| Sound Designer | Assetを再生可能で変化のあるEventにする | 反復設定、遅い試聴、不明な継承、参照切れ |
| Music Designer | Section、Stem、Loop、Transitionを設計する | 音楽的位置を見失う、遷移条件が読めない |
| Technical Sound Designer | Parameter、State、Switch、大量編集を行う | 検索不足、表編集不足、手作業の重複 |
| Audio Programmer | ID、Bank、Plugin、Budget、連携契約を管理する | UIとSourceの不一致、Build closureの不透明さ |
| Mixer | Bus、Effect、Send、Snapshot、Loudnessを調整する | Routingが追えない、Meterが分散する |
| QA / Performance担当 | 実機挙動を再現し、原因を特定する | Logからauthoring objectへ戻れない |

一人が複数の役割を持つ前提とし、役割ごとに別アプリや別データモデルを作らない。

### 1.3 引き継ぐAuraliaの非UI境界

リポジトリのREADME、Cargo構成、v0.4.4仕様から、次を前提とする。

- Auralia.toml、Cargo.toml、.aur、media、MIDI sidecar、plugin sourceがauthoringの正である。
- 独自Editor Databaseをcanonical sourceとして追加しない。
- .abankがRuntimeとの境界である。
- EditorとCLIは同じcompiler、linker、validation、Bank semanticsを呼ぶ。
- Source変更は型付きSemantic Transaction、revision check、atomic persistenceを使う。
- Waveform編集は非破壊メタデータ編集である。
- MIDIはゲーム音楽向けに範囲を限定し、完全なDAWを目指さない。
- WebCLAPのUIはEditor専用であり、Runtime Bankに混入させない。
- Live Tuningは一時overlayであり、恒久変更はSemantic TransactionとしてSourceへ戻す。
- AIや自動化も同じquery/change modelを通し、compiled Bank bytesを直接編集しない。

### 1.4 明示的な非対象

- 録音、コンピング、譜面、映像編集を含む汎用DAW。
- 破壊的な波形編集、ノイズ除去、スペクトル修復、マスタリング。
- 未実装機能を通常機能と同じ視覚重量で並べること。
- raw source text、compiler IR、protocol packet、JSON telemetryを通常操作の中心にすること。
- 全機能を一枚の固定画面へ押し込むこと。

---

## 2. 製品内の用語とオブジェクトモデル

UI内の語彙は一貫させる。EventとCueを同じ意味で混在させない。

| 用語 | UI上の意味 |
|---|---|
| Asset | 元音声またはMIDIと、platform・locale別variant |
| Clip / Region | Assetへの非破壊参照。Trim、Fade、Loop、Offsetを持つ |
| Instrument | 実際に再生を生成する単位 |
| Container | Random、Sequence、Blend、Scatter、Switchなど意味付き構造 |
| Layer | 同時再生または時間配置を行うレーン |
| Event | ゲームからPost / Start / Stopする公開単位 |
| Music Sequence | Section、Track、Transition、Ruleを持つ音楽用公開単位 |
| Parameter | Continuous、Integer、Labeledの入力値 |
| Switch | Event内部の再生分岐を選ぶラベル値 |
| State | 複数EventやBusのPropertyを変更する広域状態 |
| Bus | 出力、Send、Effect、Meterを持つSignal Path |
| Bank | Runtimeへ渡すexport、dependency、media closure |
| Scenario | 再現可能な試聴手順と入力値 |
| Capture | LocalまたはRemote RuntimeのProfiler記録 |

既存schemaやAPIでCue名が必要な場合は互換aliasとして扱い、通常UIの公開語はEventに統一する。

### 2.1 EventとMusicの関係

- 短いUI音から複雑な車両音まではEventで表現する。
- 非線形な音楽構造はMusic Sequenceで表現する。
- EventはMusic Sequenceの開始、停止、Stinger triggerを参照できる。
- Music Sequence内のTrackはAudio、MIDI、Trigger、Subsequenceを配置できる。
- 両者は同じParameter、State、Bus、Bank、Audition Context、Profilerを共有する。

---

## 3. UX原則

### 3.1 機能ではなくオブジェクトを直接触らせる

ユーザーはMixerページやProfilerページを探すのではなく、Event、Bus、Asset、Captureを開く。Editorは対象型に合うDocumentを選ぶ。

### 3.2 単一Selection Model

Browser、Document、Inspector、Transport、Meter、References、Problemsは、primary selectionとsub-selectionを共有する。各panelが名前やDOM状態から独自に選択を推測してはならない。

### 3.3 Simple first、complexity on demand

Asset一つをEventへDropすると、追加dialogなしで次を作れる。

~~~text
Event
└ Layer
  └ Single Instrument
    └ Asset
~~~

Random、Switch、Scatterを使わない人には、その設定を見せない。複雑化はContainer追加によって明示的に行う。

### 3.4 構造、時間、制御、信号を分ける

| 関心 | 主な表現 |
|---|---|
| 親子・候補・分岐 | Structure / Semantic Container |
| Offset・Region・Marker | Timeline |
| Parameterとの関係 | Mapping / Rule |
| DSP・Send・Output | Routing / DSP Graph |

すべてをNode Graphへ押し込まない。

### 3.5 試聴を編集の一部にする

Property変更中に音と表示を更新する。Eventを鳴らすまで別Preview画面へ移動させない。選択対象に必要なGame Syncだけを自動的に試聴領域へ出す。

### 3.6 操作は直接、結果は可逆

- Drag中は一時preview。
- Pointer up、Enter、focus commitで一つのSemantic Command。
- 一つのgestureは一つのUndo entry。
- 通常Propertyに画面全体のApplyを要求しない。
- Bulk、AI、migration、destructive action、conflictだけChange Reviewを使う。

### 3.7 診断は原因の近くに置く

missing、dirty、unbuilt、excluded、read-only、checkout、invalid mappingなどは対象row、block、propertyへ表示する。Problems panelは集約であり、唯一の入口ではない。

### 3.8 高密度だが騒がしくしない

密度は小さすぎる文字ではなく、行揃え、単位の統一、必要列の選択、折り畳み、progressive disclosureで作る。巨大なstatus card、常時表示のmarketing copy、ラベルなしiconを避ける。

### 3.9 Capability honesty

未実装機能は通常navigationに出さない。未対応resourceを開いた場合だけ、理由、影響、read-only summaryを示す。disabled buttonの墓場を作らない。

---

## 4. 全体情報設計

### 4.1 Global shell

#### Native menu

File、Edit、View、Project、Build、Target、Tools、Helpを持つ。Toolbar、Context Menu、Shortcut、Command Paletteは同じCommand IDを参照し、実装を重複させない。

#### Compact top toolbar

左から次を一行に置く。

1. Project名とswitcher
2. Back / Forward
3. Undo / Redo
4. Stop、Play / Pause、Loop、time / beat display
5. Audition Context preset
6. Local / Remote targetと接続health
7. Build statusとError / Warning数
8. Quick Open

1280 px幅でも一行を維持する。Buildを日常authoringより大きく見せない。詳細はoverflow、menu、Audition panelへ退避する。

#### Main workspace

- 左: Resource Browser
- 中央: tab・split対応のDocument Area
- 右: Selection Inspector
- 下: Problems、Build、Profiler、Meter、Logのdrawer

Tool panelはdock、tab、auto-hide、float、別monitor配置を可能にする。中央Document Areaは水平・垂直splitを持つ。

#### Status bar

- authoring revisionとsource同期
- 選択数、timebase、snap
- audio device、sample rate、underrun
- 選択に関係するWork Unitのsource-control状態
- indexing、analysis、buildのbackground task

色だけで状態を伝えず、icon、短いlabel、accessible nameを持つ。

### 4.2 Layout

| Layout | 主領域 | 用途 |
|---|---|---|
| Author | Browser + Document + Inspector | 標準 |
| Sound Design | Assets + Event Canvas + Audition | SFX制作 |
| Music | Music Sequence + Transition + Inspector | インタラクティブ音楽 |
| Mix | Bus Browser + Mixing Desk + Meter | Routing、Effect、Snapshot |
| Debug | Profiler + Live Objects + Problems | 実行時診断 |
| Bank | Bank Document + Dependency + Build | package、size、closure |

Layoutはpanel配置のpresetであり、別モードや別データではない。切替時に選択、開いているdocument、transport targetを失わない。

- 初回起動はAuthorを開く。
- built-in layoutはreset可能。
- custom layoutは命名、export、shortcut割当が可能。
- layout metadataはsession領域へ保存し、authoring sourceを汚さない。

### 4.3 Document routing

Resourceの型に応じて中央Editorを選ぶ。

| Resource | Default Document |
|---|---|
| Event | Compose |
| Music Sequence | Flowまたは最後に使ったMusic View |
| Audio Asset | Waveform |
| MIDI Asset | Piano Roll |
| Bus | Mixing Desk |
| Parameter | Mapping |
| State / Switch | Matrix |
| Bank | Bank Closure |
| Capture | Profiler |

未対応型は空白にせず、ID、source、references、diagnosticを含むread-only Summaryを出す。

---

## 5. Selection、Document、Command

### 5.1 Selection Context

内部Selectionは少なくとも次を持つ。

~~~text
origin panel / document
ordered selected ResourceIds
primary ResourceId
anchor ResourceId
sub-selection path
owning document
authoring revision
selection capabilities
~~~

sub-selectionの例:

~~~text
Event / RandomContainer / Entry
Event / Layer / Clip / FadeOutHandle
MusicSequence / Section / Track / Region
Bus / EffectSlot / Parameter
AudioAsset / LoopRange / EndHandle
~~~

同期は名前やpathではなくstable IDで行う。

### 5.2 選択規則

- Single clickは選択し、Inspectorとselection-aware Transportを更新する。
- Ctrl/Cmd-clickはtoggle、Shift-clickは意味のある一覧でrange選択。
- 最後に明示選択したものをprimaryとする。
- 共通Property schemaがないmulti-selectionでは、identityと共通actionだけを表示する。
- Canvas内選択が勝手に開いているDocumentを置き換えない。
- Escは、active gestureのcancel、sub-selection解除、multi-selection縮小の順に働く。
- Fはgraphical editor内でprimary selectionへfocusする。
- Alt+Left / Rightはselection・document history。
- Ctrl/Cmd+Tabはopen document切替。

### 5.3 Preview tab

- Browserでsingle clickすると、一つのitalic Preview Tabを再利用する。
- double click、Enter、編集開始、pinでpersistent tabへ変える。
- persistent tabは後のBrowser selectionで置き換えない。
- InspectorとTransportはselection followが標準だが、それぞれpinできる。

### 5.4 Command Registry

すべての操作は中央Command Registryへ登録する。

~~~text
CommandId
label / description
enabled predicate
visible predicate
shortcut
execute(parameters, expected revision)
undo label
telemetry category
~~~

同じ操作をmenu、toolbar、context menu、paletteごとに別実装しない。Command Paletteはコマンド名、resource名、property名、helpを横断検索する。

---

## 6. Resource Browserと検索

### 6.1 Browser tabs

| Tab | 内容 |
|---|---|
| Objects | Events、Music、Mixer、Game Sync、Preset、Plugin |
| Assets | Audio、MIDI、external source、locale variant |
| Banks | Bank定義、export、dependency、inclusion |
| Queries | 検索結果、saved query、recent、favorite |

これはworkspace切替ではなく、persistent dataを見つける別の視点である。

### 6.2 Logical viewとWork Unit view

- Logical: authoring上の意味階層。
- Work Units: source file ownershipとcollaborationの階層。

同じResourceIdを二つの見せ方で表す。Logical移動とWork Unit間移動は別commandにし、後者はsource impactを事前表示する。

### 6.3 Tree row

virtualized rowは次を表示できる。

1. expand / collapse
2. resource type icon
3. name
4. compact type
5. dirty、missing、error、warning、excluded、checkout owner、stale build
6. 任意列: Bank、Work Unit、duration、channel、tag、modified by

keyboard focus、current item、selectionを見分けられるようにする。status iconはtooltipとscreen-reader labelを持つ。

### 6.4 操作

- reference-safe inline rename
- 親子関係に応じたNew menu
- 正確なdrop indicatorと、実行結果の文章表示
- copy、duplicate、move、assign Bank、reveal source、reveal references
- multi-selectとcommon action
- selected objectへ展開しても無関係なbranchをcollapseしない
- FavoriteやRecentはviewでありduplicate resourceを作らない

### 6.5 Search

Browser searchはactive tab内、Ctrl/Cmd+PはQuick Open、Ctrl/Cmd+Shift+Fはproject-wide queryとする。

~~~text
type:event tag:footstep bus:SFX/Character
type:asset unused:true duration<1s
bank:Main status:error
language:ja status:missing
uses:"Footstep_Metal_03"
voices>8
~~~

要件:

- fuzzy name、exact ID/path、tag、comment、type、Bus、Bank、reference、diagnostic、source-controlで検索。
- flat / grouped表示。
- match理由を表示。
- 結果をそのままBulk Edit Tableへ変換。
- saved queryとcolumn preset。
- arrow keyで大量移動してもInspectorの高価な更新を毎回同期実行せず、previewを短くdebounceする。

---

## 7. Selection-driven Inspector

### 7.1 Section構成

typed property schemaから生成し、JSON key-value tableにはしない。

1. Identity / Status
2. 選択型で最も頻繁なProperty
3. Playback / Behavior
4. Voice / Priority
5. Routing / Sends
6. Spatial / Attenuation
7. Driver / Modulation
8. Advanced
9. References / Source ownership

無関係なsectionは出さない。Property単位でPinned sectionへfavoriteできる。

### 7.2 Property row

| 要素 | 挙動 |
|---|---|
| Label | 正式名、help、validation |
| Override | local / inherited |
| Editor | number、enum、toggle、picker、curve summary、reference |
| Unit | dB、st、ms、samples、%、Hz、LUFS、degree、meter、beat |
| Driver badge | Parameter、State、Switch、Envelope、LFO、Random、Live |
| Effective value | local、inherited、default、Live、mixedの合成結果 |
| Reset menu | local reset、override解除、copy path/value、reveal source |

Knobだけに依存せず数値入力を常設する。label横scrub、wheel / arrow nudge、Shiftでfine、Ctrl/Cmdでcoarse、Escでcancelをサポートする。貼り付けた単位をparseする。

Propertyの最終値は説明可能にする。

~~~text
Effective: -5.3 dB
Parent: -2.0
Local: -1.0
State Combat: -1.5
Parameter Speed: -0.8
Random this trigger: 0.0
~~~

継承値から継承元へ移動できるlinkを置く。

### 7.3 Multi-edit

- 同値は通常表示。
- 異なる値は — Mixed — とし、先頭objectの値を表示しない。
- mixed fieldへの入力は対応targetへの一つのbulk semantic command。
- +3 dB、-10%、*0.5などrelative expressionを許可。
- 不適合targetを黙ってskipしない。commit前後に対象、変更、skip理由を表示。
- 広範なinheritance変更は影響するobject / Work Unit数を事前表示。

### 7.4 Driver

drivable propertyはAdd Driverを持つ。

- Game Parameter curve
- State / Switch override
- Envelope / timeline automation
- LFO / modulator
- Random range / distribution
- Distance / angle

Property rowには現在のAudition Contextでのeffective valueを常時表示する。driver badgeからselectionを失わずMapping editorへ開く。

---

## 8. 編集、保存、Undo、競合

### 8.1 状態の所有者

UIとCoreの責務を明確に分ける。

| State | 所有者 | 内容 |
|---|---|---|
| Authoring Domain | Rust Core | Project model、source revision、command、validation、index |
| Preview Runtime | Rust Core | audition instance、parameter、meter、temporary overlay |
| View State | UI | selection、layout、zoom、scroll、open document、panel size |

UI component storeをProjectの正にしない。UIはrevision付きread modelのprojectionである。

### 8.2 通常編集のlifecycle

~~~mermaid
stateDiagram-v2
    [*] --> Idle
    Idle --> Gesture: drag / typing
    Gesture --> Gesture: transient audition
    Gesture --> Idle: Esc
    Gesture --> Validate: pointer up / Enter
    Validate --> Conflict: revision conflict
    Validate --> Journal: valid semantic command
    Journal --> Persist: recovery-safe
    Persist --> Idle: atomic source flush
    Conflict --> Gesture: resolve
~~~

1. 元値とexpected revisionを取得。
2. Drag中はUI draftとPreview / Live overlayだけを更新。
3. Gesture終了でtyped Semantic Commandをvalidate。
4. 対象Work Unitのwriteabilityとcheckoutをpreflight。
5. recovery journalをdurableにし、read modelとundo historyへ一つのrevisionとしてpublish。
6. source writeは最大750 ms coalesceし、5秒以内にatomic replacementする。
7. Ctrl/Cmd+S、Build、Project closeは即時flushする。
8. committed revisionにPreview overlayをreconcileする。

source fileがcanonicalであることは変わらない。journalはcrash recovery用であり、独自authoring databaseではない。

### 8.3 Change Reviewが必要な操作

- AI提案
- project-wide replace、schema migration
- thresholdを超えるbulk change
- inbound referenceを持つ削除
- public IDやsource ownershipが変わるmove
- channel、duration、sample rate、loop validityが変わるSource Replace
- revision conflict

Review sheetはSemantic Operation、対象object / Work Unit、diagnostic、必要時のみsource diffを示す。raw text diffを主UIにしない。

### 8.4 Undo / Redo

- 一gesture一entry。drag中の更新はcoalesce。
- Create Event from 12 assets as Randomのようなcompound operationも一entry。
- Undo Move 3 Regionsのように意味のあるlabelを表示。
- selection、layout、transport移動、auditionはauthoring undoへ混ぜない。
- buildやsource-control actionをauthoring undo可能とは表示しない。
- external editで無効化されたentryは削除せずblocked理由とsemantic rebase候補を示す。

### 8.5 External edit、AI、Source Control

- file watchでbackground reparse。
- 非競合変更は無関係なselectionやscrollをresetせず反映。
- active draftのtargetが外部変更された場合、draftを保持してconflict badgeを付ける。
- Keep mine、Use source、semantic three-way compareを用意。
- AI / automationもexpected revisionとCommand IDを必須とする。
- P4の全体offline bannerを常駐させず、影響するWork Unitの近くにcheckout / lock状態を出す。

---

## 9. Audition ContextとTransport

### 9.1 再生操作を区別する

同じ三角形のPlayで異なる意味を曖昧にしない。

| 操作 | 意味 |
|---|---|
| Asset Preview | Asset単体をEvent logicなしで鳴らす |
| Event Trigger | 新しいEvent InstanceをPostする |
| Transport Play | Timelineをplayheadから再生する |
| Release Instance | Hold / sustain中のinstanceをreleaseする |
| Stop Instance | 選択instanceを停止する |
| Stop All | editorが生成した全preview voiceを停止する |

Event Triggerを連打しても前instanceを自動停止しない。Voice Limit、Random、Virtualizationを正しく試験できる必要がある。

### 9.2 Audition Context

次を一つの明示的なcontextとして扱う。

- Local / connected target
- platform profile
- locale
- State、Switch、Parameter
- listener / emitter位置と向き
- random seed
- original / converted media
- output device
- music transition request
- selected Scenario

選択Eventが実際に参照するGame Syncだけを自動表示する。

~~~text
Speed       [ 4.2 m/s ───────── ]
Surface     [ Metal ▼ ]
Combat      [ ON ]
Distance    [ 12.4 m ]
~~~

All Game SyncsはAdvancedに折り畳む。値変更時は影響したContainer、Property、Curveを短時間highlightする。

### 9.3 PinとPreset

- 標準ではprimary playable selectionに追従。
- Pinすると別objectを選んでも試聴対象を保持。
- Parameter、State、Switch、locale、3D位置、seedをpreset保存。
- projectに共有するScenarioと、個人sessionの一時presetを区別。
- context resetは一操作で行い、何がdefaultへ戻るかtooltipで示す。

### 9.4 Test Pad

SFX用:

- Single
- Hold / Release
- Burst
- Trigger rate / rate sweep
- count
- fixed / runtime seed

Music用:

- Play from section
- request destination / trigger
- advance next beat / bar
- simulate parameter ramp
- reset transport

同時にactive instance、real / virtual voice、selected random entry、switch branch、current parameter、peak、output busを表示する。

### 9.5 Scenario

試聴手順を再現可能なScenarioとして保存する。

~~~text
0.0s  Surface = Grass
0.0s  Speed = 1.0
0.0s  Trigger Footstep every 500 ms
2.0s  Speed ramp to 5.0
4.0s  Surface = Metal
5.0s  Move source from 2 m to 30 m
~~~

記録対象:

- Event trigger / stop
- Music transition request
- Parameter、State、Switch
- 3D pathとlistener movement
- locale / platform
- random seed

ScenarioはProfiler Capture付きで実行でき、手動試聴と回帰試験に同じデータを使う。

---

## 10. Asset ingest、Browser、Waveform

### 10.1 Import経路

- OSからAsset BrowserへDrop
- OSからEvent CanvasまたはMusic Trackへ直接Drop
- Import Assets command
- DAW exportからReplace
- CSV / manifestによる大量登録
- 既存AssetのSource Replace

Event Canvasへ直接Dropした場合、ImportとEvent配置を一つのcompound commandにする。

### 10.2 Import Sheet

Drop直後に下から軽量なsheetを開く。

| 項目 | 内容 |
|---|---|
| Destination | managed asset folder |
| Name | 作成されるlogical name |
| Duplicate | hash一致、名前一致、既存variant |
| Format | sample rate、bit depth、channel |
| Duration | 秒数またはmusical length |
| Loudness | LUFS-I、peak、true peak |
| Metadata | BWF、iXML、loop、marker、UCS |
| Encoding | platform preset |
| Action | New、Replace、Reuse、Skip |

Import開始前はファイルを変更しない。Cancel時にprojectと元ファイルへ副作用を残さない。標準は再現可能なmanaged領域へcopyし、external referenceはAdvanced optionとして切断riskをbadge表示する。

### 10.3 非同期解析

Import後にbackgroundで生成する。

- multi-resolution waveform peak cache
- spectrogram thumbnail
- loudness / true peak
- DC offset
- head / tail silence
- transient候補
- loop seam候補
- duplicate hash
- estimated build size
- channel layout
- metadata index

解析完了を待たず、配置と試聴を開始できる。

### 10.4 Asset Browser

Tree、List、Waveform Gridを切り替える。行またはcardにはwaveform thumbnail、duration、channel、loudness、tag、使用数、Bank、encoding、missing / dirty / unbuilt / localized状態を表示できる。

- clickは選択。
- SpaceはAsset単体preview。
- Event Triggerとの違いをTransport labelへ表示。
- unused、duplicate、missing、locale、referenceで検索。
- 検索結果はBulk Editへ渡せる。

### 10.5 Waveform Document

非破壊操作:

- trim、slip、fade in / out
- loop range、loop crossfade
- marker、region、transient
- channel audition / polarity / downmix preview
- gain、normalization metadata
- zero crossing snap
- sample、ms、frame、beat timebase
- original / converted比較

表示:

- waveformはzoom levelに応じたLOD。
- optional spectrogram。
- selectionのsample精度数値。
- loop seamの前後overlay。
- linked Event / Music usage。

destructive processはEditor本体に入れず、external editorへOpen、処理後はSource Replaceとして取り込む。

### 10.6 Source Replace

Asset IDを維持し、referenceを切らない。commit前に次を比較する。

- 新旧waveform
- duration差
- channel / sample rate差
- loop / marker消失
- loudness差
- 影響するEvent / Music数
- platform / Bankへの影響

元versionへrollbackできるようにする。

---

## 11. 効果音: Semantic Event Canvas

### 11.1 基本方針

効果音の中央Editorは、自由配線Node GraphでもDAW型Timelineだけでもない。**時間を持つLayerと、意味が明確なContainer Blockを組み合わせる。**

- 横軸は時間。
- 縦方向はLayer。
- Random、Sequence、Blend、Scatter、Switchは名前と挙動を持つBlock。
- Containerを開くと同じDocument内でplaylist / mappingを編集。
- 選択Propertyは右Inspector。
- Eventが使うGame SyncはAudition Contextへ自動表示。
- 実行結果は同じEventへ紐づけてTraceする。

### 11.2 Compose View

~~~text
Event名 / Breadcrumb / Route / 2D・3D / Bank / Diagnostics
────────────────────────────────────────────────────────
Parameter・State・Switch dependency strip
────────────────────────────────────────────────────────
Layer 1  [Random Container────────────────────────]
Layer 2       [Single: Mechanical Tail────────────]
Layer 3             [Scatter: Shells──────────────────]
────────────────────────────────────────────────────────
Time ruler / Playhead / Marker / Voice estimate
────────────────────────────────────────────────────────
選択ContainerのPlaylistまたはMapping  [必要時だけ展開]
~~~

Event headerに常時置くもの:

- Event名、Runtime ID
- Breadcrumb
- output Bus
- 2D / 3D
- Bank
- Error / Warning数
- trigger / stop / loop state
- references
- Event内検索

Build、connection、P4 global stateをEvent名より大きくしない。

### 11.3 Event内View

| View | 用途 |
|---|---|
| Compose | Layer、時間配置、Container。標準 |
| Parameters | RTPC、Mapping、Automation |
| Spatial | Attenuationと3D試聴 |
| References | Uses / Used By |
| Test | Game SyncとScenario |
| Profile | 選択Eventに絞った実行履歴 |

別workspaceへ移動せず、同じEvent contextを維持する。

### 11.4 Template

新規作成時だけ次を提示する。作成後は全て通常Eventであり、template固有のhidden behaviorを持たない。

- One Shot
- Variations
- Layered Impact
- Loop + Intro / Outro
- Parameter Blend
- Ambient Scatter
- Switch Variations
- Localized Dialogue
- Blank

### 11.5 Drag & Drop

| Drop先 | 結果 |
|---|---|
| 空Event | Single Instrument |
| Timeline空き位置 | その時刻にSingle Instrument |
| Layer header | そのLayerへ追加 |
| Random / Sequence playlist | candidate追加 |
| 既存Single | Replace、Add Layer、Wrap in Randomを選択 |
| Switch cell | label branchへ追加 |
| Blend axis | parameter範囲へ配置 |
| Bus | route変更 |

複数Assetを空EventへDropした場合は無言で解釈しない。

- Variations / Random
- Layer All
- Sequence
- Scatter
- Parameter Blend

filename規則から候補を推薦できるが、自動確定しない。Drop中はCreate Random Container with 8 assetsのように結果を文章でghost表示する。全Drag操作にContext MenuまたはCommand Paletteの同等経路を用意する。

### 11.6 Container navigation

Containerを巨大treeとして全展開しない。double clickまたはEnterでそのContainerへfocusし、Breadcrumbで親へ戻る。Overview mini-mapは深いnest時だけ表示する。

例:

~~~text
Footstep
└ Switch: Surface
  ├ Grass
  │ └ Random: No Repeat 2
  ├ Metal
  │ └ Random: No Repeat 2
  └ Water
    └ Random: No Repeat 1
~~~

---

## 12. SFX Container仕様

### 12.1 Random

playlist row:

- waveform
- Asset / Event名
- weightと正規化後確率
- individual gain / pitch
- cooldown
- enabled
- last played

setting:

- Random / Shuffle Bag
- repeat avoidance count
- scope: Trigger、Event Instance、Game Object、Global
- reset条件
- fixed seed / runtime seed
- empty / disabled candidateの扱い

TestにはTrigger 10 / 100 / 1000、recent history、selection histogram、fixed-seed replayを用意する。全weight 0、No Repeatが候補数以上などはBlock上にwarningを出す。

### 12.2 Sequence

- playlist drag reorder
- Once / Loop / Playlist
- Forward / Reverse / Ping-pong
- triggerごとに次へ進む / 一trigger内で連続
- reset scope
- gapとrandom range
- crossfade
- end behavior
- stop時のposition保持

次に再生されるentryをoutline表示する。

### 12.3 Layer

- offset、trim、slip、fade、loop
- gain / pitchとrandom range
- mute / solo
- output
- condition
- group edit

playhead位置の推定voice数と、Event全体のworst-case voice数を表示する。銃声のOnset、Body、Mechanical、Tail、Shellなどを時間関係のまま構成できる。

### 12.4 Blend

標準は一次元Parameter Blend。

~~~text
RPM
0          2000         4000         6000
Idle ───────╲
             Low ───────╲
                         High ───────────
~~~

- active range
- crossfade range
- curve shape
- gain compensation
- hysteresis
- gap / overlap
- current runtime value

gapは無音区間、過剰overlapはvoice増加として診断する。二次元Blendは後続機能とし、標準画面を複雑化させない。

### 12.5 Scatter

Containerを開くとplaylistとSpatial Previewを並べる。

- Continuous / Burst
- spawn count、interval min / max、density
- maximum active spawns
- volume / pitch / start-offset jitter
- Point、Circle、Sphere、Box
- radius / height / position jitter / minimum distance
- source / listener follow
- stop / fade behavior
- seed

preview中は生成位置をdotで残し、playing、virtual、finishedを色だけでなく形とlabelでも区別する。unlimited loopとunlimited spawnの組合せ、voice threshold超過はErrorまたはWarning。

### 12.6 Switch

Switch Matrixでlabelとbranchを表す。

| Surface | Branch | Fallback |
|---|---|---|
| Grass | Random: Grass 01–08 | Default |
| Metal | Random: Metal 01–06 | Default |
| Water | Random: Water 01–05 | Default |
| Snow | Unassigned | Default |

cellへAsset、Event、ContainerをDropできる。current labelと実行されたbranchをhighlightし、未割当labelとfallbackなしをその場で診断する。

### 12.7 Voice

Inspectorの専用section:

- priority
- max instances
- scope: Event、Game Object、Global、Group
- retrigger cooldown
- steal: Oldest、Newest、Quietest、Farthest、Lowest Priority
- Reject New / Stop Existing
- virtualize / continue timeline / freeze / retrigger
- below-threshold behavior
- stop fade
- voice-limit group
- estimated voices per trigger
- worst-case concurrent voices

Burst Testから、どのvoiceがreject、steal、virtualになったかをinstance単位で確認できる。

---

## 13. 音楽: Interactive Music Editor

### 13.1 基本方針

Music画面はDAWではない。目的は曲を録音・制作することではなく、**ゲーム中にSectionをどう再構成し、いつ、なぜ遷移するかを設計すること**である。

中心resourceはMusic Sequenceとし、Document内に次のViewを持つ。

| View | 目的 |
|---|---|
| Flow | SectionとTransitionの全体構造 |
| Section | 一Sectionのtrack、region、tempo、marker |
| Rules | 条件、priority、queue、fallbackの表 |
| Mix | Stem roleとeffective gain |
| Test | Scenario、現在位置、遷移理由 |
| Profile | 実行されたsection / transition trace |

### 13.2 Music Sequence model

~~~text
Music Sequence
├ Parameters / States
├ Track Roles
├ Sections
│ ├ Tempo / Meter
│ ├ Entry / Exit / Loop / Sync Markers
│ └ Tracks / Items
├ Transitions
├ Stingers / Bridges
└ Audition Scenarios
~~~

Track RoleはSectionをまたいで共有する。例: Drums、Bass、Harmony、Melody、Percussion、Stinger。ItemはAudio、MIDI、Trigger、Subsequenceを取る。

### 13.3 Flow View

Section nodeとTransition edgeだけを扱う制約付きgraphとする。任意DSP nodeや汎用programming nodeを置かない。

- nodeはSection名、bar数、tempo / meter、loop、warning、stem概要を表示。
- edgeはtrigger、schedule、destination、priority、warningを表示。
- dragでedge作成後、Transition Composerを開く。
- start / endを明示。
- keyboard操作できるlist fallbackを常設。
- graph layoutは手動位置とauto-layoutの両方。

複雑な曲でもFlowがrouting spaghettiにならないよう、同じ条件を持つedgeのgroup化、filter、focus pathを提供する。

### 13.4 Section View

縦構成:

1. Tempo / Meter lane
2. Logic lane: Entry、Exit、Sync、Loop、Transition marker
3. Track Role lanes
4. Item / Region

時間表示はbar.beat.tickを標準とし、PPQは960。seconds / samples表示へ切り替えられるが、音楽編集のprimary timebaseはmusical time。

操作:

- move、trim、slip、fade、duplicate
- snap: beat、bar、marker、transient、region edge
- phase-locked stem group
- mute / solo / arm audition
- loop region
- time selection
- item property quick edit

**authored loop**と**audition loop**は別状態として視覚的に区別する。試聴範囲を変更してもruntime loop定義を書き換えない。

### 13.5 Stem Import Review

複数stemをDropしたときは次を表で確認する。

| File | Role | Length | BPM | Downbeat | Bars | Status |
|---|---|---:|---:|---:|---:|---|

- 長さ、sample count、downbeat、markerの一致を検証。
- phase lock可能な組を提案。
- BPM推定は提案に留め、確定値と区別。
- 自動time-stretchを無言で行わない。
- mismatchはimportを妨げず、section上にdiagnosticを残せる。

### 13.6 Tempoとtimebase

- Tempo / Meter mapはSectionの論理時間を定義。
- Audio itemはmusical lockまたはabsolute lockを選べる。
- tempo変更時に何がstretch、move、unchangedになるかghost表示。
- stretch algorithmとqualityは明示的Property。
- markerはmusical positionとsource sample positionの関係を説明可能にする。

### 13.7 Transition Composer

Source、optional Bridge / Stinger、Destinationを一画面で確認する。

| Group | Property |
|---|---|
| Trigger | Event、Parameter condition、State、manual request |
| Schedule | Immediate、Next Beat、Next Bar、N Bars、Marker、Exit、Region End、Custom |
| Destination | Entry、Marker、relative beat、random entry |
| Alignment | Keep phase、match beat、reset phase |
| Audio | crossfade、tail、bridge、stinger |
| Arbitration | priority、queue、cancel、minimum dwell、cooldown |
| Choice | probability、fallback、failure behavior |

previewはSource末尾、遷移、Destination先頭を十分な文脈付きで再生する。transition handleをdragしてもscheduleの意味を文章で表示する。

### 13.8 Rules View

ruleは読みやすい表またはmatrixにする。

~~~text
When Combat == true
From Exploration.*
Request Battle_A
At next bar
Priority 80
Minimum dwell 2 bars
Fallback Battle_Loop
~~~

- priority conflict
- always false / always true condition
- unreachable section
- transition cycle
- no fallback
- dwell / cooldownで実行不能

をincremental診断する。rule reorderが実行順へ影響する場合は明示する。

### 13.9 Parameter layer

Intensityなどの連続値でStemを制御する場合、各Track Roleのactive range、crossfade、hysteresis、debounce、minimum dwellを同じMapping Viewへ表示する。

Parameter値を動かすと、current section、active stem、effective gain、選択rule、予定遷移時刻が同期する。

### 13.10 Music Auditionと説明可能性

Transport近くに次を表示する。

- current section
- bar.beat.tick
- active Track Roles
- pending request
- selected transition rule
- scheduled execution time
- destination
- queue

Why did not transitionを開くと、候補ruleごとに評価を示す。

~~~text
Rule: Exploration → Battle_A
Condition Combat == true        PASS
Source matches Exploration.*    PASS
Minimum dwell 2 bars            FAIL: 1 bar 2 beats elapsed
Result                          WAIT
~~~

音が切り替わらない時に、Logを読む必要をなくす。

---

## 14. MIDI Editor

MIDIはゲーム音楽とEvent controlに必要な範囲へ限定する。

### 14.1 View

- piano roll
- velocity
- CC lane
- pitch bend
- aftertouch
- program / articulation event
- marker / trigger lane
- quantize grid

### 14.2 操作

- note move、resize、duplicate、multi-select
- velocity scale / offset
- quantize strength
- transpose
- legato
- deterministic humanize with visible seed
- channel / output instrument assignment

PPQ 960をcanonicalとし、bar / beat / tickとabsolute timeを相互表示する。unsupported MIDI eventは失わずread-only表示またはdiagnosticにする。Preview stop、seek、loopでAll Notes Offを保証する。

完全なnotation、recording、comping、MPE editor、deep articulation authoringは初期scope外。

---

## 15. Parameter、State、Switch

作成dialogでは技術語だけでなく目的から案内する。

| 作りたい挙動 | Object |
|---|---|
| SpeedやRPMへ連続追従 | Parameter |
| SurfaceやWeapon Typeで分岐 | Switch |
| Combat、Pause、Underwaterで広域変更 | State |

### 15.1 Parameter Mapping

型:

- Continuous
- Integer / Discrete
- Labeled
- Built-in: Distance、Azimuth、Elevation、Speedなど

Property横のDriver buttonまたはParameterのDropでMappingを作る。

表示:

- input range、unit、default
- Local / Global / Game Object scope
- curve
- current value cursor
- runtime min / max history
- smoothing / seek
- clamp / extrapolate
- 複数Property overlay
- curve point table

Simulation中はcurve cursor、Inspector effective value、音、Meterを同期する。Renameはreference-safeに行う。

### 15.2 Switch Matrix

- rowがlabel。
- cellへAsset / Event / ContainerをDrop。
- multi-label assign、copy / paste。
- default / fallback。
- current labelとactual branch。
- empty mapping diagnosis。

### 15.3 State Override Table

Stateでは変更したPropertyだけを表示する。

| State | Target | Property | Override | Transition |
|---|---|---|---:|---|
| Underwater | SFX Bus | LPF | 1200 Hz | 300 ms |
| Underwater | Weapons | Volume | -4 dB | 200 ms |
| Pause | Master | Volume | -12 dB | 100 ms |

継承値を全cellへ複製しない。State間conflict、transition curve、priorityを同じ表で扱う。

---

## 16. Routing、Mixer、DSP、WebCLAP

### 16.1 Compact Routing

Event headerにSignal Path chipを表示する。

~~~text
Footstep → SFX/Character → SFX → Master
                         ↘ Reverb  -12 dB
~~~

chipを押すとdrawerを開き、Output Bus、User Send、Game-defined Send、Pre / Post、channel format、effect、current meter、inherited routeを示す。

EventをBusへDropするとroute変更。子への影響数をcommit前に表示する。Bus cycleはDrop時点で拒否する。

### 16.2 Mixing Desk

strip:

- name、color / icon
- input / output route
- gain、pan、mute、solo
- peak、RMS、LUFS
- sends
- effect slots
- voice / CPU / memory indicator
- automation / State override badge

複数選択時はabsolute setとrelative offsetを明確に分ける。strip数が多い場合はvirtualizeし、meter更新とUI layout更新を分離する。

### 16.3 DSP Graph

ここではGraphを使う。nodeはeffect、send、split、merge、meter、output。portはchannel formatを持つ。

- 不正channel connectionは接続前に説明。
- feedback / cycleはcapabilityに応じて拒否または明示delayを要求。
- signal flowを左から右へ統一。
- bypass、wet / dry、latency、CPUをnode上に表示。
- Inspectorで正確な数値編集。
- Graph操作のkeyboard / list fallbackを用意。

### 16.4 WebCLAP

- Plugin UIは選択slotの専用panelまたはfloating windowで開く。
- Inspectorに無関係なWebViewを常駐させない。
- Generic parameter UIを必ず用意し、Plugin UIが壊れても編集可能にする。
- WebView process、permission、network、file accessを隔離。
- UI assetはEditor-only。Bankには実行assetとnormalized metadataだけを含める。
- Plugin crashはEditor全体を落とさず、slotへcrash stateとrestartを表示する。

---

## 17. Spatial Editor

Inspectorだけでなく中央に専用previewを持つ。

### 17.1 表示

- top-down view
- elevation view
- source、listener、orientation / cone
- min / max distance
- attenuation curve
- spread / wideness
- Doppler
- occlusion / obstruction
- reverb send
- multi-listener
- output format

Attenuation GraphにVolume、LPF / HPF、Reverb Send、Spread、Priorityをoverlayできる。sourceまたはlistenerをdragするとDistance、built-in Parameter、curve cursor、実音、Meterが同期する。

pathを描いた移動試聴を可能にし、速度からDopplerも検証する。

診断:

- 3DなのにAttenuationなし
- Min > Max
- multichannel sourceの不適切な3D化
- platform非対応channel / object format
- routing bypass
- max distance外でも不要stream継続

---

## 18. LocalizationとDialogue

Event Logicをlocaleごとに複製しない。Logical Asset Slotへlocale variantを紐づける。

~~~text
Line ID: VO_CH01_00124
Event: VO/Chapter01/Warning
├ ja-JP → ja/00124.wav
├ en-US → en/00124.wav
└ fr-FR → Missing → fallback en-US
~~~

Localization Table:

- Line ID
- speaker
- text
- emotion / direction
- locale
- take
- duration
- loudness
- approval
- missing / fallback
- Bank
- lip-sync / marker status

上部contextでlocaleを切替え、同じEvent logicのvariantだけを差し替えて試聴する。duration差がTimelineやmarkerへ影響する場合はwaveform overlayとwarningを表示する。

fallbackは明示設定し、fallback再生中はTransportとAsset rowへ表示する。無言で別言語へ切り替えない。大量台詞はCSV / manifest importに対応し、runtime選択が必要なものはExternal / Programmer Instrumentとplaceholder auditionを持つ。

---

## 19. ReferencesとBulk Edit

### 19.1 References

どのResourceからでも次へ移動できる。

- Uses
- Used By
- Bank inclusion
- Runtime / API reference
- nested Event parent / child
- Asset users
- Parameter / State / Switch users
- source owner

標準はListとし、Graphは複雑な関係を調べる時だけ開く。行には「どのPropertyまたはEntryが参照しているか」を出す。

~~~text
Event/Weapon/Rifle
  Random Container Entry 4 → Rifle_04.wav

Event/UI/Inventory
  Command Instrument → Snapshot/MenuOpen
~~~

削除:

- referenceなしは通常のUndo可能なlogical delete。
- inbound referenceありは通常削除を拒否。
- Replace all references、Remove references、Delete dependents、Cancelを影響一覧付きで提示。
- Assetの物理file削除は別commandとし、OS Trashへ移す。

### 19.2 Bulk Edit Table

複数選択または検索結果からOpen in Tableを実行する。

Column Preset:

- Core
- Voice
- Routing
- Spatial
- Encoding
- Bank
- Localization
- Custom

異なる値はMixedとし、最初のobjectの値で上書きしない。

Bulk operation:

- Set
- Offset
- Scale
- Clear Override
- Set Inheritance
- Copy / Paste selected properties
- Assign Bus / Bank / Category
- deterministic randomize
- Rename
- Replace Reference

commit前に対象数とsemantic diffを確認する。

~~~text
Apply -2 dB offset to 248 Events
214 local values changed
31 inherited values become overrides
3 locked objects skipped
~~~

一度のUndoで全変更を戻せる。大量rowでもvirtualized table、column pin、filter、paste previewを使う。

---

## 20. BankとBuild

### 20.1 Bank Document

Bankは巨大Build buttonではなく、Runtime packageの内容を理解・調整するDocumentである。

表示:

- export root
- dependency closure
- included / excluded object
- media variant
- memory、streaming、compressed size推定
- language / platform差
- duplicate media
- unresolved reference
- build revision
- last successful artifact

Tree、flat list、treemap相当のsize visualizationを切り替えられる。ただし正確な数値比較は常にtableで確認できる。

### 20.2 Inclusionの説明

各itemについて、なぜBankに入るかを追跡できる。

~~~text
Footstep_Metal_04.wav
Included by MainGameplay
via Event/Player/Footstep
via Switch Surface/Metal
variant desktop-ja
~~~

manual include、reference closure、locale fallback、shared media、platform ruleを区別する。

### 20.3 Build UX

- selection-aware Build Current Bank
- Build Changed
- Build All
- Validate Only
- Rebuild Media
- CLI commandのcopy

Build drawerはstage、duration、cache hit、warning / error、artifact pathを構造化表示する。通常は折り畳み、失敗時だけsummaryを出す。

Error rowからResource、Container Entry、Property、source locationへ直接移動する。compiler textをそのまま貼るだけにしない。

### 20.4 EditorとCLIの一致

- 同じprofile、source revision、compiler version、plugin version、targetを明示。
- Editor build結果とcargo auralia buildの差を許さない。
- stale preview / stale Bankを対象近くにbadge表示。
- source未flush、conflict、missing inputがあるBuildは理由を示してpreflightで停止。
- Build中もauthoringを可能にし、snapshot revisionに対してBuildする。

---

## 21. Live、Profiler、Problems、Log

### 21.1 LocalとRemoteの共通Capture

Local ScenarioとRemote Game Captureは同じdata modelとProfiler UIで表示する。

track:

- Event instances
- Music sections / transitions
- voice lifetime
- Parameter / State / Switch
- Bus level
- CPU
- memory
- streaming I/O
- real / virtual voice
- runtime command
- Bank load / unload
- 3D distance

Captureはfilter、bookmark、range selection、comparison、exportを持つ。大量eventはlevel-of-detailとvirtualizationで表示する。

### 21.2 Live接続

接続状態はcompact target selectorへ表示し、画面全体を占有しない。

状態:

- Disconnected
- Connecting
- Connected / Observe
- Connected / Drive Remote
- version mismatch
- permission denied
- degraded / packet loss

Observeはread-only。ゲームへParameterやTriggerを送るにはDrive Remoteを明示的に有効化し、target名と安全badgeを常時表示する。

### 21.3 Live Tuning

- authoring valueとLive overlay valueを区別。
- Effective valueの内訳をInspectorに表示。
- Capture Live Changesで差を収集。
- Commit to SourceはChange Reviewとexpected revisionを通す。
- Discard Overlayでsourceは変えない。
- reconnect時に古いoverlayを自動適用しない。

### 21.4 Event Trace

Profilerのinstanceを選ぶと実行根拠を人間向けに表示する。

~~~text
Post Event: Footstep
→ Switch Surface = Metal
→ Random roll 0.382
→ Metal_04 selected, weight 2/12
→ State Combat: Gain +1.5 dB
→ Parameter Speed 4.2: Pitch +83 cent
→ Route SFX/Character
→ Voice became Virtual at 18.4 m
~~~

Open in AuthoringでEvent、Container、Entry、Propertyへ直接移動する。

答えられるべき質問:

- なぜ鳴らなかったか。
- なぜ止まったか。
- なぜVirtualになったか。
- なぜこのVariationが選ばれたか。
- なぜこのBusへ出たか。
- どのState / Parameterが値を変えたか。
- なぜMusic Transitionが待機・却下されたか。

### 21.5 Problems

incremental diagnosticsを対象近くとProblems drawerへ出す。

| Domain | 代表例 |
|---|---|
| Asset | missing、duplicate、unsupported format、clipping、stale encoding |
| Event | empty、weight 0、invalid no-repeat、unreachable entry、infinite voice |
| Music | unreachable section、invalid sync、stem length mismatch、no fallback |
| Game Sync | unused parameter、unassigned switch、state conflict |
| Voice | budget超過、priority inversion、virtual behaviorなし |
| Routing | outputなし、cycle、channel mismatch、silent route |
| Spatial | attenuationなし、range矛盾、platform非対応 |
| Localization | locale欠落、意図しないfallback |
| Bank | unassigned、closure error、memory / streaming budget超過 |

Severity:

- Error: Buildまたは実行を壊す。
- Warning: 実行できるが高確率で意図と異なる。
- Info: 改善候補。

row選択でobjectだけでなく原因Propertyへfocusする。安全に自動修正できる場合だけQuick Fixを出す。

### 21.6 Log

- Human-readable message、time、severity、subsystem、object link。
- warning / errorを優先し、通常は折り畳む。
- repeated messageをgroup化。
- raw protocol dataやJSONはDeveloper ViewまたはExportへ隔離。
- Clearは表示filterであり、必要なdiagnostic evidenceを破棄しない。
- Build LogとRuntime Logを混同しない。

---

## 22. Interaction specification

### 22.1 Pointer

- single click: select
- double click: open / focus container
- right click: context menu without unexpectedly clearing a valid multi-selection
- middle dragまたはSpace+drag: pan
- wheel: vertical scroll
- Shift+wheel: horizontal scroll
- Ctrl/Cmd+wheel: zoom where meaningful
- label drag: numeric scrub
- handle drag: exact time / value tooltip

drag中はghost、snap target、result sentence、invalid理由を表示する。赤色だけでvalidityを伝えない。

### 22.2 Drag & Dropの共通契約

すべてのDropは次を計算する。

~~~text
Drag payload
Drop target
Modifier keys
Expected revision
Capability check
Semantic operation preview
Validation / impact
~~~

Drop前に何が起きるかを文章で示す。曖昧な複数Assetはchooserを出す。Alt / Optionはduplicate、Ctrl/Cmdはcopyなど、platform慣例に合わせ、tooltipで現在の操作を表示する。

### 22.3 Keyboard

既定shortcutはcustomize可能。OS標準を尊重する。

| Command | Default |
|---|---|
| Quick Open | Ctrl/Cmd+P |
| Project Search | Ctrl/Cmd+Shift+F |
| Command Palette | Ctrl/Cmd+Shift+P |
| Undo / Redo | Ctrl/Cmd+Z / Shift+Ctrl/Cmd+Z |
| Save / Flush | Ctrl/Cmd+S |
| Document switch | Ctrl/Cmd+Tab |
| History | Alt+Left / Right |
| Play / Pause | Space |
| Stop | Shift+Space |
| Trigger Event | Enterまたはassignable key |
| Stop All Preview | Escを二回、または専用command |
| Focus Selection | F |
| Rename | F2 |
| Delete | Delete、confirmationはimpact依存 |
| Zoom to fit | Home |

Spaceはtext field編集中にTransportへ奪われない。現在のfocus scopeとshortcut targetをstatus barへ一時表示できる。

### 22.4 Focus model

- keyboard focus rectangleを消さない。
- panel間はF6 / Shift+F6。
- Tabはpanel内部の主要controlを論理順に移動。
- tree / table / timeline / graphのfocusとselectionを分離して扱う。
- modal dialogを最小化し、sheetやnon-modal reviewを優先。
- modal中でもStop All Previewは働く。

### 22.5 Context menuとCommand Paletteの同等性

Dragだけでしかできない操作を作らない。TimelineへAssetを置く、ParameterをPropertyへbindする、Busへrouteする、Switch labelへassignする操作はkeyboard / menu経路を持つ。

### 22.6 誤操作防止

- invalid値はcommitしないでその場で説明。
- broad changeは影響数を表示。
- reference付き削除は拒否。
- physical file deleteはTrash。
- Source Replaceはversionとimpactを保持。
- source-control lockを変更前に確認。
- remote game操作はDrive Remoteを明示。
- compound actionに意味のあるUndo label。
- destructive confirmationは「本当に？」ではなく対象、結果、回復方法を示す。

---

## 23. AccessibilityとLocalization

### 23.1 Accessibility基準

目標はWCAG 2.2 AA相当のdesktop interactionと、platform accessibility APIへの適切な公開。

- 色だけに依存しない。
- contrastをtheme tokenで検証。
- minimum text sizeと200% UI scale。
- high contrast theme。
- screen reader向けname、role、state、value、relationship。
- reduced motion。
- animationなしでも状態変化が分かる。
- mouse、keyboard、context menuの同等経路。
- numeric propertyは直接入力可能。

### 23.2 Custom Canvas

Timeline、Flow、DSP Graph、Waveformは一枚の画像としてaccessibility treeへ出してはならない。

- Track、Region、Node、Edge、Marker、Handleをlogical childとして公開。
- current position、selection、duration、valueを読み上げ。
- list / table fallbackを提供。
- keyboardでmove、resize、connect、reorder。
- zoomに関係なくfocus itemを見失わない。

### 23.3 言語と文字入力

- 日本語IME compositionを途中commitしない。
- resource名、検索、commentでUnicode normalization方針を統一。
- UI text expansion 30%を想定。
- date、decimal、unit、shortcut表記をlocale化。
- audio objectのstable IDはlocalized display nameから独立。

---

## 24. Visual design system

### 24.1 方針

ダークテーマは目的ではなく、長時間の高密度作業を支える一選択肢である。Light、Dark、High Contrastを同じsemantic tokenから生成する。

### 24.2 Hierarchy

視覚重量の順:

1. 選択中の編集対象とplayhead
2. primary controlsとactive value
3. local diagnostic
4. navigation / metadata
5. global status

Build、connection、branding、WebCLAP previewが選択objectより目立たない。

### 24.3 Token

- color: surface、border、text、selection、focus、error、warning、info、playing、virtual、inherited、live override
- typography: UI、numeric tabular、timecode、code / ID
- spacing: compact、comfortable
- row height: compact 24–28 px、comfortable 32–36 px
- radius: 小さく一貫
- elevation: floating panel、sheet、drag ghostに限定
- animation: 120–180 ms程度、transport / meterは別

### 24.4 Status表現

同じ色を複数意味に流用しない。PlayingとSelected、WarningとDirtyを区別する。icon + label / tooltip + accessible textを併用する。

### 24.5 Audio向け数値

- dB、Hz、ms、beatなど単位を揃える。
- meterとproperty valueで同じ色scaleを使わない。
- signed valueとdefault / unity pointを明示。
- random rangeは中心値と幅の両方を数値表示。
- curveはcontrol point tableからも編集可能。

---

## 25. Performanceと大規模Project

### 25.1 Reference workload

設計・試験の基準を次に置く。

| 項目 | 規模 |
|---|---:|
| Resource | 100,000 |
| Audio / MIDI Asset | 20,000 |
| 一DocumentのRegion / Block | 2,000 |
| 長尺Asset | 2時間 |
| Meter channel | 256 |
| Capture event | 1,000,000 |
| Bulk Edit row | 50,000 |

### 25.2 UX SLO

| 操作 | 目標 |
|---|---:|
| indexed search p95 | 100 ms以内 |
| cached selection反映 p95 | 100 ms以内 |
| cold document summary p95 | 250 ms以内 |
| drag / scroll / playhead | 60 fpsを維持 |
| UI command→preview engine enqueue p95 | 20 ms以内 |
| first usable project view | 3秒以内を目標 |
| source command journal | gesture終了から100 ms以内 |
| source flush | 750 ms debounce、最大5秒 |

audio device latencyは別途表示し、UI latencyと混ぜない。

### 25.3 実装上の要件

- tree、table、mixer strip、capture trackをvirtualize。
- waveformはmulti-resolution peak pyramid。
- timeline / graphはviewport culling。
- search、analysis、build、source parseをbackground task化。
- GUI threadで8 msを超える同期queryを原則禁止。
- meterはaudio-rate dataを描画rateへdownsampleし、256 channel全更新でlayoutを再計算しない。
- selection responseはsummaryを先に出し、重いanalysisをprogressiveに追加。
- cancellation tokenで古いselection / search taskを中止。
- profilerはcolumnar / paged read modelを使い、全eventをUI object化しない。

---

## 26. UI技術選定

### 26.1 推奨

UXを最優先する第一候補は、次の構成とする。

~~~text
Qt 6 Widgets / C++ UI
├ Native Menu / Shortcut / Dialog
├ QMainWindow + Qt Advanced Docking System
├ QTreeView / QTableView + QAbstractItemModel
├ Custom QWidget / QPainter based Canvas
├ QAccessible implementation
└ QWebEngineView: isolated WebCLAP UI only
                │
        narrow typed bridge
                │
Rust Editor Core
├ Authoring Domain / Source Model
├ Semantic Command / Undo / Recovery
├ Search / Index / Validation
├ Compiler / Bank
└ Preview Runtime / Profiler
~~~

**第一推奨: Qt 6 Widgets + Qt Advanced Docking System + 薄いC++ UI層 + Rust Editor Core**

理由は、Auraliaが高密度Tree、Property Table、精密Timeline、複数Window、Dock、IMEを日常的に使うdesktop制作ツールだからである。QtのQMainWindowはDock stateの保存・復元を持ち、Model / Viewは巨大Tree・Tableのlazy modelに向く。Custom canvasとnative input、multi-monitor、accessibility APIを同じdesktop framework内で設計できる。

QtのWidgetをRust bindingから一つずつ操作する構成にはしない。Widget、Qt Model、GUI threadはC++側が所有し、RustとのbridgeはEditorService、Query、Command、Patch、Eventへ限定する。

参考:

- [Qt QMainWindow](https://doc.qt.io/qt-6/qmainwindow.html)
- [Qt QAbstractItemModel](https://doc.qt.io/qt-6/qabstractitemmodel.html)
- [Qt Graphics View](https://doc.qt.io/qt-6/graphicsview.html)
- [Qt QAccessibleInterface](https://doc.qt.io/qt-6/qaccessibleinterface.html)
- [Qt WebEngine Overview](https://doc.qt.io/qt-6/qtwebengine-overview.html)
- [Qt Advanced Docking System](https://github.com/githubuser0xFFFF/Qt-Advanced-Docking-System)

### 26.2 UI候補比較

| 観点 | Qt 6 Widgets + ADS | Tauri 2 + React | Avalonia | egui / Slint中心 |
|---|---|---|---|---|
| 高密度desktop UI | 最も成熟 | 実現可能、調整量大 | 良い | custom実装が多い |
| Dock / multiwindow | 強い | libraryとOS差の検証が必要 | 中程度 | 大規模Editorでは不足 |
| 巨大Tree / Table | native model/viewが強い | virtualizationとa11y統合が必要 | 良い | 自前実装が増える |
| Timeline / Waveform | custom widgetで精密 | Canvas / WebGLで良い | custom draw可能 | 描画は強い |
| Accessibility / IME | native widgetが有利 | DOMは強いがWebView差あり | 良い | custom widgetの負担大 |
| Rust連携 | bridgeが必要 | 最も自然 | IPC / FFIが必要 | Rustは自然 |
| WebCLAP UI | isolated WebEngine | WebViewが自然 | WebView追加が必要 | 別hostが必要 |
| License / 配布 | Qt / ADS確認が必要 | 比較的単純 | MIT | framework依存 |
| 初期速度 | Qt/C++経験に依存 | Rust/TS経験を活かせる | C#追加 | 小規模なら速い |
| 長期desktop UX risk | 最も低い | WebView、Dock、Canvas統合risk | 中 | 大規模化risk |

### 26.3 Fallback

Qtの次点は **Tauri 2 + React + Dockview + React Aria + Canvas / WebGL** とする。

次に該当する場合はTauriへ切り替える。

- Qt/C++を継続保守できる人員がいない。
- Qt、ADS、WebEngineのlicense条件が製品方針と合わない。
- Rust bridgeまたは配布pipelineが許容costを超える。
- Web版とのUI code共有がdesktop品質より優先される。
- Qt prototypeが独自Canvasの開発速度または品質gateを満たさない。

Domain CommandとRead Model protocolをUI非依存にするため、FallbackでもRust Coreは維持できる。

### 26.4 採用前の必須prototype

QtとTauriで同じprototypeを作る。見た目のdemoではなく次を通す。

1. 100,000 ResourceのTree、検索、multi-select、rename。
2. 2時間Waveformのzoom / scroll / loop edit。
3. 2,000 Region Timelineのdrag、snap、keyboard、60 fps。
4. 256 Meter strip。
5. 2 monitorへのdock、float、restore、DPI変更。
6. 日本語IMEでrename、search、property input。
7. screen readerでTree、Inspector、Timeline fallback。
8. WebCLAP crash、network deny、Editor継続。
9. Rust Core command、undo、revision conflict。
10. Windows、macOS、Linuxのfocus、shortcut、drag / drop。

Qtを既定候補とし、品質gate達成かつ実装・license costが許容範囲なら確定する。prototypeなしの印象比較で決めない。

### 26.5 License条件

QtとADSはlicense obligationsを実製品のlink、再配布、改変方針と合わせて法務確認する。LGPL要件を満たせない場合はcommercial licenseまたはFallbackを選ぶ。本書は法的判断を行わない。

- [Qt Open Source Licensing](https://www.qt.io/development/open-source-lgpl-obligations)
- [Qt Advanced Docking System license](https://github.com/githubuser0xFFFF/Qt-Advanced-Docking-System)

---

## 27. UIとRust Coreの契約

### 27.1 原則

- UIはProject全体のmutable copyを持たない。
- Queryはpaged / viewport / summary単位。
- Commandはtyped、semantic、revision付き。
- CoreからUIへの更新はdelta。
- 高頻度meter dataと通常domain eventを分離。
- transport方式はUI frameworkへ依存させない。
- UIが閉じてもBuild、source recovery、Runtime integrityを壊さない。

### 27.2 Query API

最低限必要なread model:

~~~text
OpenProject
GetProjectSummary
GetChildrenPage(parent_id, cursor, sort, filter)
SearchResources(query, cursor)
GetSelectionSummary(ids, revision)
GetInspectorSchema(kind, capabilities)
GetPropertyValues(ids, paths, revision)
GetEventViewport(event_id, time_range, lanes)
GetMusicViewport(sequence_id, section_id, time_range, tracks)
GetWaveformTile(asset_id, channel, level, tile)
GetReferences(id, direction, cursor)
GetDiagnostics(scope, cursor)
GetBankClosure(bank_id, profile, revision)
GetCapturePage(capture_id, tracks, time_range, cursor)
~~~

### 27.3 Command API

~~~text
PreviewProperty(command_id, target, value, expected_revision)
CommitProperty(...)
CreateEventFromAssets(asset_ids, interpretation, destination, expected_revision)
MoveRegions(region_ids, delta, snap_result, expected_revision)
CreateTransition(source, destination, rule, expected_revision)
AssignReference(source_path, target_id, expected_revision)
CommitBulk(operations, expected_revision)
Undo(expected_head)
Redo(expected_head)
ImportPlan(files, options)
CommitImport(plan_id, expected_revision)
Build(request, source_revision)
RunScenario(id, target)
~~~

各command result:

~~~text
command_id
accepted / rejected / conflict
new revision
semantic patch
diagnostics delta
affected IDs
undo label
source flush state
~~~

### 27.4 Event stream

- RevisionChanged
- ResourceDelta
- SelectionDataInvalidated
- DiagnosticsDelta
- SourceFlushState
- SourceControlDelta
- PreviewInstanceDelta
- TransportPosition
- MeterFrame
- BuildProgress
- ConnectionState
- CapturePageAvailable
- BackgroundTaskProgress

TransportPositionとMeterFrameはdomain JSON event busへ流さず、shared ring bufferまたはbinary channelで送る。巨大Project snapshotをbridge越しに毎回複製しない。

### 27.5 Bridge

第一候補:

- cxxまたは明示的C ABI。
- Qt GUI threadとRust async / audio threadの境界を固定。
- command / query responseはowned immutable value。
- cancellation、timeout、backpressureを標準化。
- panic / C++ exceptionを境界外へ漏らさない。

CXX-Qtを検討できるが、QWidgets全体のRust bindingとしてではなく、限定bridgeとして評価する。

- [CXX-Qt Book](https://kdab.github.io/cxx-qt/book/)

既存のAxum / WebSocket editor hostはautomation、remote control、Tauri fallback adapterとして維持可能だが、Qt local UIの高頻度data pathをraw JSON WebSocketだけに依存させない。

### 27.6 Session metadata

authoring sourceと分離して保存する。

- open document
- layout / panel geometry
- selection history
- zoom / scroll
- personal favorite
- temporary audition preset
- recovery journal

Project共有が必要なScenario、saved query、shared layoutは明示commandでauthoring/shared configurationへ昇格する。

---

## 28. 代表ワークフロー

### 28.1 WAV一つからOne-shot

1. WAVをObjects BrowserのEvent folderへDrop。
2. Import Sheetでdestinationと重複だけ確認しEnter。
3. AssetとSingle Instrument Eventを一つのcompound commandで作成。
4. 新Eventを中央Composeで開き、InspectorとTransportを連動。
5. EnterでEvent Trigger。
6. Volume、Pitch、Routeを調整しながら即試聴。
7. ProblemsがなければBuild Current Bank。

目標: expertは10秒以内、初回ユーザーも説明書なしで60秒以内に音を鳴らせる。

### 28.2 Surface別Footstep

1. grass、metal、waterの複数WAVをimport。
2. Footstep EventへDropし、Variations / Randomを選択。
3. Wrap in Switchを実行し、Switch Surfaceを指定。
4. labelごとにAsset groupをDrop。
5. RandomのNo Repeat、weight、gain / pitch rangeを設定。
6. Audition Contextへ自動表示されたSurfaceを切替。
7. Burst Testで100回再生し、histogramとvoice limitを確認。
8. Scenarioへ速度、surface change、3D pathを保存。
9. Profilerでselected entryとvirtualization理由を確認。

### 28.3 Layered weapon

1. Onset、Body、Mechanical、Tail、Shellを同じEventへLayer AllとしてDrop。
2. waveformを見ながらoffset、trim、fadeを調整。
3. TailをRandom、ShellをScatterへ変換。
4. Indoor / Outdoor StateでTail sendを変更。
5. worst-case voice、route、attenuationをEvent headerから確認。
6. Burst Scenarioを実行し、voice stealとstreamingをProfilerで確認。

### 28.4 インタラクティブ音楽

1. Music Sequenceを作成。
2. ExplorationのstemsをSectionへDropし、Stem Import Reviewでrole、BPM、downbeat、bar数を確認。
3. loop、entry、exit、sync markerを設定。
4. Battle Sectionを作り、Flowでedgeを作成。
5. Transition ComposerでCombat trigger、Next Bar、Keep Phase、crossfade、minimum dwellを設定。
6. Parameter IntensityをStem rangeへmapping。
7. Test ViewでCombatをON、Intensityをramp。
8. pending request、selected rule、scheduled barを確認。
9. 遷移しない場合はWhy did not transitionで失敗条件を確認。
10. Scenario保存後、Bank Build。

### 28.5 Remote Gameの「鳴らない」調査

1. TargetへObserve接続。
2. Captureを開始し、ゲーム内で問題を再現。
3. Event名、Game Object、time rangeでfilter。
4. 該当Post Eventまたは欠落commandを選択。
5. Event TraceでSwitch、Random、Voice Limit、Route、Bank loadを確認。
6. Open in Authoringで原因Propertyへ移動。
7. 必要ならDrive Remoteを明示的に有効化し、一時Live overlayで検証。
8. 修正をCapture Live ChangesからChange Review経由でSourceへcommit。

### 28.6 大量編集

1. type:event bus:SFX/Weapons voices>8で検索。
2. Open in Table。
3. Voice、Routing、Spatial column presetを選択。
4. Volume -2 dB offset、Priority +10を指定。
5. Mixed、inherited override、locked Work Unitをreview。
6. 一つのSemantic Transactionとしてcommit。
7. Undo一回で全変更を戻せることを確認。

---

## 29. 優先順位と実装Phase

### 29.1 優先度

#### P0: 製品として成立させる範囲

- Global shell、Selection、Document、Command Registry。
- Resource Browser、検索、Preview Tab、Inspector。
- transaction、undo / redo、journal、atomic source flush、conflict。
- Asset Import、Asset Browser、Waveform LOD。
- One-shot、Layer、Random、Sequence Event。
- basic Parameter、Switch、Voice、Routing。
- Audition Context、Test Pad、Scenario。
- Music Section、Audio Stem、tempo / meter、loop / sync marker。
- Flow、基本Transition、Rule、Why did not transition。
- References、incremental Problems。
- Bank closure、Build、source / CLI revision一致。
- keyboard基本操作、IME、screen readerの主要経路。

P0のrelease条件はSFXとMusicの両方に一つ以上の完全なvertical sliceがあること。片方をdisabled workspaceとして出さない。

#### P1: 本格制作

- Blend、Scatter、advanced Switch / State。
- Spatial Editor。
- Mixer、DSP Graph、generic plugin property。
- Live connection、Profiler、Event Trace。
- Bulk Edit、advanced query。
- Localization / Dialogue。
- MIDI Piano Roll。
- Live Tuning capture / commit。
- platform / locale Bank比較。

#### P2: 高度機能

- 二次元Blend。
- advanced MIDI articulation。
- complex subsequence / transition grouping。
- spectrogram analysis強化。
- user-defined Inspector preset。
- Capture comparison / regression automation強化。
- Plugin native / WebCLAP UIの高度統合。

### 29.2 実装Phase

| Phase | 実装 | Exit criteria |
|---|---|---|
| 0. Foundation spike | Qt / Tauri bake-off、Rust bridge、design tokens、test data | Section 26.4を通しframework決定 |
| 1. One-shot vertical slice | Import→Event→Inspector→Audition→Undo→Build→Problem navigation | AC-GENとAC-SFXの基本項目 |
| 2. Interactive SFX | Random、Sequence、Voice、Parameter、Switch、Scenario | Footstepとweapon workflow完走 |
| 3. Interactive Music | Section、Stem、Flow、Transition、Rule、Music Test | Exploration→Battle workflow完走 |
| 4. Mix and Runtime | Mixer、DSP、Spatial、Live、Profiler、Event Trace | Remote diagnosis workflow完走 |
| 5. Scale | Bulk、Localization、large project、polish、accessibility | performance / accessibility gate完了 |

原則: 全Workspaceの空の枠を先に作らない。各Phaseは「作る、鳴らす、調整する、原因へ戻る、Buildする」まで縦に完成させる。

---

## 30. 受け入れ基準

### 30.1 Global

| ID | 基準 |
|---|---|
| AC-GEN-001 | BrowserでEventを選ぶと、100 ms p95以内にDocument summary、Inspector、Transport targetが同じResourceIdへ更新される。 |
| AC-GEN-002 | persistent tabは別resourceのsingle clickで置換されず、Preview Tabだけが再利用される。 |
| AC-GEN-003 | 通常Property変更にglobal Applyを要求せず、gesture終了で一つのsemantic revisionとUndo entryになる。 |
| AC-GEN-004 | drag中にEscで元値とpreview音へ戻り、source変更を残さない。 |
| AC-GEN-005 | crash後にjournalから未flush commandを復元または破棄選択でき、sourceを壊さない。 |
| AC-GEN-006 | active draft中に外部変更が来てもdraftを失わず、Keep Mine / Use Sourceを選べる。 |
| AC-GEN-007 | multi-selectionの異なる値はMixedと表示し、先頭object値を偽表示しない。 |
| AC-GEN-008 | 参照中resourceの通常削除を拒否し、reference pathとreplace候補を表示する。 |
| AC-GEN-009 | Layout切替後もselection、open document、audition targetを保持する。 |
| AC-GEN-010 | disabledな未実装workspaceを通常navigationに表示しない。 |
| AC-GEN-011 | Problems rowから二操作以内で原因Property、Entry、Markerへfocusできる。 |
| AC-GEN-012 | raw JSON telemetryが標準Console / Problemsに表示されない。 |

### 30.2 AssetとSFX

| ID | 基準 |
|---|---|
| AC-SFX-001 | 100 WAVをDropしてもUIをblockせず、Duplicate、Conflict、Format、Destinationをreviewできる。Cancelは変更を残さない。 |
| AC-SFX-002 | Asset一つを空EventへDropするとSingle Instrumentを作り、追加設定なしでTriggerできる。Undo一回で戻せる。 |
| AC-SFX-003 | 複数Asset DropではRandom、Layer、Sequence、Scatter、Blendのchooserを出し、無言で決めない。 |
| AC-SFX-004 | No Repeat=2のRandomを100回triggerした時、指定履歴内で同じentryを選ばない。fixed seedで列を再現できる。 |
| AC-SFX-005 | Layerのoffset、trim、fadeの見た目と実試聴が一致し、playhead上の推定voice数が更新される。 |
| AC-SFX-006 | Max Instances=4をburstしてもreal voiceが4を超えず、reject / steal / virtual理由を確認できる。 |
| AC-SFX-007 | Propertyから三操作以内でParameter bindingを作り、slider、curve cursor、effective value、音が同期する。 |
| AC-SFX-008 | current Switch labelとactual branchを同時表示し、未割当labelをBlockとProblemsに出す。 |
| AC-SFX-009 | EventをBusへDropするとRoute chip、Mixer、Profilerのrouteが同じrevisionへ更新される。cycleはcommit前に拒否する。 |
| AC-SFX-010 | Spatial Previewでsourceを動かすとDistance、Parameter、attenuation cursor、実音が同期する。 |
| AC-SFX-011 | Source ReplaceでAsset IDとreferenceを維持し、新旧duration・channel・loop影響をcommit前に確認できる。 |
| AC-SFX-012 | Parameter、Switch、Trigger、3D path、seedを持つScenarioを保存・再実行し、同じEvent Traceを生成できる。 |
| AC-SFX-013 | Profiler instanceから二操作以内でEvent、Container、Entryへ戻れる。 |
| AC-SFX-014 | 上部locale変更でEvent Logicを変えずvariantだけを切替え、欠落とfallbackを表示する。 |
| AC-SFX-015 | 10,000 object規模でtype、Bus、Bank、reference、diagnosticを組み合わせて検索し、結果から試聴・bulk editできる。 |

### 30.3 Music

| ID | 基準 |
|---|---|
| AC-MUS-001 | 複数stem Drop時にrole、length、BPM、downbeat、bar数、不一致をreviewし、無言でstretchしない。 |
| AC-MUS-002 | Section上でbar.beat.tick基準にmove、trim、slip、fadeでき、PPQ 960の値を数値編集できる。 |
| AC-MUS-003 | authored loopとaudition loopを別表示し、試聴範囲変更でruntime loopを書き換えない。 |
| AC-MUS-004 | phase-locked stem groupをmove / trimしてもsample alignmentを維持する。 |
| AC-MUS-005 | Flow edge作成からTransition Composerを開き、Next Beat / Bar / Marker / Exitを選べる。 |
| AC-MUS-006 | Source末尾、Transition、Destination先頭を文脈付きでpreviewできる。 |
| AC-MUS-007 | current section、bar、pending request、selected rule、scheduled time、destinationを同時表示する。 |
| AC-MUS-008 | minimum dwellで遷移しない場合、Why did not transitionが失敗条件と残時間を示す。 |
| AC-MUS-009 | priority、queue、cancel、cooldown、fallback競合をincremental診断する。 |
| AC-MUS-010 | Intensity ramp中にactive stem、effective gain、Mapping cursor、current ruleが同期する。 |
| AC-MUS-011 | tempo変更前にmusical-lockとabsolute-lock itemの移動 / stretch結果をghost表示する。 |
| AC-MUS-012 | fixed Scenarioで同じsection sequence、transition timing、stinger選択を再現する。 |
| AC-MUS-013 | unreachable section、missing exit、invalid sync、stem mismatchから原因位置へ移動できる。 |
| AC-MUS-014 | MIDI stop / seek / loop後にstuck noteを残さずAll Notes Offを保証する。 |
| AC-MUS-015 | Flowの主要操作をkeyboardとlist fallbackだけでも完了できる。 |

### 30.4 Build、Runtime、規模、Accessibility

| ID | 基準 |
|---|---|
| AC-OPS-001 | Bank内itemごとにinclude理由、reference path、variant、sizeを説明できる。 |
| AC-OPS-002 | EditorとCLIが同じrevision / profileからbyte-equivalentまたは契約上同一のBankを生成する。 |
| AC-OPS-003 | Build Errorから二操作以内で原因resource / propertyへ移動できる。 |
| AC-OPS-004 | Observe接続ではremote commandを送れず、Drive Remote有効時はtargetを常時表示する。 |
| AC-OPS-005 | Live overlayとauthoring valueを区別し、commitはChange Reviewとrevision checkを通る。 |
| AC-OPS-006 | 1,000,000 capture eventを全UI object化せず、filter、zoom、selectionできる。 |
| AC-OPS-007 | 100,000 resourceでindexed search p95 100 ms、cached selection p95 100 msを満たす。 |
| AC-OPS-008 | 2,000 region timelineを60 fpsでscroll / dragし、古いbackground taskをcancelする。 |
| AC-OPS-009 | Tree、Inspector、Timeline、Playlistの主要操作をkeyboardのみで完了できる。 |
| AC-OPS-010 | 状態を色だけで区別せず、screen readerがname、role、state、valueを取得できる。 |
| AC-OPS-011 | 日本語IME composition中にglobal shortcutが文字入力を奪わない。 |
| AC-OPS-012 | WebCLAP UIがcrashしてもEditor、audio preview、generic property UIが継続する。 |

---

## 31. Usability検証とProduct指標

### 31.1 Task-based test

各prototype / releaseで、Sound Designer、Music Designer、Technical Sound Designer、Audio Programmer、QAを含む利用者に次を実行してもらう。

| Task | 目標 |
|---|---:|
| 初見でWAVから音を鳴らす | 60秒以内、支援なし |
| expertがOne-shot Event作成 | 10秒以内 |
| 8 variationのRandom作成 | 30秒以内 |
| Surface別Footstep作成 | 5分以内 |
| Exploration→BattleのNext Bar遷移 | 10分以内 |
| 遷移しない理由の特定 | 30秒以内 |
| Build Errorから原因Propertyへ移動 | 15秒以内 |
| 200 Eventへrelative bulk edit | 2分以内 |
| Remoteで鳴らない原因をTrace | 3分以内 |

成功率、所要時間、Undo回数、誤操作、panel移動、help参照、主観負荷を記録する。単なる「見た目が好き」だけで採用判断しない。

### 31.2 Editor telemetry

opt-inかつprivacyを守る場合に限り、次を匿名集計できる。

- command成功 / cancel / error
- time to first audition
- Undo直後に同じ操作をやり直した割合
- search zero-result
- diagnosticから対象へ移動できた割合
- dropped frame / slow query category
- crash recovery成功

resource名、音声内容、source path、Game Parameter値、raw Captureは送らない。

### 31.3 Quality gate

- P0 task success 90%以上。
- catastrophic data loss 0。
- crash recovery test 100%。
- keyboard-only P0 workflow成功。
- screen reader P0 workflow成功。
- Windows、日本語IME、multi-monitorをfirst-class gateとする。
- performance SLO違反はfeature追加より優先して修正。

---

## 32. リスクと未決事項

### 32.1 主なリスク

| リスク | 対策 |
|---|---|
| Qt / C++導入で開発速度低下 | Phase 0 bake-off、薄いUI層、Rust Core維持 |
| Qt / ADS / WebEngine license | 法務確認、dynamic linking方針、Tauri fallback |
| Canvasがaccessibilityを失う | logical child treeとlist fallbackをP0から実装 |
| MusicとSFXを一画面へ詰めすぎる | 共通shell、型別Document、同一domain contract |
| 自由Graphが複雑化 | Event / Musicはsemantic structure、GraphはDSP / Flowに限定 |
| Source autosaveでdiffが荒れる | semantic coalescing、deterministic formatter、atomic write |
| UIとPreview Runtimeのrevisionずれ | revision表示、overlay reconciliation、stale badge |
| 大量dataでUI thread停止 | virtualization、paging、LOD、cancellation、SLO test |
| WebCLAPがEditorを不安定化 | separate process / profile、permission deny、generic UI |
| 未実装機能が再びdashboard化 | capability honesty、vertical slice release |

### 32.2 実装前に確定する事項

1. Qtのlicense形態と配布方式。
2. Event / Cue用語のschema migrationとAPI互換。
3. managed asset copyを標準にするpath policy。
4. journalのformat、retention、crash restore UX。
5. source write 750 ms / 5秒上限の実測調整。
6. Parameter scopeとGame Object identity。
7. Music Subsequenceのnest上限とcycle規則。
8. Plugin sandboxで許可するfile / network capability。
9. Cross-Work Unit semantic mergeの範囲。
10. Windows first後のmacOS / Linux release gate。

未決事項はdisabled UIとして露出せず、Architecture Decision Recordで解決してから実装する。

---

## 33. 調査根拠

本仕様は各製品の外観をコピーするものではなく、選択連動、階層編集、試聴、音楽遷移、診断、Buildという共通作業原則を抽出したものである。

### 33.1 Auralia

- [Auralia repository README](https://github.com/SuzukiDaishi/auralia/blob/main/README.md)
- [Auralia v0.4.4 Project / Editor / Bank Update](https://github.com/SuzukiDaishi/auralia/blob/main/docs/Auralia_v0_4_4_Project_Editor_Bank_Update.md)
- [Auralia Semantic Edit and Work Unit Contract](https://github.com/SuzukiDaishi/auralia/blob/main/docs/Auralia_Specification_v0_4_3_Review_Integrated/Auralia_Specification_v0_4_3_Review_Integrated/spec/normative/61_semantic_edit_and_workunit_contract.md)

### 33.2 Wwise

- [Project Explorer](https://www.audiokinetic.com/en/public-library/2024.1.8_8898/?id=getting_to_know_project_explorer&source=Help)
- [Transport and Game Sync playback](https://www.audiokinetic.com/en/public-library/2024.1.8_8898/?id=setting_playback_properties&source=Help)
- [Random Container](https://www.audiokinetic.com/en/public-library/2024.1.9_8920/?id=creating_random_container&source=Help)
- [Blend Container](https://www.audiokinetic.com/en/public-library/2024.1.8_8898/?id=overview_blend_container&source=Help)
- [Output Routing](https://www.audiokinetic.com/en/public-library/2024.1.9_8920/?id=specifying_output_routing_for_objects&source=Help)

### 33.3 FMOD Studio

- [Authoring Events](https://www.fmod.com/docs/2.03/studio/authoring-events.html)
- [Organizing the Project](https://www.fmod.com/docs/2.03/studio/organizing-the-project.html)
- [Working with Instruments](https://www.fmod.com/docs/2.03/studio/working-with-instruments.html)
- [Parameters](https://www.fmod.com/docs/2.03/studio/parameters.html)
- [Profiling](https://www.fmod.com/docs/2.03/studio/profiling.html)
- [Dialogue and Localization](https://www.fmod.com/docs/2.03/studio/dialogue-and-localization.html)

### 33.4 CRI ADX / Atom Craft

- [Main Window](https://game.criware.jp/manual/native/adx2_en/latest/criatom_tools_atomcraft_basic_screen.html)
- [Timeline Edit](https://game.criware.jp/manual/adx2_tool_en/latest/criatom_tools_atomcraft_edit_timeline.html)
- [Layouts](https://game.criware.jp/manual/adx2_tool/latest/criatom_tools_atomcraft_toollayout.html)
- [List Editor](https://game.criware.jp/manual/adx2_tool_en/latest/criatom_tools_atomcraft_edit_list.html)
- [Mixer](https://game.criware.jp/manual/adx2_tool_en/latest/criatom_tools_atomcraft_mixer_pane.html)
- [Referenced List](https://game.criware.jp/manual/adx2_tool_en/latest/criatom_tools_atomcraft_referenced_list.html)

### 33.5 Desktop UI technology

- [Qt QMainWindow](https://doc.qt.io/qt-6/qmainwindow.html)
- [Qt Model / View Programming](https://doc.qt.io/qt-6/model-view-programming.html)
- [Qt Graphics View](https://doc.qt.io/qt-6/graphicsview.html)
- [Qt Accessibility](https://doc.qt.io/qt-6/accessible-qwidget.html)
- [Qt WebEngine Overview](https://doc.qt.io/qt-6/qtwebengine-overview.html)
- [Qt Advanced Docking System](https://github.com/githubuser0xFFFF/Qt-Advanced-Docking-System)
- [CXX-Qt Book](https://kdab.github.io/cxx-qt/book/)
- [Tauri Architecture](https://v2.tauri.app/concept/architecture/)

---

## 34. 最終判断

Auralia Editorの価値は、機能数やpanel数ではなく、**選択した音響objectについて、構造・属性・実行条件・実行結果が同時に理解できること**に置く。

効果音ではSemantic Event Canvas、音楽ではInteractive Music Editorを使い分ける。ただしBrowser、Inspector、Audition Context、Parameter、Bus、Bank、Profiler、Semantic Commandは共通にする。

最初に完成させるべきものは華やかなdashboardではない。

~~~text
Assetを入れる
→ EventまたはMusic Sectionを作る
→ 鳴らす
→ 値を変える
→ なぜその音になったか確認する
→ 問題箇所へ戻る
→ 同じsource revisionをBuildする
~~~

この一周が短く、説明可能で、Undoでき、大規模projectでも崩れないことを、全UI判断の基準とする。

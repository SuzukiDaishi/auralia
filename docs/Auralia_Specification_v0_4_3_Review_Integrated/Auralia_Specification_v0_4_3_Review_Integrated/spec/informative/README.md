# Auralia Specification v0.4.2 — Final Reviewed Contract

> **Status: INFORMATIVE — superseded by v0.4.3 normative set on conflict.**



> **IMPORTANT — v0.4.1 normative contract**
>
> 実装時は `00_NORMATIVE_INDEX_v0_4_1.md` と 38–55章および58–65章を正本とする。
> 00–37章は設計背景・UI・履歴を含むInformative資料であり、競合時は38–55章および58–65章が優先する。


## 0. 概要


## 0.1 正式名称

本プロジェクトの正式名称を **Auralia** とする。

### 名前の由来

**Auralia = Aural + Aurelia**

- **Aural**: 聴覚、音、音響に関する
- **Aurelia**: ミズクラゲ属。Auraliaのマスコットおよび「環境に縛られず漂うPortable Runtime」の象徴

Auraliaは、特定のゲームエンジン、OS、ハードウェア、ゲーム用途そのものに依存せず、同一のAudio Program / Bankを様々なホスト環境へ持ち運べることを設計思想の中心に置く。

### Tagline

> **Auralia — Audio, Anywhere.**

補助コピー候補:

> **Audio as Code.**

> **Compile Your Sound.**

> **Portable Interactive Audio.**

### ブランドモチーフ

Auraliaの視覚モチーフは **半透明で発光するミズクラゲ** とする。

クラゲは以下を象徴する。

- 水中を漂い、特定の「地面」に固定されない → Platform Independence
- 柔軟な身体 → Runtime Adaptability
- 触手が複数方向へ伸びる → Web / WASI / Native / Unity / Unreal 等のHost Adapter
- 波の中で生きる → Audio / Wave
- 半透明・発光 → Web/WASM、DSP、現代的なデジタル表現

---



## 0.4 v0.4のテーマ — Production Game Audio Foundation

v0.4では、Auralia独自機能をさらに広げる前に、Wwise / CRI ADX / FMODが長年のゲーム制作で成熟させてきた
「ゲームオーディオミドルウェアとして必須の基盤機能」をAuraliaの思想へ統合する。

v0.4で正式に追加・再設計する領域:

```text
Playback / Resource
├─ Voice Lifecycle
├─ Physical / Virtual Voice
├─ Playback Limit / Polyphony
├─ Priority / Voice Stealing
└─ Voice Scope

Logical Control
├─ Category / Sound Group
├─ Actions
├─ Snapshot / Mix State
├─ Ducking
└─ Runtime Scope

Content
├─ Blend
├─ Scatter / Ambient
├─ External / Programmer Source
├─ Callback / Marker
└─ Dynamic Dialogue / Localization

I/O / Deployment
├─ Streaming
├─ Prefetch
├─ File I/O abstraction
├─ Codec / Conversion Profile
├─ DLC / Patch
└─ Bank dependency analysis

Spatial
├─ Emitter / Listener
├─ Attenuation
├─ Occlusion / Obstruction
├─ Rooms / Portals
├─ Reflection / Diffraction
└─ Spatial Backend

Debug
├─ Advanced Profiler
├─ Voice Inspector
├─ Stream / Memory Profiler
├─ Game Object 3D View
├─ Reference Viewer
└─ Why? Tracing
```

v0.4の設計原則:

> **Auralia独自のAudio as Code / AI / WASM / MIDI生成機能は、
> まず堅牢なゲームオーディオ基盤の上に載せる。**


## 0.3 v0.3で追加・変更した重要設計

v0.3では、v0.2までの「Audio as Code」を維持しながら、実際のEditor・AI・P4運用で破綻しやすい点を再検討した。

### 決定1: Authoringの正本は任意RustコードではなくAuralia DSL

v0.2ではRust Embedded DSLを第一候補としていたが、v0.3では以下へ変更する。

```text
Auralia DSL (*.aur)
       ↓
Lossless CST
       ↓
Typed Auralia AST
       ↓
Semantic Model
       ↓
Audio IR
```

Rustは引き続き重要だが、主な役割を以下に限定する。

- Cargo Workspace / dependency / build orchestration
- DSP
- Synth
- Procedural Audio
- Native extension
- WASM/WebCLAP plugin implementation
- Compiler / Runtime implementation

これによりGUI/AIが任意Rustソースを書き換える必要をなくす。

### 決定2: GUI / AI / CLIはSemantic Edit APIを共有

```text
GUI ───┐
AI ────┼→ Semantic Edit API → CST/AST → Source
CLI ───┘
```

行番号や文字列検索ではなくStable Node IDを対象に編集する。

### 決定3: Lossless CSTを採用

コメント、空白、ユーザーの記述順、未完成ソースをできるだけ保持するため、Compiler FrontendはLossless Concrete Syntax Treeを持つ。

v0.3の実装候補は:

- Rowan系Green/Red Tree
- 独自Parser + Rowan
- Tree-sitterはEditor Incremental Parse / query用途の候補

### 決定4: Bankは1-fileを維持するがProfileを分ける

```text
Standalone Bank
  → 1ファイル完結
  → ゲーム外配布 / Web demo / Player / Portable Asset

Shared Runtime Bank
  → 共通Plugin/Runtimeを外部共有可能
  → 大規模ゲーム向け
```

同一の論理Bankから両方生成できる。

### 決定5: WASMは「何でもBankに入れる」のではない

Bank Linkerは:

- reachability analysis
- unused module elimination
- content-hash deduplication
- shared module resolution
- optional wasm-opt
- optional native fast path

を行う。

詳細は `18_semantic_edit_architecture.md` 以降を参照。


## 0.2 Auraliaの主要コンポーネント名

```text
Auralia
├─ Auralia Language / DSL
├─ Auralia Compiler
├─ Auralia Linker
├─ Auralia Runtime
├─ Auralia Studio
├─ Auralia Profiler
├─ Auralia Web Runtime
├─ Auralia WebCLAP Host
└─ Auralia Bank
```

CLI:

```bash
auralia check
auralia build
auralia render
auralia inspect
auralia run
```

Cargo integration:

```bash
cargo auralia check
cargo auralia build
cargo auralia render
```

ファイル形式の仮称:

```text
*.abank   Auralia Bank
*.aobj    Auralia Object
```

`Auralia.toml` をAuralia固有プロジェクト設定ファイルとして使用する案を第一候補とする。

---


本ドキュメント群は、FMOD / CRI ADX / Audiokinetic Wwise / Unreal Engine MetaSound などのゲームオーディオミドルウェアの思想を参考にしつつ、以下を中核に据えた独自オーディオミドルウェアの初期仕様である。

- **Audio as Code**
- **Portable Auralia Runtime**
- **Cargo Workspace = Audio Project**
- **Bank Build = Compile + Link + Package**
- **Content Tree と Mixer/Bus Tree の分離**
- **P4/大規模共同開発を考慮した Work Unit**
- **WebCLAP / WASM を第一級DSP実行形式として扱う**
- **1ファイルのポータブル Bank**
- **Web / WASI / Native / Unity / Unreal で同じBankを再生**
- **Runtimeの中心APIを pull-based `render(frames)` とする**
- **Bankはオーディオデバイスを知らず、Master Busからフレームを返す**
- **Audio / MIDI / Synth / Procedural / Timeline / Random / Sequence / Switch を統一的な Playable として扱う**
- **AIによる編集・生成を前提に、テキストベースかつ構造化されたAuthoring Sourceを採用**

Auralia仕様は完成版ではなく、v0.1として「基本思想・データモデル・ファイル構成・ビルドパイプライン・ランタイム境界」を確定するための土台である。

---

## 1. ドキュメント構成

1. `01_vision_and_principles.md`
   - 製品コンセプト
   - 設計原則
   - 従来ミドルウェアとの差別化

2. `02_project_and_cargo_model.md`
   - Cargo Workspaceとオーディオプロジェクト
   - crate/module/work unitの関係
   - build/check/render/test

3. `03_authoring_domain_model.md`
   - Content Tree
   - Mixer Tree
   - Control Domain
   - Deployment Domain
   - Playable統一モデル

4. `04_workunit_and_perforce.md`
   - Work Unit
   - P4 checkout
   - GUID
   - ownership
   - 複数人編集

5. `05_audio_dsl.md`
   - Rust Embedded DSL
   - Audio Definition Language
   - AST/IR
   - AI・GUI共通表現

6. `06_compiler_ir_linker.md`
   - Compiler
   - Audio IR
   - Audio Object
   - Linker
   - Dead Asset Elimination

7. `07_bank_format.md`
   - `.abank`
   - 単一ファイル
   - TOC / chunk / index
   - media / wasm / metadata
   - streaming

8. `08_runtime_render_model.md`
   - `render(frames)`
   - Master Bus
   - command queue
   - sample accurate scheduling
   - realtime制約

9. `09_mixer_bus_and_dsp.md`
   - Bus Tree
   - Send / Aux / Return
   - DSP Graph
   - Snapshot
   - stem output

10. `10_webclap_wasm_plugin_model.md`
    - WASMとWebCLAPの役割
    - plugin ABI
    - native fast path
    - sandbox

11. `11_web_wasi_native_integration.md`
    - Browser
    - AudioWorklet
    - WASI
    - Windows/macOS/Linux/iOS/Android
    - Unity/Unreal

12. `12_timeline_midi_synth_music.md`
    - Timeline
    - MIDI
    - Synth
    - Interactive Music
    - transport

13. `13_api_design.md`
    - C ABI
    - Rust API
    - C++
    - JS wrapper
    - game engine adapters

14. `14_build_banks_deployment.md`
    - Bank定義
    - Build Profile
    - media cook
    - embedded/split/streaming
    - web packaging

15. `15_editor_ai_and_tooling.md`
    - GUI Editor
    - AI editing
    - AST roundtrip
    - profiler
    - hot reload

16. `16_open_questions_and_roadmap.md`
    - 未確定事項
    - v0.1 → v1.0
    - 次に決めるべき仕様

---

## 2. 一文で表す製品定義

> **音声、MIDI、Synth、再生ロジック、Mixer、DSP、WebCLAP/WASMをコードとして定義し、Compile/Linkして単一のPortable Audio Bankへ変換し、そのBankをWeb・WASI・Native Game Runtimeから同じ意味論でpull-basedにレンダリングできるオーディオミドルウェア。**

---

## 3. 最重要設計判断

### 3.1 BankはJavaScriptではない

Bank本体はWeb専用の `.js` ではなく、プラットフォーム非依存バイナリ `.abank` とする。

WebではJavaScript/WASM Runtimeが `.abank` を読み込む。

### 3.2 Runtimeはオーディオデバイスを所有しない

RuntimeのCanonical Interfaceは概念上以下である。

```c
render(bank_or_runtime, frame_count, output);
```

ホスト側が必要なフレーム数を要求し、RuntimeはMaster Busの結果を返す。

### 3.3 Audio ProjectはCargo Workspace

オーディオ定義、DSP/Synth実装、Bank定義をCargo Workspace内に置く。

### 3.4 Bank Buildはコンパイル

Audio DSLをAST/IRへ変換し、Media / MIDI / WASM / DSP / MixerとリンクしてBankを生成する。

### 3.5 Content TreeとBus Treeは別

- Content Tree: 「何をどう鳴らすか」
- Mixer Tree: 「信号をどこへ流し、どうミックスするか」

この2つは独立したTreeとして扱う。

### 3.6 Work UnitはSource Control境界

Work Unitは意味上のAssetではなく、編集・保存・P4 checkoutの境界である。

### 3.7 GUIはIDE

本体はCompiler / Language / Runtimeであり、GUIはそのAuthoring IDEと位置づける。

---

## 4. 推奨仮称

Auralia仕様では製品固有名を確定しないため、以下の汎用語を用いる。

- Project
- Work Unit
- Playable
- Event
- Audio IR
- Audio Object (`.aobj`)
- Audio Bank (`.abank`)
- Runtime
- Audio Compiler
- Audio Linker
# 16. Open Questions and Roadmap — v0.4

> **Status: INFORMATIVE — superseded by v0.4.3 normative set on conflict.**


## v0.4で新たに確定した設計領域

- Voice / Polyphony / Virtualizationを正式なRuntime subsystemへ昇格
- CategoryをMixerから分離
- Snapshot / Ducking / Actionを正式化
- External SourceをSource abstractionへ統合
- Streaming / async I/O / codec profileを正式化
- Spatial CoreとAcoustic Sceneを分離
- Localization / Dialogue Domainを追加
- ProfilerにWhy tracing / Runtime→Source tracingを導入
- DLC/Patch overlay modelを予約
- Studio UIにCategories / Voice Profiler / Spatial Viewを追加


## 0. v0.3で解決した問い

- Authoring言語: 独立Auralia DSLを第一候補
- Editor/AI同期: Semantic Edit API + Stable Node ID
- Source保持: Lossless CST
- WASM肥大化: Builtin/Dedup/Reachability/Shared Profile
- 1ファイル性: Standalone Packagingで保証
- Rust: Extension/Implementation/Cargoへ役割を明確化


## 1. 継続検討事項


## 1. 現時点でほぼ確定している事項

- Project = Cargo Workspace
- Audio as Code
- Rust Embedded DSLを初期Frontendとする
- Content TreeとMixer Treeを分離
- Work UnitはP4編集境界
- Work Unit != Bank
- GUIDによるObject Identity
- Audio / MIDI / Synth / ProceduralをPlayableで統一
- Compiler -> Audio IR -> Linker -> `.abank`
- Bankは単一ファイルPortable Binary
- BankはJSではない
- WebはJS/WASM RuntimeがBankを読む
- Runtimeはpull-based `render(frames)`
- Master Bus outputをHostへ返す
- Runtime CoreはAudio Deviceを知らない
- WebCLAP/WASMをBankへ内包可能
- 共通Runtime本体はBankに原則含めない
- Default Entry Pointを持てる
- WASIでOffline Render可能
- Native/Web/UE/UnityはAdapterとして扱う

---

## 2. 次に決めるべき重要仕様

### 2.1 Audio DSL正式文法

決める:

- event syntax
- playable syntax
- timeline syntax
- mixer syntax
- parameter syntax
- bank syntax
- import/module
- symbol visibility
- generic/reuse
- macro limits

### 2.2 Audio IR Opcode / Schema

決める:

- Node Type
- Runtime representation
- serialization
- graph layout
- parameter index
- event VM

### 2.3 `.abank` Binary Layout

決める:

- endian
- exact header
- TOC format
- chunk alignment
- compression
- hash
- ABI metadata
- streaming entry
- debug symbol

### 2.4 Runtime ABI

決める:

- exact C API
- handle format
- errors
- threading
- render buffer
- command queue
- async loading

### 2.5 WASM DSP ABI

決める:

- memory
- process signature
- parameter events
- MIDI events
- lifecycle
- state
- latency/tail
- SIMD
- multichannel

### 2.6 Mixer Model

決める:

- Send topology
- feedback
- bus cycle
- Aux
- Snapshot
- Sidechain
- channel conversion

### 2.7 Voice Model

決める:

- voice lifecycle
- priority
- virtualization
- resume semantics
- steal behavior
- stream voice

### 2.8 Music Runtime

決める:

- transport
- quantization
- tempo map
- transition
- MIDI clock
- timeline branching

---

## 3. v0.1 Prototype Scope

最小実装:

### Authoring

- Rust DSL
- Audio
- Random
- Sequence
- Layer
- Event
- Bus
- Parameter
- Bank

### Compiler

- AST
- Audio IR
- `.aobj`
- Linker
- `.abank`

### Runtime

- load `.abank`
- PCM/Opus decode
- logical/physical voice
- simple Bus Tree
- Gain/Pan
- Parameter
- render(frames)

### Platform

- Windows standalone
- Web AudioWorklet
- WASI/offline render

### Tool

- `cargo auralia check`
- `cargo auralia build`
- `cargo auralia render`
- basic inspect

---

## 4. v0.2

- MIDI
- Synth WASM
- Timeline
- Loop/Marker
- Mixer FX
- WebCLAP prototype
- Hot Reload
- Remote Profiler

---

## 5. v0.3

- 3D audio
- HRTF
- State/Switch
- Snapshot
- Interactive Music
- Streaming
- Native fast-path plugin
- Unity integration

---

## 6. v0.4

- Unreal integration
- advanced work units
- P4 UI
- editor
- AI editing
- semantic diff/merge

---

## 7. v1.0目標

- Windows/macOS/Linux
- Web
- iOS/Android
- Unity/Unreal
- robust Bank versioning
- profiler
- production voice manager
- production streaming
- plugin ecosystem
- deterministic offline render
- complete CLI
- stable C ABI

---

## 8. 将来の大きな独自要素

- AIが直接音響設計コードを生成
- Audio Unit Test
- Golden Master Render Test
- Procedural Sound Bank
- Interactive Music Fileとしての`.abank`
- Web上で完全再生できるPortable Bank
- Remote/Cloud render
- Audio package manager
- bank dependency registry
- WebCLAP ecosystem
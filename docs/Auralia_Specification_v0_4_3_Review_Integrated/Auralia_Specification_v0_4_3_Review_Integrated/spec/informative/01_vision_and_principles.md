# 01. Vision and Design Principles

> **Status: INFORMATIVE — superseded by v0.4.3 normative set on conflict.**



## 0. Auralia

正式名称は **Auralia**。

> **Auralia — Audio, Anywhere.**

名称は `Aural`（音・聴覚）と `Aurelia`（ミズクラゲ属）を組み合わせたもの。

ミズクラゲは、Auraliaが特定のゲームエンジン・OS・ハードウェア・用途に固定されず、Web / WASI / Native等の環境へ適応するPortable Audio Runtimeであることを象徴する。

---


## 1. 製品ビジョン

従来型ゲームオーディオミドルウェアは、多くの場合「専用GUI Editor + Runtime SDK + Bank Cooker」という構成を取る。

Auraliaはその構造を反転させる。

```text
従来
GUI Editor
   ↓
Project Data
   ↓
Bank
   ↓
Runtime

Auralia仕様
Language / Compiler / IR
   ↓
Portable Bank
   ↓
Portable Runtime
   ↑
GUI / AI / CLI / IDE
```

本体は **Language / Compiler / Linker / Runtime** であり、GUIはAuthoring IDEである。

---

## 2. 中核思想

### 2.1 Audio as Code

音響設計をテキストと構造化コードで記述する。

対象:

- Audio
- MIDI
- Synth
- Timeline
- Random
- Sequence
- Layer
- Switch
- Blend
- Parameter Mapping
- Bus Routing
- DSP Graph
- Bank Definition

メリット:

- AIが編集しやすい
- P4/Gitで差分が読める
- Code Reviewできる
- CIで検証可能
- Unit Test可能
- 自動生成可能
- 大規模置換・Refactor可能

---

### 2.2 Portable Auralia Runtime

同一のBankを以下で実行可能にする。

- Browser
- WASI Headless Runtime
- Windows
- macOS
- Linux
- iOS
- Android
- Unity
- Unreal Engine
- CLI Renderer
- Server-side Offline Renderer
- DAW/Plugin host integration

各環境で意味論が変化しないことを優先する。

---

### 2.3 Executable Audio Asset

Bankは単なる音声格納物ではない。

```text
Audio Bank
=
Audio Data
+ MIDI
+ Event Program
+ Timeline
+ Mixer
+ Parameters
+ DSP Graph
+ Synth
+ WebCLAP/WASM Plugin
+ Metadata
```

したがって、Bankは **Executable Audio Asset** とみなす。

---

### 2.4 Pull-based Rendering

Runtimeは自分で音を「出力」しない。

Hostが必要なAudio Framesを要求する。

```text
Host Audio Callback
      │
      │ Give me N frames
      ▼
Auralia Runtime
      │
      ▼
Master Bus
      │
      ▼
N audio frames
```

これによりAudio Device APIをRuntime Coreから分離する。

---

## 3. 既存製品から取り込みたい思想

### FMOD系

- Timeline中心の直感的Authoring
- Event中心API
- Parameterによる音響制御
- Mixer / Snapshot
- ゲーム統合の容易さ

### Wwise系

- Work Unit
- 大規模プロジェクト運用
- RTPC / State / Switch
- Bank分割
- Profiler
- Voice management
- robustなGame Objectモデル

### ADX系

- Cue/Sequence的な再生構造
- ゲーム向けの軽量な再生ロジック
- AISAC的なParameter Mapping
- Platform向けCook/Deployment思想

### MetaSound系

- DSP/Procedural Audioの柔軟性
- Graphによる信号処理
- Audio-rate処理
- 音源生成と信号処理を同一Runtime内で扱う思想

---

## 4. 独自性

### 4.1 WebCLAP/WASMが第一級

DSP/Synth/Procedural Audioをportable executableとしてBankに内包できる。

### 4.2 Cargo-native

Audio Project自体をCargo Workspaceにできる。

### 4.3 Bank = Compile Result

Bank生成を「Cook」だけでなく「Compile + Link」として扱う。

### 4.4 Browser First-class

Webは簡易Viewerではなく、Nativeと同じBankを実行する正式ターゲット。

### 4.5 AI-native Authoring

自然言語→DSL変更→Compiler Validation→GUI更新、というフローを想定する。

---

## 5. 設計原則

1. Content TreeとMixer Treeを混ぜない
2. Source LayoutとLogical Treeを混ぜない
3. Work UnitとBankを混ぜない
4. Work UnitとObject Identityを混ぜない
5. BankとRuntimeを混ぜない
6. Runtime CoreとAudio Device Backendを混ぜない
7. Authoring CodeとRuntime DSP Codeを区別する
8. UIはTreeでも内部表現はGraphを許容する
9. RT Threadではallocation/lock/I/Oを禁止する
10. すべてのObjectはStable IDを持つ
11. Release Bankでは文字列依存を最小化する
12. Bank FormatはRandom Access / Streamingを前提にする
13. Metadata CompressionとAudio Compressionを分離する
14. Build結果は再現可能であること
15. Compilerは全参照をValidationできること
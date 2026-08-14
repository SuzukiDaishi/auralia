# 17. Auralia Naming and Brand Specification

> **Status: INFORMATIVE — superseded by v0.4.3 normative set on conflict.**


## 1. Product Name

正式名称:

# Auralia

読み:

```text
オーラリア
```

英語表記は常に `Auralia` とする。

---

## 2. Etymology

```text
Aural + Aurelia
      ↓
   Auralia
```

### Aural

「聴覚の」「音に関する」を意味し、AuraliaがAudio Technologyであることを示す。

### Aurelia

ミズクラゲ属を由来とする。

Auraliaは、特定のPlatformに固定されず様々な環境を漂うPortable Audio Runtimeという思想をクラゲに重ねる。

---

## 3. Primary Tagline

> **Auralia — Audio, Anywhere.**

このコピーをAuraliaの最優先Taglineとする。

意味:

- Any OS
- Any Hardware
- Any Game Engine
- Browser
- WASI
- Native
- Game / Non-game
- Realtime / Offline

同一のAudio Programを様々なHostへ展開する。

---

## 4. Secondary Messaging

### Audio as Code.

Authoring Sourceをコードとして扱う思想。

### Compile Your Sound.

Audio DSL → Compiler → IR → Linker → Bankという開発モデル。

### Portable Interactive Audio.

`.abank` が単なるWaveformではなく、Audio / MIDI / Synth / Event / DSP / WASMを含むPortable Executable Audio Assetであることを表す。

---

## 5. Component Naming

正式候補:

```text
Auralia Runtime
Auralia Compiler
Auralia Linker
Auralia Studio
Auralia Profiler
Auralia Web Runtime
Auralia WebCLAP Host
Auralia CLI
Auralia SDK
Auralia Bank
Auralia Object
```

Rust crates:

```text
auralia
auralia-core
auralia-runtime
auralia-compiler
auralia-bank
auralia-dsp
auralia-web
auralia-cli
```

最終的なcrate名は公開時にcrates.io等の衝突確認を行う。

---

## 6. CLI Naming

Primary CLI:

```bash
auralia
```

Examples:

```bash
auralia check
auralia build
auralia run
auralia render
auralia inspect
auralia test
```

Cargo subcommand:

```bash
cargo auralia check
cargo auralia build
cargo auralia render
```

---

## 7. Project Configuration

第一候補:

```text
Cargo.toml
Auralia.toml
```

`Cargo.toml`:

- Rust/Cargo workspace
- crate dependency
- build feature
- Rust package metadata

`Auralia.toml`:

- audio project configuration
- runtime defaults
- bank defaults
- authoring settings
- codec/build profile
- middleware-specific configuration

---

## 8. File Naming

### Auralia Bank

```text
*.abank
```

例:

```text
Battle.abank
Player.abank
LevelForest.abank
```

### Auralia Object

```text
*.aobj
```

Compiler intermediate object。

### Work Unit

現時点では:

```text
*.audio-wu
*.mixer-wu
*.params-wu
```

を概念上の例としているが、Rust DSL sourceを直接Work Unit境界に用いる場合は通常の`.rs`を使用してよい。

---

## 9. Mascot / Visual Identity

マスコット:

> 半透明で発光する、親しみやすいミズクラゲ

避けたい方向:

- 恐怖系Medusa表現
- 生物学資料のような硬すぎる表現
- 海洋ブランドに見えすぎるデザイン

狙う方向:

- modern
- digital
- translucent
- glow
- waveform
- lightweight
- portable
- friendly

傘部分にWaveform / spectrum / node graphを抽象化して取り込む案がある。

触手はHost Adapterを象徴できる。

---

## 10. Architectural Metaphor

```text
                Auralia
                   🪼
             /      |      \
            /       |       \
          Web      WASI     Native
          /                    \
      Unity                    Unreal
```

Auralia Runtime自体は特定のHostを所有しない。

クラゲが水流に合わせて漂うように、HostのAudio Callbackから要求されたframesを生成する。

```text
Host
 ↓ render(N)
Auralia Runtime
 ↓
Master Bus
 ↓
N Frames
```

この比喩はAuraliaの技術思想とブランド表現を一致させるための中核コンセプトとする。
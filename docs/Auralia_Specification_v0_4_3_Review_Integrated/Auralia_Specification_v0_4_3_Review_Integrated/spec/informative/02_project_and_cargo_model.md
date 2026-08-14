# 02. Project and Cargo Model

> **Status: INFORMATIVE — superseded by v0.4.3 normative set on conflict.**


> **Informative. v0.4.2 normative behavior is defined by documents 38–65; use those on conflict.**


## 1. Project = Cargo Workspace

Audio ProjectはCargo Workspaceとして表現する。

```text
my-game-audio/
├─ Cargo.toml
├─ Auralia.toml
├─ crates/
│  ├─ audio-global/
│  ├─ audio-player/
│  ├─ audio-weapons/
│  ├─ audio-enemies/
│  ├─ audio-music/
│  └─ audio-level-forest/
├─ media/
├─ midi/
├─ plugins/
└─ banks/
```

Cargoの依存関係管理、build caching、workspace、feature、targetの概念を積極的に再利用する。

---

## 2. Cargo.toml

例:

```toml
[workspace]
members = [
    "crates/audio-global",
    "crates/audio-player",
    "crates/audio-weapons",
    "crates/audio-music",
]

resolver = "3"
```

Audio crate:

```toml
[package]
name = "audio-weapons"
version = "0.1.0"
edition = "2024"

[dependencies]
audio-global = { path = "../audio-global" }
audio-common-sfx = { path = "../audio-common-sfx" }
audio-sdk = "0.1"

[package.metadata.audio]
work-unit = "Weapon"
domain = "content"
```

---

## 3. Auralia.toml

Cargoに含めにくい全体設定を分離する。

```toml
[project]
name = "MyGameAudio"
sample_rate = 48000
default_layout = "stereo"

[authoring]
source_format = "rust-dsl"

[build]
default_profile = "desktop"

[bank]
format_version = 1

[runtime]
max_physical_voices = 256
max_logical_voices = 4096

[plugins]
allow_wasm = true
allow_native_fast_path = true
```

---

## 4. crateの役割

推奨:

```text
audio-global
  Parameters / States / Switch definitions / shared buses

audio-player
  Player content definitions

audio-weapons
  Weapon sound definitions

audio-music
  Music timeline / MIDI / synth definitions

audio-mixer
  Mixer tree

audio-bank-defs
  Bank build definitions
```

---

## 5. Work Unitとの関係

小規模:

```text
Rust module ~= Work Unit
```

大規模:

```text
Cargo crate ~= Work Unit Group
Rust source file ~= checkout boundary
```

Work Unitの厳密な定義はCompiler Metadataとして持ち、crate/moduleと完全同一に固定しない。

---

## 6. CLI

### check

```bash
cargo auralia check
```

確認:

- Asset path
- GUID duplicate
- invalid bus
- parameter type mismatch
- missing plugin
- invalid loop
- invalid timeline
- bank dependency
- channel layout
- WASM ABI
- cyclic reference
- unreachable export
- P4 ownership warning

### build

```bash
cargo auralia build
```

Audio ObjectとBankを生成。

### build specific bank

```bash
cargo auralia build --bank Player
```

### render

```bash
cargo auralia render --bank Music --entry Battle --duration 30s -o out.wav
```

### inspect

```bash
cargo auralia inspect target/audio/release/Music.abank
```

### test

```bash
cargo auralia test
```

### web preview

```bash
cargo auralia web
```

### profile bank size

```bash
cargo auralia size --bank LevelForest
```

---

## 7. Target

例:

```text
web
wasi
windows-x64
windows-arm64
macos-x64
macos-arm64
linux-x64
ios-arm64
android-arm64
unity
unreal
```

ただしBankの論理形式は共通で、Platform-specific variationは主にMedia Codec / Native Plugin Fast Path / Alignment / Encryptionで扱う。

---

## 8. Feature

Cargo featureを音響variationに使える。

例:

```toml
[features]
default = ["hq"]
hq = []
low-memory = []
jp-voice = []
en-voice = []
```

ただしRuntime Gameplay StateとBuild Featureは混同しない。

---

## 9. Reproducible Build

Bank生成は以下が同じなら同一結果を目指す。

- source hash
- media hash
- compiler version
- target
- profile
- dependency lock
- plugin version

`Cargo.lock`相当のAudio dependency lockを活用する。
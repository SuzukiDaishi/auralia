# 24. Competitor Feature Gap Analysis

> **Status: INFORMATIVE — superseded by v0.4.3 normative set on conflict.**


## 1. 目的

Auralia v0.4では、Wwise / CRI ADX / FMODに存在する成熟したゲームオーディオ機能を改めて棚卸しし、
Auraliaに欠けている領域を「単にコピーする」のではなく、Auraliaの以下の思想へ再解釈する。

- Audio as Code
- Semantic Authoring
- Portable Runtime
- Web / Native / WASI共通
- Folder inheritance / List Editor
- AI semantic editing
- WebCLAP / WASM extension
- MIDI / Note/Event Stream

---

## 2. Feature Gap Matrix

| Feature | Wwise | ADX | FMOD | Auralia v0.3 | v0.4方針 |
|---|---|---|---|---|---|
| Event/Cue | Yes | Yes | Yes | Yes | 維持 |
| Random/Sequence | Yes | Yes | Yes | Yes | 詳細化 |
| Switch/State | Yes | Yes | Yes | Partial | Scopeを正式化 |
| Continuous Blend | Yes | AISAC等 | Parameters | Partial | `Blend`正式化 |
| Voice Limit | Yes | Yes | Yes | Partial | 独立章 |
| Virtual Voice | Yes | Resource/limit系 | Yes | Partial | 独立Lifecycle |
| Priority | Yes | Yes | Yes | Partial | 多層priority |
| Category/Sound Group | Actor/Mixer/Bus等 | Strong | SoundGroup/Bus | No formal | Mixerと分離 |
| Snapshot/Mix State | State/Mixer系 | Mixer Snapshot | Snapshot | Partial | 正式化 |
| Ducking | Bus/RTPC | REACT | Sidechain/Snapshot | Partial | Rule化 |
| Action/Command | Event Actions | Action Track | Command Instrument | Partial | 共通Action VM |
| External Source | Yes | Runtime material等 | Programmer Instrument | No | `ExternalSource` |
| Callback/Marker | Yes | Event notification | Timeline callbacks | Partial | Event Stream統合 |
| Scatter/Ambience | Random container etc. | random/auto modulation | Scatterer | Generator only | Spatial Scatter |
| Adaptive Music | Music system | Block playback | Timeline/parameters | Partial | 拡張 |
| Dialogue/Localization | Strong | Language settings | Programmer/audio tables | No | 独立Domain |
| Streaming/Prefetch | Yes | D-BAS etc. | Stream/file callbacks | Partial | I/O subsystem |
| Custom File I/O | Yes | Platform FS APIs | Yes | No formal | Async IO ABI |
| Conversion/Codec | Yes | Strong | FSBank | Partial | Build Profile |
| 3D Emitter/Listener | Yes | Yes | Yes | Partial | 正式化 |
| Rooms/Portals | Strong | limited/different | Geometry/Reverb3D | No | optional Spatial Scene |
| Audio Objects | Yes | object audio support | platform-dependent | No | backend capability |
| Profiler | Strong | Yes | Yes | Partial | Why-tracing追加 |
| Reference Viewer | Yes | Referenced List | browser/search | Partial | Semantic DB |
| DLC/Patch | Yes | bank workflows | bank workflows | No formal | Overlay package |
| Live Update | Yes | in-game preview | Live Update | Partial | semantic hot reload |
| Automation API | WAAPI | scripting/tools | scripting/API | AI API only | unified Project API |

---

## 3. Auraliaで「そのままコピーしない」もの

### Category

Busへ統合しない。
CategoryはLogical Control Layerとして複数所属可能にする。

### Voice Limit

単なる`max_voices` propertyではなく:

- Event instance limit
- Playable limit
- Group/category limit
- Game Object local limit
- Physical voice budget

を分ける。

### Snapshot

単なるMixer presetではなく、Property Layerとして扱う。

### Action

Timeline専用機能ではなく、Event Stream上の共通Commandとして扱う。

### External Source

「特殊なDialogue用機能」ではなく、Source abstractionの一種にする。

---

## 4. v0.4優先度

### P0 — Runtimeの根幹

- Voice lifecycle
- Playback limit
- Virtualization
- Priority
- Streaming/I/O
- Game Object / Listener

### P1 — Authoringの標準能力

- Category
- Snapshot
- Action
- Blend
- External Source
- Callback/Marker
- Profiler

### P2 — 大規模ゲーム

- Localization
- Dialogue
- Rooms/Portals
- DLC/Patch
- Bank dependency
- 3D profiler

### P3 — Auralia差別化との融合

- WebCLAP note generator
- procedural MIDI
- Semantic AI editing
- Standalone portable Bank
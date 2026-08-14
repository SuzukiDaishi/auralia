# 58. Feature Scope Matrix and Required Use Cases

**Status: NORMATIVE**

## 1. Scope classes

### CORE_V1

Required for Runtime/Authoring core.

### PRODUCTION_EXTENSION_V1

Part of Auralia v0.4 product design and specified enough to implement, but may be delivered as an optional module/tool.

### FUTURE

Intentionally excluded from v1 implementation contract.

---

## 2. Classification

| Feature | Class |
|---|---|
| Event/Playable/Random/Sequence/Layer/Switch/Blend1D | CORE_V1 |
| Folder inheritance/List effective values | CORE_V1 Authoring |
| Voice limits/Virtual voices/Priority | CORE_V1 |
| Category/Snapshot/Action | CORE_V1 |
| Bus/Mixer/basic DSP chain | CORE_V1 |
| Audio/MIDI imported EventStream | CORE_V1 |
| WASM AudioEffect/Instrument/Generators | CORE_V1 |
| Resident/Stream/Prefetch media + PCM/Opus | CORE_V1 |
| Emitter/Listener/basic attenuation | CORE_V1 |
| Standalone/SELF_PLAYABLE Bank | CORE_V1 |
| Shared Bank dependencies | CORE_V1 |
| Semantic Edit/AI transaction layer | CORE_V1 Studio |
| Studio Audition / Live Tuning / Property Matrix | CORE_V1 Studio |
| Presentation metadata / reference Player | CORE_V1 |
| Auralia LSP | CORE_V1 Authoring Tooling |
| Music Segment / quantized Transition / Stinger | PRODUCTION_EXTENSION_V1 |
| Dynamic sentence/phrase assembly | FUTURE |
| Studio Live capture `.acapture` | PRODUCTION_EXTENSION_V1 |
| Localization asset selection | PRODUCTION_EXTENSION_V1 |
| External Dialogue source | PRODUCTION_EXTENSION_V1 |
| Scatter spatial generator | PRODUCTION_EXTENSION_V1 |
| DLC/Patch overlay | PRODUCTION_EXTENSION_V1 |
| Profiler/Why tracing | PRODUCTION_EXTENSION_V1 |
| Rooms/Portals/geometry propagation | FUTURE |
| Diffraction/reflection simulation | FUTURE |
| direct object-audio output API | FUTURE |
| full DAW MIDI editing | FUTURE |
| native plugin ABI standard | FUTURE; implementation-specific fast path permitted |
| Bank cryptographic signature algorithm standard | FUTURE |
| automatic PDC | FUTURE |
| 2D Blend Space | FUTURE |

---

## 3. Required use case A — ordinary game SFX

```text
Footstep folder defaults
→ Surface Switch
→ Random no-repeat
→ category Footstep
→ per-character AudioScope limit
→ 3D attenuation
→ SFX Bus
```

Must work without custom WASM.

---

## 4. Use case B — weapon event

```text
Fire Event
→ Layer:
   transient random
   mechanical
   Blend1D distance tail
→ Action callback marker
→ Snapshot/Category interaction
```

Tests overlapping voices and deterministic scheduling.

---

## 5. Use case C — interactive music

```text
Timeline
Audio stems
MIDI EventStream
WebCLAP/WASM note generator
Instrument
Parameter Intensity
Snapshot ducking
Streaming/prefetch
```

Must produce same control transitions on Web and Native.

---

## 6. Use case D — WAV/MP3-like non-game playback

A `SELF_PLAYABLE` Bank:

```text
open BattleTheme.abank
play default entry
pull render frames
```

No game integration or external source is required for default playback.

Player may expose Parameters as optional controls.

---

## 7. Use case E — browser distribution

```text
Auralia JS adapter
→ AudioWorklet
→ Runtime WASM
→ HTTP Range Bank mount
→ default/event playback
```

Browser user-gesture/autoplay policy is Host/UI policy, not Bank semantics.

---

## 8. Use case F — localized dialogue

```text
Dialogue Event
→ locale selects media/external slot
→ Category Dialogue
→ duck Music
→ callback subtitle marker
```

Language package may be mounted separately.

---

## 9. Use case G — large P4 team

```text
one .aur file = physical Work Unit
logical Content tree spans files
folder defaults
Semantic Edit transaction
P4 checkout/read-only state
```

No project-wide monolithic authoring file required.

---

## 10. Use case H — AI authoring

User:

```text
Footstep以下はpriority 70。
Metalだけ60。
```

Expected minimal semantic result:

```text
Footstep folder default priority = 70
Metal folder local override = 60
```

AI MUST NOT rewrite hundreds of leaf assets.

---

## 11. Use case I — live hot reload

- game plays generation N
- author changes Random weights
- compile generation N+1
- publish
- old instances stay N
- new play uses N+1

No mixed-generation mutation.

---

## 12. Use case J — offline/WASI render

Same Bank/commands/seed rendered without device backend.

Used for:
- tests
- asset preview
- CI golden renders
- content generation

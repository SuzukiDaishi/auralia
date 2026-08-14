# 65. Final Use-Case Validation Matrix

**Status: NORMATIVE TEST INTENT**

## 1. Footstep / ordinary game SFX

Project:

```text
Folder Footstep
  default priority 50
  category Footstep
  attenuation CharacterNear

Grass
  Random 6 waves
  avoid_last 2

Metal
  override priority 60
```

Runtime:
- one AudioScope per character
- Surface Switch
- Category limit 32 global
- local per-scope limit 4
- 3D attenuation

Pass conditions:
- inheritance effective values correct
- no random repeat within rule
- scope/category victim deterministic
- virtualized distant footsteps do not exceed physical budget
- Profiler can explain victim/reason

---

## 2. Gunfire

```text
Layer
  transient random
  mechanical
  distance Blend1D near/mid/far tail
```

Pass:
- children sample-align
- blend clamps outside range
- markers/actions execute exact sample
- Bus/DSP order deterministic
- stop tail lifetime correct

---

## 3. Interactive music

```text
Timeline
  streamed drum audio
  imported MIDI
  EventGenerator WASM
  Instrument WASM
  Intensity Parameter
  Music Category
  Dialogue duck Snapshot/Category
```

Pass:
- MIDI/Event same-sample order
- output EventStream from WASM works
- stream starvation policy maintains transport
- Web and Native choose same notes/transitions given equal command stream/seed

---

## 4. Standalone music Bank

Build sets:

```text
STANDALONE
SELF_PLAYABLE
```

Pass:
- Auralia Player needs only Bank + Runtime
- default entry plays with defaults
- no missing dependency/external-source error
- can stream media from same single file through byte-range provider

This validates the “programmable WAV/MP3-like asset” goal.

---

## 5. Browser

Pass:
- HTTP Range mount does not fetch entire 100 MB Bank before metadata availability
- AudioWorklet repeatedly calls render with browser-provided block sizes within max
- Runtime output is channel bed
- application UI handles browser user activation separately

---

## 6. Dialogue/localization

Mounted:

```text
Common
Voice.ja-JP
```

Dialogue event external or localized media.

Pass:
- locale table resolves correct resource
- Dialogue Category activates ducking
- subtitle/marker callback delivered off Render Thread
- missing locale follows declared fallback
- Voice Bank may stream rather than resident-load

---

## 7. Large P4 project

Two users edit separate `.aur` Work Units mounted under same logical folder.

Pass:
- no monolithic Project file touched
- semantic tree merges at project index
- AI transaction refuses read-only target
- duplicate copied AuthoringId detected/fixable
- folder default edit causes minimal one-file diff

---

## 8. AI authoring

Prompt:
`Footstep priority 70, Metalだけ60`.

Pass:
- Semantic Edit modifies common Footstep default
- Metal gets/keeps explicit override
- unrelated leaf source bytes/comments preserved
- transaction includes revision and fails cleanly after conflicting external edit

---

## 9. Hot reload

Pass:
- generation N voices continue with N
- generation N+1 new events use N+1
- unload N public handle prevents new plays
- memory N released after final instance/tail
- no Render Thread mutation/allocation

---

## 10. Patch/DLC

Mount:
```text
Base priority 0
Patch priority 100
```

Pass:
- new instance captures Patch resolver
- old instance remains Base
- unmount Patch returns future instances to Base
- local NodeIndex references never accidentally jump to Patch

---

## 11. WASM fault

Effect traps.

Pass:
- Render Thread survives
- effect bypasses compatible audio
- plugin instance Faulted
- diagnostic queued
- no subsequent process call

EventGenerator emits too many events.

Pass:
- invalid output count faults plugin
- no corrupt downstream EventStream

---

## 12. Offline/WASI

Pass:
- no audio device needed
- same Bank + commands + seed produces same selection/action/voice decisions
- render can run faster than realtime
- output WAV/file adapter is outside Runtime Core

---

## 13. Bank corruption

Mutate:
- header/index hash
- TOC size
- payload
- required feature
- structured CBOR

Pass:
- Bank rejected before publication
- no partially visible generation
- exact diagnostic class returned

---

## 14. Completion judgment

The reviewed specification is ready for implementation when all scenarios above can be mapped to:
- a normative data type
- a normative lifetime
- a normative thread
- a normative error/recovery rule
- a normative serialization/API path

v0.4.2 satisfies that mapping for the declared feature scope.

## Review-added scenarios

### Portable timing
One Bank authored with 48 kHz authoring rate must preserve a 500 ms marker at equivalent wall-clock time on 44.1 and 48 kHz Runtime within one Runtime sample.

### Prepared ExternalSource
`event_create -> bind -> start` makes a sample-zero source audible. QUEUE_FULL on start leaves Prepared state unchanged.

### Mixer generation
Old looping EventInstance keeps old Event content but follows newly published Runtime Bus fader/DSP contribution.

### Live Tuning
Changing tunable Gain affects already-playing loop next block without changing Event BankGeneration.

### Rename
Display rename does not rewrite references; Symbol rename reports and atomically edits all touched Work Units.

### Property Matrix
Direct multi-edit affects selected objects only. Promotion to folder default must preview extra descendants.

### Player
SELF_PLAYABLE Bank exposes Presentation metadata and seek/position when seekable.

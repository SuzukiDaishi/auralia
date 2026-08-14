# 34. Auralia Studio UI v0.4

> **Status: INFORMATIVE — superseded by v0.4.3 normative set on conflict.**


## 1. UIの基本思想

```text
Treeで探す
 ↓
Listで大量編集
 ↓
Dedicated Editorで深掘り
```

Node Graphは万能UIにしない。

---

## 2. Main Layout

```text
┌─────────────────────────────────────────────────────────────┐
│ Transport | Target | Build | Live | P4 | Search            │
├─────────────┬──────────────────────────────┬────────────────┤
│ Navigation  │ Context Editor               │ Inspector      │
│             │                              │                │
│ Content     │ List / Structure             │ Local          │
│ Mixer       │ Timeline / Waveform          │ Inherited      │
│ Controls    │ Piano Roll / Event Graph     │ Effective      │
│ Categories  │ DSP Graph / Mixer            │ Runtime        │
│ Banks       │ Profiler Views               │                │
├─────────────┴──────────────────────────────┴────────────────┤
│ Profiler | Build | Console | Source | AI | P4 | Bank Size │
└─────────────────────────────────────────────────────────────┘
```

---

## 3. Navigation Domains

追加:

```text
Content
Mixer
Controls
Categories
Banks
```

CategoriesをMixerと分離して表示。

---

## 4. Content Folder

Folder選択:

中央 = List Editor

Inspector:

```text
Folder Defaults
Inheritance
Work Unit
Bank Membership
References
```

---

## 5. Property Matrix

列プリセット:

```text
Playback
Voice
Media
Spatial
Routing
Localization
Runtime
```

Voice preset:

```text
Priority
Limit
Limit Scope
On Limit
Virtualization
Category
```

Media preset:

```text
Codec
Quality
Residency
Prefetch
Encoded Size
Resident Estimate
```

---

## 6. Effective Property表示

Cell visual:

```text
gray     inherited
normal   local
accent   override
warning  conflict/invalid
```

Hover:

```text
Effective: -6 dB
Source:
Footstep folder -> -3 dB
Grass folder    -> -6 dB
```

---

## 7. Event Structure

Tree/Listがdefault。

```text
Layer
├─ Random
│  ├─ Audio
│  └─ Audio
└─ Switch
```

Optional `View as Graph`。

---

## 8. MIDI / Note Editor

Timeline上のMIDI/Note clipをdouble click:

```text
Piano Roll
Velocity
CC / Expression
Generator chain
Instrument
```

Generator:

```text
MIDI Clip
→ Arpeggiator
→ Humanizer
→ WebCLAP Synth
```

---

## 9. Voice Profiler

List:

```text
Event
Game Object
State
Priority
Audibility
Category
Bus
CPU
Reason
```

Reason column例:

```text
Physical
Virtual: below threshold
Killed: category limit
```

---

## 10. Spatial View

3D:

```text
Emitter
Listener
Room
Portal
Propagation
```

---

## 11. Bank Inspector

```text
Total Size
Initial Fetch
Resident
Media
WASM
IR
Dependencies
Patch Delta
```

Resourceを選ぶとWhy Included。

---

## 12. AI Assistant

AI提案はSemantic Diff。

例:

```text
User:
Footstepの発音数が多すぎる

Suggestion:
Folder Footstep
  Category: + Footstep
Category Footstep
  Limit: 32
  Victim: Quietest

Reason:
現在Peak 87 voices
```

`Preview / Apply / Reject`

---

## 13. Multiple Tabs / Pin

離れたObject比較を可能にする。

```text
[Footstep List 📌]
[Weapon.Fire]
[Music Mixer 📌]
[Profiler]
```

PinしたInspector/Editorはselection追従しない。

---

## 14. Reference Drawer

任意Objectから:

```text
References
Dependents
Banks
Categories
Runtime Instances
```

を即表示。
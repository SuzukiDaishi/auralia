# 32. Profiler, Debugging and Reference Analysis

> **Status: INFORMATIVE — superseded by v0.4.3 normative set on conflict.**


## 1. Profilerはv0.4の第一級製品機能

AuraliaはRuntime内部だけでなく、Semantic Authoring Graphと接続していることを活かす。

```text
Runtime Entity
 ↓
Runtime ID
 ↓
Audio IR
 ↓
Authoring Node ID
 ↓
*.aur Source
```

---

## 2. Profiler Views

### Performance

- Audio callback time
- DSP
- WASM
- decode
- spatial
- mixer
- command processing

### Voices

- logical
- physical
- virtual
- releasing
- killed

### Busses

- meter
- effects
- sends
- latency

### Streaming

- buffers
- reads
- bandwidth
- starvation
- decoder

### Memory

- bank
- media
- PCM
- WASM code
- WASM memory
- IR
- stream cache

### Banks

- loaded
- dependency
- media residency

### Game Objects

- emitter/listener
- parameters
- active events
- voices

### API / Command Trace

- play
- stop
- parameter
- bank load
- callback

---

## 3. Voice Inspector

選択Voiceについて:

```text
Why playing?
Why physical?
Why virtual?
Why killed?
What is its effective gain?
Which properties are inherited?
Which snapshots/categories affect it?
```

を説明。

---

## 4. Effective Gain Breakdown

例:

```text
Source Gain             -2.0 dB
Folder Default           0.0 dB
Category Music          -1.0 dB
Snapshot DialogueFocus  -8.0 dB
Distance                -3.4 dB
Bus Music               -2.0 dB
--------------------------------
Effective              -16.4 dB
```

---

## 5. Why Included?

Bank Resourceを選択:

```text
OldReverb.wasm
```

↓

```text
Battle Bank
→ BattleMusic
→ Music Bus
→ FX Chain
→ OldReverb
```

Semantic dependency pathを表示。

---

## 6. Find References

Authoring Node:

```text
Referenced By
Depends On
Included In Banks
Affected By Folder Defaults
Affected By Categories
```

---

## 7. Capture

LiveだけでなくCapture fileへ保存。

```text
*.acapture
```

候補。

Profilerなし環境から後で解析可能。

---

## 8. Frame Navigation

Audio callback frame単位でtimelineを戻れるようにする。

Event/voice state snapshotは必要に応じてring bufferに保存。

---

## 9. 3D Viewer

- emitters
- listeners
- attenuation
- rooms
- portals
- propagation
- category/voice filter

---

## 10. WASM Inspector

```text
module hash
plugin id
instances
CPU
linear memory
calls
overruns
```

---

## 11. Build/Runtime Unified Diagnostics

Build warning:

```text
Footstep voice limit not configured
```

Runtime warning:

```text
Footstep reached 218 logical voices
```

同じNode IDへ紐付ける。

---

## 12. Profiler Filter Language

例:

```text
category:Footstep state:virtual
cpu>0.2ms
bank:Battle wasm:true
```

大量データを扱えるようfilterを重視する。
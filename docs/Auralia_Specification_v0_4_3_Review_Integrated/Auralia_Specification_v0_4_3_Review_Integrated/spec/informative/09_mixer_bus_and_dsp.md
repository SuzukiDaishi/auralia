# 09. Mixer, Bus and DSP

> **Status: INFORMATIVE — superseded by v0.4.3 normative set on conflict.**


## 1. Bus TreeはContent Treeと別

```text
Content Tree
= playback semantics

Mixer Tree
= routing semantics
```

両者はStable ID参照で接続する。

---

## 2. Bus

Busは:

- input accumulation
- gain
- mute/solo
- effect chain
- send
- meter
- parent routing

を持つ。

```text
Master
├─ SFX
│  ├─ Character
│  ├─ Weapon
│  └─ Environment
├─ Music
├─ Voice
└─ Aux
```

---

## 3. Aux / Send / Return

Busから別BusへSend可能。

```text
SFX.Character
   ├─ dry → SFX
   └─ send → Reverb.Indoor
```

Pre/Post faderを選択可能。

---

## 4. DSP Chain

BusまたはVoiceにDSP chainを設定。

```text
Input
 ↓
Gain
 ↓
EQ
 ↓
Compressor
 ↓
WebCLAP Reverb
 ↓
Limiter
 ↓
Output
```

---

## 5. DSP Graph

複雑なDSPはGraphとして表現可能。

Node:

- Gain
- Biquad
- Delay
- Compressor
- Limiter
- Reverb
- Convolution
- Pitch
- Granular
- Envelope
- LFO
- Mixer
- Split
- Merge
- Spatializer
- WASM Processor
- WebCLAP
- Custom

---

## 6. Event GraphとDSP Graphは分離

重要:

```text
Event/Content
= control plane

DSP Graph
= signal plane
```

Event Graphにsample-by-sample signal processingを混ぜない。

---

## 7. Parameter Binding

ParameterからDSP Parameterへcurve mapping。

```text
Game Speed
   ↓ curve
Filter Cutoff
```

Rate:

- control-rate
- block-rate
- sample-accurate automation

を区別可能にする。

---

## 8. Snapshot

Mixer stateの一括変更。

例:

```text
Pause Snapshot
- Music: -8dB
- SFX: -12dB
- Voice: 0dB
- LPF Master: 4kHz
```

Snapshotはblend可能にする。

---

## 9. Sidechain

Bus meter/envelopeを別DSPへ入力。

例:

```text
Voice
 ↓ detector
Music Compressor Sidechain
```

---

## 10. Metering

各Bus:

- peak
- RMS
- LUFS optional
- clipping
- active voices
- DSP CPU
- latency
- tail

Profilerに送る。

---

## 11. Latency

各DSP Nodeはlatency samplesを報告可能。

Graph compilerが必要に応じてdelay compensationを行う。

Realtime gameではautomatic PDCをprofileでoffにする選択肢も持つ。

---

## 12. Tail

Reverb/Delay等はtail durationを報告可能。

Voice stop後もtail-only DSP processingを継続できる。

---

## 13. Stem Output

Master以外もhostへexport可能。

用途:

- DAW
- broadcast
- capture
- debugging
- game streaming

`ExportBus`属性で明示する。

---

## v0.4: Bus / Category / Snapshotの分離

```text
Bus
  signal routing

Category
  logical grouping / voice policy / global control

Snapshot
  temporary property override layer
```

この3者はUI・DSL・Runtime IDを別々に持つ。

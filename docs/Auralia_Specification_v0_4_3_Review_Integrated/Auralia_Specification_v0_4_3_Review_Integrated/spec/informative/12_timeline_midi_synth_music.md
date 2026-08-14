# 12. Timeline, MIDI, Synth and Interactive Music

> **Status: INFORMATIVE — superseded by v0.4.3 normative set on conflict.**


## 1. TimelineはPlayable

Timeline自体もPlayableである。

```text
Timeline
├─ Audio Track
├─ MIDI Track
├─ Synth Track
├─ Automation Track
├─ Marker Track
└─ Event Track
```

---

## 2. Transport

Timelineはsample-based internal transportを持つ。

情報:

- sample position
- seconds
- beat
- bar
- tempo
- time signature
- loop region

---

## 3. Tempo Map

複数tempoを許容。

```text
bar 1: 120 BPM
bar 17: 140 BPM
```

sample <-> beat変換テーブルをcompile時に生成可能。

---

## 4. Audio Track

Clip:

```text
media id
start
offset
duration
loop
fade in/out
gain
pan
time stretch optional
```

---

## 5. MIDI Track

Clip:

- MIDI file
- inline note sequence
- channel
- transposition
- velocity scaling

Synthを参照。

---

## 6. Synth

Synthは:

- Builtin Synth
- Raw WASM
- WebCLAP Instrument

のいずれでもよい。

```text
MIDI
 ↓
Synth WASM
 ↓
Audio
 ↓
Bus
```

---

## 7. Interactive Music

Music Segment:

```text
Intro
LoopA
LoopB
Combat
Victory
Outro
```

Transition:

- immediate
- next beat
- next bar
- marker
- quantized boundary
- crossfade
- transition segment

---

## 8. Music State

例:

```text
Intensity 0.0
  drums minimal

Intensity 0.5
  bass added

Intensity 1.0
  full orchestra
```

Layer/Blend/Timeline Automationを組み合わせる。

---

## 9. Stinger

Music transportに同期してone-shotを鳴らす。

```text
trigger stinger
quantize next beat/bar
```

---

## 10. Sample Accurate MIDI

MIDI eventはrender block内sample offsetを持つ。

```text
NoteOn at +37 samples
```

Synth ABIにもsample offset付きevent queueを渡す。

---

## 11. TimelineとEvent

Timeline trackからEventをtrigger可能。

逆にGame EventからTimeline transition可能。

Control Planeとして統一する。

---

## 12. Offline / Web

同一Timeline semanticsをWeb/Native/WASIで使用する。
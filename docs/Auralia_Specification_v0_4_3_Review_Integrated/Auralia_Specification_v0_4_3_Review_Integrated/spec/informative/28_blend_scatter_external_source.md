# 28. Blend, Scatter and External Sources

> **Status: INFORMATIVE — superseded by v0.4.3 normative set on conflict.**


## 1. Continuous Blend

Switchはdiscrete。
Blendはcontinuous。

```text
RPM = 1200 -> Idle mostly
RPM = 3000 -> Idle/Mid crossfade
RPM = 6500 -> High
```

---

## 2. Blend Model

```auralia
blend RPM {
    1000 => Idle;
    3000 => Mid;
    6500 => High;

    interpolation equal_power;
}
```

Child:

- Audio
- Timeline
- Synth
- Generator
- Layer
- Reference

を許可。

---

## 3. 2D Blend

将来:

```text
X = RPM
Y = Load
```

2D blend spaceも可能。

ただしv0.4では1Dを必須、2Dはreserved。

---

## 4. Scatter Generator

Ambient / debris / birds / machinery等向け。

設定:

```text
spawn interval
density
probability
max simultaneous
position distribution
gain random
pitch random
source random
seed
distance
orientation
```

---

## 5. Spatial Distribution

```text
Point
Circle
Sphere
Box
Surface
AroundListener
AroundEmitter
CustomProvider
```

---

## 6. Deterministic Scatter

Seed指定でOffline Render / Network replay時に再現可能にする。

---

## 7. External Source

Auralia `Source`を一般化。

```text
EmbeddedMedia
BankMedia
ExternalFile
MemoryBuffer
HostStream
GeneratedPCM
URL/WebResource
```

URLをCore Runtimeが直接fetchするのではなく、Host I/O abstractionを介する。

---

## 8. Programmer Sound相当

Authoring:

```auralia
external_source DialogueLine {
    slot "voice.current";
    format audio;
}
```

Runtime:

```text
instance.bind_external("voice.current", source_handle)
```

---

## 9. Source Resolution Timing

```text
Before Play
On Trigger
Async Late Resolve
```

基本はBefore Play。
Late Resolveはexplicit policy。

---

## 10. Missing External Source Policy

```text
FailEvent
SkipSource
UseFallback
Wait(timeout)
```

---

## 11. External MIDI/Event

External SourceはAudioだけでなく:

- MIDI/Event stream
- generated note sequence

も許可可能。

AuraliaのEvent Domainと統合する。

---

## 12. Security

Standalone untrusted Bankから任意filesystem pathを開かない。

Bankはlogical source requestを行い、
Hostがcapabilityに応じてresolveする。
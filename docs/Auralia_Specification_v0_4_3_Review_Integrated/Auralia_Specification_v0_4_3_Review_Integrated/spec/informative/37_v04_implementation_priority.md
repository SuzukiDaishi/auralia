# 37. v0.4 Implementation Priority and Prototype Plan

> **Status: INFORMATIVE — superseded by v0.4.3 normative set on conflict.**


## 1. 0.4仕様と0.4実装は分ける

仕様上はProduction Middleware全体を定義するが、
prototypeでは順序を守る。

---

## Phase A — Voice Foundation

実装:

- Logical voice
- Physical voice
- Virtual voice
- priority
- global/object/category limit
- voice stealing
- profiler reason

これがないままScatter/Spatialを増やさない。

---

## Phase B — Streaming Foundation

- I/O provider
- async read
- PCM + Opus/Vorbis候補
- resident/stream
- prefetch
- starvation profiler

---

## Phase C — Logical Control

- Category
- Snapshot
- Action
- AudioScope
- callback queue

---

## Phase D — Content Essentials

- Blend
- External Source
- Scatter
- Marker

---

## Phase E — Spatial

- emitter/listener
- attenuation
- HRTF/stereo backend
- occlusion parameter

Rooms/Portalsは後。

---

## Phase F — Tooling

- Property Matrix
- Voice Profiler
- Reference Viewer
- Bank Why Included
- runtime source jump

---

## Phase G — Localization

- language asset
- language bank
- external dialogue
- localization matrix

---

## 2. 最小Production Demo

`AuraliaGameAudioDemo`

シーン:

```text
Player
Footstep
Weapon
Forest
Music
Dialogue
```

検証:

### Footstep

- Folder inheritance
- Random no-repeat
- Category limit
- per-character scope
- physical/virtual voices

### Weapon

- Layer
- Blend(distance)
- Action callback
- Snapshot indoor/outdoor

### Forest

- Scatter generator
- virtualization
- streaming ambience

### Music

- streaming/prefetch
- MIDI
- generator
- WebCLAP synth
- snapshot ducking

### Dialogue

- external source
- localization
- dialogue ducking

### Runtime

- native
- web
- same `.abank`
- profiler

---

## 3. Success Criteria

```text
500 logical voices
<= configured physical budget
no RT allocation
predictable voice stealing
streaming without starvation
same event semantics Web/Native
semantic source trace from every live voice
```

実際の数値性能目標はprototype benchmark後に決める。
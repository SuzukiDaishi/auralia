# 03. Authoring Domain Model

> **Status: INFORMATIVE — superseded by v0.4.3 normative set on conflict.**


## 1. 4 Domain

Authoringモデルは大きく4つに分ける。

```text
Project
├─ Content Domain
├─ Mixer Domain
├─ Control Domain
└─ Deployment Domain
```

---

## 2. Content Domain

「何をどう鳴らすか」を表現する。

Content Treeに含まれる代表ノード:

- Audio
- MIDI
- Synth
- Procedural
- Timeline
- Random
- Sequence
- Layer
- Switch
- Blend
- Reference
- Delay/Wait
- Trigger
- Event
- Playlist
- SubTimeline

### 2.1 Playable

これらの共通抽象を `Playable` とする。

```text
Playable
├─ AudioSource
├─ MidiSource
├─ SynthSource
├─ ProceduralSource
├─ Timeline
├─ RandomContainer
├─ SequenceContainer
├─ LayerContainer
├─ SwitchContainer
└─ Reference
```

Playableは最終的にVoiceまたはSub-playableを生成する。

---

## 3. Content Tree例

```text
SFX
├─ Character
│  └─ Footstep
│     └─ Switch(Surface)
│        ├─ Grass
│        │  └─ Random
│        │     ├─ grass_01.wav
│        │     ├─ grass_02.wav
│        │     └─ grass_03.wav
│        └─ Stone
│           └─ Random
│              ├─ stone_01.wav
│              └─ stone_02.wav
└─ Weapon
   └─ Rifle
      ├─ Fire
      ├─ Reload
      └─ DryFire
```

親子関係は再生セマンティクスを持つ。

---

## 4. Mixer Domain

「信号をどこへ流すか」を表す。

```text
Master
├─ SFX
│  ├─ Character
│  ├─ Weapon
│  ├─ Environment
│  └─ UI
├─ Music
├─ Voice
└─ Aux
   ├─ Indoor
   └─ Outdoor
```

Mixer Treeの親子関係はsignal routingを表す。

Content Treeとは独立する。

---

## 5. Control Domain

制御系をまとめる。

- Parameter
- State
- Switch Definition
- Curve
- Attenuation
- Game Variable
- Snapshot Definition
- Modulator
- Envelope/Automation binding

### Parameter Scope

- Global
- Object
- Event Instance
- Voice
- Bus

---

## 6. Deployment Domain

Bank / Platform / Language / Quality Profileを扱う。

```text
Banks
├─ Init
├─ Player
├─ LevelForest
├─ Music
└─ VoiceJP
```

Deployment TreeはContent TreeともMixer Treeとも別。

---

## 7. Object Identity

すべてのAuthoring ObjectはStable GUIDを持つ。

```text
Object {
  id: UUID
  type
  name
  parent
  refs[]
}
```

ObjectをWork Unit間で移動してもGUIDは変わらない。

---

## 8. Ownership TreeとReference Graph

UIの基本表示はTreeだが、内部は共有参照を許容する。

```text
Ownership = Tree
Reference = Graph
```

例:

```text
Rifle.Fire ──→ SharedTail
Explosion ───→ SharedTail
```

SharedTail自体のownerは一つだけ。

---

## 9. Output Bus

PlayableはMixer Tree内のBusをStable IDで参照する。

```text
Content:
/SFX/Character/Footstep

Output:
/Master/SFX/Character
```

Logical pathは編集支援用で、ReleaseではStable IDへ解決する。

---

## 10. Event

ゲームから呼び出す最上位API単位。

EventはPlayable rootを参照する。

```text
Event
├─ id
├─ name
├─ root_playable
├─ default_parameters
├─ output override
└─ metadata
```

Event自体とPlayableを完全同一にしないことで、Alias / Versioning / API stabilityを持たせやすくする。

---

## v0.4 Addendum: Organizational / Playable / Processor / Control / Policy

v0.4ではAuthoring Objectを以下の視点で再整理する。

```text
Organizational
  Folder / Work Unit / Collection

Playable
  Audio / Timeline / Random / Sequence / Layer / Switch / Blend / Generator

Processor
  DSP / Note Processor / Instrument / WebCLAP / WASM

Control
  Parameter / State / Switch / Automation / Action

Policy
  Category / Voice Policy / Snapshot / Media Profile
```

`Folder`はruntime playback objectではなく、Property Default/InheritanceのAuthoring scope。

`Category`はMixer Busとは別のLogical Policy Domain。

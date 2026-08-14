# 25. Voice, Polyphony and Virtualization

> **Status: INFORMATIVE — superseded by v0.4.3 normative set on conflict.**


## 1. Voiceを正式なRuntime Entityにする

Auralia v0.4ではVoiceを以下のLifecycleで定義する。

```text
Scheduled
   ↓
Logical
   ↓
┌───────────────┐
│ Physical      │
│ Virtual       │
└───────────────┘
   ↓
Releasing
   ↓
Finished
```

### Logical Voice

再生位置・loop・event state・parameter stateは存在する。

### Physical Voice

実際に以下を消費する。

- Decoder
- Resampler
- DSP
- Spatializer
- Mixer input
- Plugin state

### Virtual Voice

時間進行は維持できるが、重いaudio processingを停止または簡略化する。

---

## 2. Virtualization Behavior

Playable / Folder Defaultで指定可能。

```text
when_inaudible:
  ContinuePhysical
  Virtualize
  Kill

when_reactivated:
  ResumePosition
  Restart
  ResumeFromLoop
```

Finite one-shotとloopではデフォルトを変えてよい。

---

## 3. Playback Limitは複数Layer

### Object Limit

```text
Rifle.Fire
max_instances = 4
```

### Per Game Object

各characterごとに4。

### Global

ゲーム全体で4。

### Category Limit

`Footstep` Category全体で32。

### Physical Voice Budget

Runtime全体で256。

これらは別概念であり、評価順を定義する。

---

## 4. 推奨評価順

新規Voice request:

```text
1. Play gate / cooldown
2. Event/Object instance limit
3. Category/group limit
4. Local Game Object scope limit
5. Logical voiceを作成
6. Physical budget評価
7. Physical or Virtual
```

---

## 5. Limit Exceeded Policy

```text
RejectNew
StopOldest
StopNewest
StopQuietest
StopLowestPriority
VirtualizeVictim
VirtualizeNew
```

Releaseを伴うStopとimmediate killを区別する。

---

## 6. Priority

Priorityは0〜255等の単純整数でもよいが、
最終的には`VoiceScore`として評価する。

```text
Base Priority
+ Category Offset
+ Distance Adjustment
+ User/Game Parameter Adjustment
+ Age Policy
+ Critical Flag
```

ただし挙動が予測不能にならないよう、debug時に最終score内訳を表示する。

---

## 7. Voice Scope

```text
Global
Runtime
GameObject
SoundObject/ScopeObject
EventInstance
Category
CustomScopeId
```

Auralia Game Objectとは別に、limit/action用の`AudioScope`を持つ案が有力。

例:

```text
Player1 Character Scope
Player2 Character Scope
```

同じCharacter dataでも別々にvoice limitを適用できる。

---

## 8. Voice Pool

Codec/Decoder Resourceに応じてpoolを分けることを許可。

```text
PCM
Opus
Vorbis
WASM Synth
Spatial Object
```

ただしUser APIにはなるべく隠蔽し、Profilerで確認可能にする。

---

## 9. Voice Stealing

候補比較:

```text
Priority first
then audibility
then age
```

基本を明文化し、Projectでoverride可能にする。

`Why killed?` Profiler:

```text
Voice #184 killed

Reason:
Physical voice limit 256

New:
Explosion
Priority 90

Victim:
Ambient_Bird_03
Priority 20
Audibility -48 dB
Age 12.4s
```

---

## 10. Virtual Voice Tick

Virtual中も必要なもの:

- timeline position
- loop count
- marker crossing
- optional callback
- parameter evolution

不要にできるもの:

- decode
- DSP
- convolution
- spatial rendering

Virtual tick frequencyを低下させる最適化も可能。

---

## 11. DSL例

```auralia
folder Ambient {
    defaults {
        voice {
            priority 20;
            virtualization Virtualize;
        }
    }
}

event Bird {
    voice {
        limit global 8;
        on_limit StopQuietest;
    }
}
```

---

## 12. UI

List Editor columns:

```text
Priority
Limit
Limit Scope
On Limit
Virtualization
Resume Mode
Physical?
Voice Count
```

Runtime接続時はEffective Voice状態も表示。
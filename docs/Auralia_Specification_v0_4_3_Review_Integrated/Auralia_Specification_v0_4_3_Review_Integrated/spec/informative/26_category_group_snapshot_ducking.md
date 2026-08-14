# 26. Category, Group, Snapshot and Ducking

> **Status: INFORMATIVE — superseded by v0.4.3 normative set on conflict.**


## 1. CategoryはMixer Busではない

Auralia v0.4では明確に分離する。

```text
Bus
= signal routing

Category
= logical membership / control / policy
```

一つのPlayable/Eventは複数Categoryへ所属可能。

例:

```text
PlayerFootstep
Categories:
- SFX
- Footstep
- Player
- Gameplay
```

Output Bus:

```text
/Master/SFX/Character
```

---

## 2. Categoryで可能な操作

Runtime:

```text
set_volume
pause
resume
stop
set_parameter
set_send_offset
apply policy
query voices
```

Authoring:

```text
voice limit
priority offset
ducking relation
default control mapping
```

---

## 3. Category Group

互いに排他的な分類にも対応する。

例:

```text
LanguageCategoryGroup:
  Japanese
  English
  French
```

ただし普通のtag-like Categoryは同時複数所属可能。

---

## 4. Category Scope

Globalだけではなく、AudioScopeにローカライズ可能。

```text
Category Footstep
global limit = 64

CharacterScope:
local limit = 4
```

---

## 5. Snapshot

SnapshotはMixer全体または対象property群への一時的Override Layer。

```text
Base Properties
   ↓
Snapshot A
   ↓
Snapshot B
   ↓
Runtime Result
```

複数Snapshotのblendを許容。

---

## 6. Snapshot対象

- Bus gain
- Bus mute
- Effect parameter
- Send
- LPF/HPF
- Spatial mix parameter
- Category gain
- optional control values

---

## 7. Snapshot Lifecycle

```text
Inactive
FadeIn
Active
FadeOut
Inactive
```

API:

```text
apply_snapshot(id, weight, fade)
release_snapshot(handle, fade)
set_snapshot_weight(handle, value)
```

---

## 8. Snapshot Conflict

同じPropertyに複数Snapshot。

Blend policy:

```text
Additive dB
Multiplicative
Linear
Max
Min
Override by priority
```

Property typeごとに規定する。

---

## 9. Ducking

DuckingはSidechain DSPだけに限定しない。

AuraliaではRuleとして表現。

```text
When Category(Dialogue) audible:
  Music gain -> -8 dB
  attack 80 ms
  release 350 ms
```

Trigger condition候補:

- active voice count > 0
- bus RMS threshold
- category audibility
- explicit parameter

---

## 10. REACT的Rule

```auralia
duck DialogueOverMusic {
    trigger category Dialogue;

    target category Music {
        gain -8db;
    }

    attack 80ms;
    release 350ms;
}
```

---

## 11. SnapshotとDuckingの使い分け

Snapshot:
- scene/game state由来
- explicit activate

Ducking:
- playback/audibility由来
- automatic reaction

DSP Sidechain:
- audio envelopeそのもの由来

3つを別機能として持つ。

---

## 12. UI

Category List:

```text
Name       Voices  Limit  Priority  Gain  Membership
Dialogue      2      4       90     0dB     142
Music         1      2       80     0dB      24
Footstep     18     32       40     0dB     320
```

Snapshot editor:

```text
PauseMenu
Bus          Property      Base     Snapshot
Music        Gain           0dB      -8dB
SFX          Gain           0dB     -10dB
Master       LPF          20kHz       5kHz
```
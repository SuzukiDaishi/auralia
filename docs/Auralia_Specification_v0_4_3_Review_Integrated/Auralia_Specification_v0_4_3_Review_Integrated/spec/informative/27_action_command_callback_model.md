# 27. Action, Command, Callback and Marker Model

> **Status: INFORMATIVE — superseded by v0.4.3 normative set on conflict.**


## 1. Actionを共通Control Eventにする

従来製品ではEvent Action / Action Track / Command Instrument等として存在する機能を、
Auraliaでは共通`Action`として定義する。

---

## 2. Action Type

Playback:

```text
Play
Stop
Pause
Resume
Seek
Restart
```

Control:

```text
SetParameter
RampParameter
IncrementParameter
SetState
SetSwitch
Trigger
```

Mix:

```text
ApplySnapshot
ReleaseSnapshot
SetCategoryGain
SetBusGain
```

Structure:

```text
EnableLayer
DisableLayer
SetExternalSource
```

Application:

```text
EmitCallback
EmitUserEvent
```

---

## 3. Trigger Source

Actionを発生できるもの:

- Event start
- Event stop
- Timeline marker
- Beat/bar
- Parameter threshold
- State transition
- Note/Event Stream event
- Voice end
- External trigger
- Category condition

---

## 4. Action Scope

```text
ThisInstance
ThisGameObject
AudioScope
Category
Global
NamedTarget
```

---

## 5. Timeline Marker

Markerは単なるラベルではなくtyped markerにする。

```text
Label
LoopStart
LoopEnd
Exit
Transition
Callback
BeatSync
User
```

---

## 6. Callback

Application callbackはRT threadで直接user codeを呼ばない。

```text
Audio Thread
  ↓ lock-free callback queue
Game/Main Thread
  ↓ dispatch
User Callback
```

Callback payload:

```text
event_id
instance_id
marker_id
sample_time
user_data_id
```

---

## 7. Sample Accuracy

Action自身はsample timestampを持つ。

Block内:

```text
frame offset 37:
  SetParameter
frame offset 112:
  Trigger Note
```

---

## 8. DSL

```auralia
timeline Reload {
    marker "mag_out_done" at 420ms {
        action callback ReloadMagOutDone;
    }

    marker "bolt" at 810ms {
        action play BoltClick;
    }
}
```

Conditional:

```auralia
when Health < 0.2 crossing_down {
    action apply_snapshot LowHealth fade 200ms;
}
```

---

## 9. Action VM

RuntimeではActionを小さなopcodeへcompile。

例:

```text
ACT_PLAY
ACT_STOP
ACT_SET_PARAM
ACT_APPLY_SNAPSHOT
ACT_CALLBACK
```

任意script VMを導入しない。

複雑すぎるロジックはGame側またはWASM extensionへ逃がす。

---

## 10. Debugging

Profiler:

```text
23:14:02.114  Event Reload started
23:14:02.534  Marker mag_out_done
23:14:02.534  Callback queued
23:14:02.924  Action Play BoltClick
```

Source Nodeへjump可能。
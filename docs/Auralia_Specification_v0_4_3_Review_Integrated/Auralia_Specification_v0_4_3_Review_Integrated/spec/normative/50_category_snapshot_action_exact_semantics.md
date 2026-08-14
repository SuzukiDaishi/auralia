# 50. Category, Snapshot and Action Exact Semantics

**Status: NORMATIVE**

## 1. Category membership

An Event/Playable may have zero or more Categories.

Membership is resolved statically and resolved from ResourceId authoring membership into a sorted CategoryIndex list in EventTable.

Duplicate membership is removed at compile time.

---

## 2. Category operations

Category state is scoped.

Key:

```text
(CategoryId, AudioScopeHandle)
```

If no local state exists, lookup falls back parent AudioScope then global scope.

---

## 3. Category gain

Additive dB modifier.

Parent AudioScope category gain and child local gain are additive.

---

## 4. Category pause

If any applicable Category state pauses an instance:
- event-local timeline pauses
- voices output silence
- streaming may suspend read-ahead after maintaining 2 blocks safety
- runtime sample clock continues

Resume continues local position.

---

## 5. Category stop

Stop applies to all matching active instances in target scope subtree.
Each receives requested fade/release.

---

## 6. Snapshot representation

Snapshot contains typed modifiers, NOT complete serialized Mixer state.

Required modifier kinds:

```text
AddDb
AddSemitone
Multiply
LerpTo
OverrideBool
OverrideEnum
```

---

## 7. Snapshot ordering

Each active SnapshotInstance has:

```text
priority i16
activation_serial u64
weight f32
```

Sorted:
`priority ascending, activation_serial ascending`.

Composition follows Property Resolution Contract.

---

## 8. Snapshot activation

Apply action creates independent SnapshotInstance handle.

Applying same definition twice creates two instances unless `singleton=true` authored.

Singleton re-apply ramps existing instance to new target weight.

---

## 9. Snapshot fade

Fade uses sample-domain linear weight unless Snapshot declares curve:

```text
Linear
SmoothStep
EqualPower
```

---

## 10. Action execution

Actions are executed at exact sample offsets according to Time Contract.

Action target resolution occurs at execution time, not compile time for dynamic handles/scopes.

---

## 11. Stop action target sets

Target enumeration MUST be sorted by EventInstance serial before applying stop.
This guarantees deterministic behavior when stop triggers secondary callbacks/actions.

---

## 12. Recursive action prevention

Within one sample timestamp, action recursion depth limit = 32.

Exceeding:
- remaining recursive actions at that timestamp are dropped
- diagnostic `ACTION_RECURSION_LIMIT`
- render continues

---

## 13. Callback

EmitCallback action only queues record.
It never invokes host code in render.

---

## 14. State/Switch

State/Switch changes at sample offset apply before Play/NoteOn at same timestamp due to event ordering contract.


---

## 15. Category membership timing

Category membership is immutable for an EventInstance in Core v1 and is captured from the resolved Event/Playable data at creation/entry. Runtime may change Category state, not mutate authored membership.

## Callback/Trigger payload

EmitCallback/Trigger carries authored local `u32` identifier plus EventInstance handle/source ResourceId in runtime trace/callback. Labels are resolved by Presentation/Symbol metadata.

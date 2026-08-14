# 42. Runtime Object Lifecycle, Bank Unload and Hot Reload

**Status: NORMATIVE**

## 1. Ownership hierarchy

```text
Runtime
├─ Published Bank Generations
├─ AudioScopes
├─ EventInstances
│  ├─ PlayableInstances
│  └─ LogicalVoices
│     └─ optional PhysicalVoice resources
└─ SnapshotInstances
```

---

## 2. Bank generation

Every published load/reload of a logical Bank creates an immutable BankGeneration.

An EventInstance holds a strong reference to the BankGeneration it was created from.

Therefore:

- hot reload MUST NOT mutate active instances in place
- existing instances continue using old generation
- new plays resolve to newest published generation

---

## 3. Bank unload

`bank_unload(handle)` performs:

```text
1. public Bank handle becomes retired
2. new plays through that handle are rejected
3. generation is removed from default resolution
4. active instances keep internal strong references
5. resources are freed when final internal reference reaches zero
6. BANK_FREED callback is emitted
```

Unload MUST NOT abruptly stop active voices unless caller explicitly invokes stop.

---

## 4. Hot reload

Hot reload with same Bank logical identity:

```text
load generation N+1
validate
prepare
publish atomically at render boundary
retire generation N for new plays
```

v0.4.1 does NOT migrate existing EventInstances between generations.

---

## 5. EventInstance

Created by `event_create` in `Prepared`, or by convenience Play API which creates and immediately schedules it.

Lifecycle:

```text
Prepared
  ↓ event_start
Scheduled
  ↓ scheduled sample
Active
  ↓ stop/body complete
Releasing
  ↓
Finished
```

Prepared instances may receive instance Parameters and ExternalSource bindings before start.

Ends when:
- root playable completes and all required tails complete
- explicitly stopped and release completes
- fatal runtime error terminates it

EventInstance handle remains valid through `Releasing`, then becomes stale.

---

## 6. DSP tail

Stopping a source may leave a tail processor.

A tail retains only resources required for tail rendering.
It MUST NOT keep the entire Event graph alive when unnecessary.

Tail ends when:
- processor reports zero tail remaining, or
- declared maximum tail samples reached

Infinite tail is forbidden in v1; plugins MUST report a finite max tail or `NO_TAIL`.

---

## 7. ExternalSource lifetime

When bound, runtime increments an internal reference.

Provider release is delivered outside Render Thread after all voices stop referencing it.

Host MUST keep source data/provider object valid until release callback.

---

## 8. AudioScope lifecycle

Destroying an AudioScope:

default behavior:

```text
Stop children with 0 ms release override? NO.
```

Instead:
- scope enters `Closing`
- no new instances may attach
- existing instances receive their authored stop/release behavior
- child scopes recursively close
- scope handle becomes stale after children/instances finish

A force-destroy API MAY terminate immediately and is explicitly named `force_destroy`.

---

## 9. Runtime destroy

Runtime destroy force-terminates all remaining instances after host has stopped calling render.
No audio-tail guarantee applies after runtime destroy.

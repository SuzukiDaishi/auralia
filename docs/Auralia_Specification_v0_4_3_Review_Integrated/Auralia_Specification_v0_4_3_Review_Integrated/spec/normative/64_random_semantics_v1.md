# 64. Event Random Semantics v1

**Status: NORMATIVE**

## 1. Scope

This RNG is for Event/Container/Scatter control decisions.

DSP/noise generators may use their own explicitly declared RNG.

---

## 2. Instance seed

For each EventInstance:

```text
seed_digest = SHA-256(
  ASCII("AURALIA_EVENT_RNG_V1")
  || u64_le(runtime_random_seed)
  || u64_le(EventInstanceSerial)
  || Event ResourceId[16]
)

state = u64_le(seed_digest[0..8])
```

---

## 3. Draw function: SplitMix64

Every draw:

```text
state = state + 0x9E3779B97F4A7C15
z = state
z = (z ^ (z >> 30)) * 0xBF58476D1CE4E5B9
z = (z ^ (z >> 27)) * 0x94D049BB133111EB
result = z ^ (z >> 31)
```

All arithmetic modulo 2^64.

---

## 4. Node isolation

Each Random/Scatter node maintains its own draw state initialized:

```text
node_state =
u64_le(SHA-256(
  u64_le(instance state initial seed)
  || Node ResourceId[16]
  || u64_le(event_local_node_activation_serial)
)[0..8])
```

Anonymous nodes use compiler-derived stable local node ordinal in place of ResourceId.

---

## 5. Uniform integer

To choose `[0,n)` without modulo bias:

```text
threshold = (-n) mod n   in u64 arithmetic
repeat r = draw()
until r >= threshold
return r % n
```

---

## 6. Uniform float

```text
u = (draw() >> 11) * (1.0 / 9007199254740992.0)
```

computed in f64, range `[0,1)`.

---

## 7. Weighted selection

- negative/NaN/infinite weight => compile error
- zero weights ignored
- if total weight == 0 => runtime diagnostic + choose uniform among all children
- accumulate weights in child order using f64
- `target = uniform_float * total`
- choose first cumulative value strictly greater than target
- final child is fallback for rounding

---

## 8. avoid_last

History stores selected child NodeIndex.

Before selection, candidates appearing in the last N selections are excluded.

If exclusion removes every positive-weight candidate:
- clear history
- perform selection
- record result

---

## 9. ShuffleBag

At bag creation:
- candidate list in authored child order
- remove zero-weight children only if weights are used
- v1 ShuffleBag ignores numeric weights other than zero/nonzero
- Fisher-Yates from end to start using uniform integer draws

After bag consumed:
- rebuild/shuffle
- if avoid_last would reject first bag item, swap it with earliest permissible item; if none, clear history

---

## 10. Determinism

No system entropy, wall clock, pointer address, thread scheduling or unordered-map iteration may enter Event RNG.


`event_local_node_activation_serial` is EventInstance-local and is incremented only for activations of that semantic node in that EventInstance. Unrelated instances cannot perturb its sequence.

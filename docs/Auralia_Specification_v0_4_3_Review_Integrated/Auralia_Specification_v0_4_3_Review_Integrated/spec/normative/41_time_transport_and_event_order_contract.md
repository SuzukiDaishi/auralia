# 41. Time, Transport and Event Ordering Contract

**Status: NORMATIVE**

Runtime sample rate is fixed at Runtime creation. `RuntimeSampleTime` is `u64` samples from Runtime creation.

## Portable Bank time

Bank-authored non-media time uses:

```text
AuraliaTimeTick = u64
1,000,000,000 ticks / second
```

Compiler converts seconds/milliseconds, bar/beat through tempo map, and `samples` through project `authoring_sample_rate` into TimeTicks. Source-media loop/start/end positions remain source samples.

At Bank publication:

```text
runtime_samples = round_half_up(time_ticks * runtime_sample_rate / 1_000_000_000)
```

Multiply MUST use at least 128-bit integer precision.

Therefore one Bank preserves authored wall-clock timing across 44.1/48 kHz Runtime rates.

`500samples` means 500 samples at `authoring_sample_rate`, not Runtime sample rate.

## Same-sample order

1. NoteOff / VoiceRelease
2. Parameter / Control
3. State / Switch
4. Stop / Pause actions
5. NoteOn / Play
6. Marker / User callback

Within class: source NodeIndex ascending, then insertion serial ascending.

EventStream block timestamps are `u32 sample_offset`. Note pitch is f32 semitone (`69.0=A4`), velocity `[0,1]`, NoteId `u64`.

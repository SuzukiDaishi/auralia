# 45. Auralia Audio IR v1

**Status: NORMATIVE**

AudioIR is ASD1 structured data. Child-node references use `NodeIndex`; resource tables use their own typed indices.

Playable node kinds: AudioSource, ExternalSource, Random, Sequence, Layer, Switch, Blend1D, Timeline, Instrument, Generator, Reference, Scatter.

Common node:

```text
kind u16
flags u16
resource_index ResourceIndex/INVALID
property_set_index PropertySetIndex
payload kind-specific
```

AudioSource media positions are source samples.
ExternalSource timeout is TimeTick and fallback is NodeIndex.
Random children are NodeIndex + weights.
Sequence/Layer children are NodeIndex.
Switch cases point NodeIndex.

Blend1D stores points `(x,NodeIndex)`, curve Linear/EqualPower, `release_ticks`. Parameter is evaluated every block. Newly non-zero child starts; child reaching zero ramps to zero over release then stops; if later reactivated it restarts. Default release 5 ms.

Timeline node stores only `timeline_index TimelineIndex`; canonical body is TimelineTable.

Instrument consumes EventStream and emits audio. One Instrument Playable counts as one Auralia LogicalVoice; synth-note polyphony inside plugin is plugin-internal.

Actions: Play, Stop, Pause, Resume, SetParameter, RampParameter, SetState, SetSwitch, ApplySnapshot, ReleaseSnapshot, EmitCallback, Trigger. Authored durations are TimeTicks.

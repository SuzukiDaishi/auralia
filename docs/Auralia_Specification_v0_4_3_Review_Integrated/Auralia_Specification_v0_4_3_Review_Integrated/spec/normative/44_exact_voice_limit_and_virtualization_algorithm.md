# 44. Exact Voice Limit, Audibility and Virtualization Algorithm

**Status: NORMATIVE**

Admission order: Event/Playable limit → AudioScope limit → Category limit → LogicalVoice → Physical budget.

## Victim ordering

StopLowestPriority and VirtualizeVictim:
`(effective_priority, audibility_q8, start_sample, voice_serial)` ascending.

StopQuietest:
`(audibility_q8, effective_priority, start_sample, voice_serial)` ascending.

StopOldest:
`(start_sample, voice_serial)` ascending.

RejectNew/VirtualizeNew choose no existing victim.

## Deterministic audibility

Victim decisions use signed Q8 dB, `1 unit = 1/256 dB`. Each contributing gain is quantized round-half-away-from-zero before summing.

Included: source/base gain, instance gain, Category gain, Snapshot gain, Attenuation gain, resolved Bus fader gain along parent path.
Excluded: DSP dynamics, compressor reduction, reverb returns, HRTF direction gain and meters.

Emitter/listener positions are quantized to integer millimeters for scoring; distance uses integer squared distance + integer square root. Attenuation score uses document 68 fixed-point interpolation. There is no “estimate unavailable” path.

## Physical budget

When full, compare new voice to Physical voices with StopLowestPriority tuple. Existing loser virtualizes if allowed; otherwise body is stolen. New loser virtualizes if allowed, else becomes `FinishedBeforeAudible` and parent lifecycle proceeds as immediate body completion.

## De-click

Stolen body does not hard-zero by default. Runtime emits a lightweight 2 ms linear de-click from the last rendered sample to zero; it is not a PhysicalVoice and has no decoder/DSP/plugin state. Configurable 0–10 ms.

## Virtual defaults

Modes: Auto, Advance, RestartOnPhysical, PauseTimeline, Kill.
Auto resolves loop→Advance; one-shot→Kill before first audible block after 100 ms below threshold, then Advance after first audible render.
Default threshold -60 dB, reactivation hysteresis +3 dB.

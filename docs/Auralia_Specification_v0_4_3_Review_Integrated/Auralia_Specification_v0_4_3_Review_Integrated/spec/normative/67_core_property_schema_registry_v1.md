# 67. Core Property Schema Registry v1

**Status: NORMATIVE**

Machine-readable source of truth: `schemas/core_properties_v1.json`.
Compiler, Runtime and Studio MUST agree with it.

Composition kinds: AdditiveDb, AdditiveSemitone, MultiplicativeRatio, PriorityInteger, ReplaceEnum, ReplaceResource, ReplaceList, CompileOnly.

Pitch random is stored as semitone min/max. Authoring `pitch_random 3%` converts playback-rate ratios to semitones; `pitch_random 0.5st` means symmetric ±0.5 st.

MediaResidency authoring values: Auto, Resident, Stream, Prefetch. Auto resolves ShortSFX→Resident, Dialogue→Stream, Music→Stream, Generic→Resident. External is a Playable source kind, not residency.

VoiceLimitScope: Object, PerAudioScope, Global. Category limit belongs to CategoryTable.

SpatialMode: TwoD, ThreeD.

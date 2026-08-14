# 70. Debug and Introspection API v1

**Status: NORMATIVE for Studio/Debug**

Diagnostic record contains severity/code/classification, RuntimeSampleTime, RuntimeHandle, ResourceId and numeric context fields.

Required debug functions include effective-property breakdown, Bus solo/mute, DSP bypass, Live Tuning set/remove/clear, runtime state queries and faulted-plugin reset.

Effective breakdown stages: StaticBase, LiveTuning, Binding, Instance, Category, Snapshot, Spatial, Bus, Effective.

Voice Decision Log stores reject/kill/virtualize/promote with reason, victim/winner ResourceId/handle, priority, audibility_q8, start sample and serial; records persist after victim disappears.

Faulted plugin reset recreates processor at next block, resets plugin-internal state, and leaves it Faulted with diagnostic if recreation fails.

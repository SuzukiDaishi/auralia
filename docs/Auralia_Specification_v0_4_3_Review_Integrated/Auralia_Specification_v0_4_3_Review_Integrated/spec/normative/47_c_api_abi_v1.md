# 47. C API / ABI v1

**Status: NORMATIVE**

RuntimeConfig includes: sample_rate, max_block_frames, output_layout, max_bank_handles, max_scope_handles, max_event_instances, max_logical_voices, max_physical_voices, max_snapshot_instances, max_actions_per_block, command_queue_capacity, callback_queue_capacity, critical_callback_capacity, diagnostic_queue_capacity, profiler_queue_capacity, max_io_requests, random_seed.

Core output layouts: Mono, Stereo, 5.1, 7.1, 7.1.4. Arbitrary custom channel counts are FUTURE.

## Bank/query

Required APIs include bank load/mount/unload/default play plus export count/enumeration/find by name.

## Event lifecycle

Required:

```text
auralia_event_create
auralia_event_start
auralia_event_start_at
auralia_event_play
auralia_event_play_resolved
auralia_event_stop
auralia_event_pause
auralia_event_seek
auralia_event_get_state
auralia_event_get_position
auralia_event_get_duration_hint
```

Seek supports seekable AudioSource/Timeline roots; otherwise UNSUPPORTED_FEATURE. Duration may be unknown/infinite.

## Control

Scope/instance parameter setters, scheduled variants, `auralia_parameter_ramp_f32`, State/Switch setters.

## Category/Snapshot

Category gain/pause/stop; Snapshot apply/release/set_weight. Snapshot handle invalidates automatically after release reaches zero and terminal callback is acknowledged/dispatched.

## Callback ABI

```c
typedef struct AuraliaCallbackRecord {
  uint32_t struct_size, type;
  uint64_t runtime_sample_time, handle;
  uint8_t resource_id[16];
  uint32_t marker_or_user_id, flags;
  uint64_t user_data;
} AuraliaCallbackRecord;
```

Required callback types: EventStarted, EventFinished, Marker, User, Trigger, BankFreed, SnapshotFinished.

Required APIs: `auralia_runtime_set_callback`, `auralia_runtime_dispatch_callbacks`.

## Diagnostics

`auralia_runtime_diagnostic_count`, `auralia_runtime_pop_diagnostic`; full record in 70.

## ExternalSource

Required creators: audio bytes, audio stream, event stream; release; bind-to-instance. Generated PCM must use a conforming processor/ring provider, never arbitrary Render-thread host callback.

## I/O

`auralia_runtime_set_io_provider` and `auralia_io_complete` are part of C ABI.

## Locale

`auralia_runtime_set_locale` changes default for **future EventInstance creation**. EventInstance captures locale; an active sequence does not switch languages midway.

Debug/introspection APIs are document 70 and MAY be removed in shipping builds.

# 48. Auralia WASM / WebCLAP Processing ABI v1

**Status: NORMATIVE**

## 1. Portable module rule

A Core-v1 portable Auralia WASM plugin:

- is wasm32
- exports memory named `memory`
- imports **nothing**

`auralia_host` imports are reserved for a future negotiated extension and are not Core v1.

---

## 2. Plugin kinds

```text
1 AudioEffect
2 Instrument
3 AudioGenerator
4 EventProcessor
5 EventGenerator
```

---

## 3. Required exports

```text
auralia_abi_version() -> i32             // 1
auralia_plugin_kind() -> i32
auralia_create() -> i32                  // instance id >0
auralia_destroy(instance: i32)
auralia_prepare(instance, sample_rate, max_frames, in_channels, out_channels) -> i32
auralia_layout_ptr(instance) -> i32
auralia_process(instance, frames, input_event_count) -> i32
auralia_reset(instance)
```

---

## 4. ProcessLayout v1

`auralia_layout_ptr` points to exactly 96 bytes:

```text
 0  u32 input_audio_base
 4  u32 output_audio_base
 8  u32 input_event_base
12  u32 input_event_capacity
16  u32 output_event_base
20  u32 output_event_capacity
24  u32 output_event_count_ptr
28  u32 input_stride_frames
32  u32 output_stride_frames
36  u32 max_frames
40  u32 in_channels
44  u32 out_channels
48  u32 flags
52  u32 reserved0
56  u64 user_scratch_base
64  u64 user_scratch_size
72  u32 transport_state_ptr
76  u32 reserved1
80  u64 reserved2
88  u64 reserved3
```

All regions must be inside current linear memory and non-overlapping unless explicitly allowed below.

---

## 5. Audio buffers

Planar float32.

Input and output audio regions MUST NOT alias in ABI v1.

Host behavior before process:

- copies input audio for AudioEffect
- zeroes output audio for every plugin kind
- Instrument/AudioGenerator have zero audio input channels
- EventProcessor/EventGenerator normally have zero audio channels

Plugin MUST fully define output frames it intends to emit; unwritten output remains zero.

---

## 6. Event records

Exactly 32 bytes:

```text
0  u16 type
2  u16 flags
4  u32 sample_offset
8  u64 note_or_target_id
16 f32 value0
20 f32 value1
24 u32 id
28 u32 reserved
```

Types:

```text
1 NoteOn
2 NoteOff
3 Pitch
4 Pressure
5 Timbre
6 Control
7 Trigger
8 Transport
9 Parameter
```

Host writes `input_event_count` records to input_event_base.

Before process:
`*output_event_count_ptr = 0`.

Plugin may write output records and then set count <= output_event_capacity.

Output events MUST have `sample_offset < frames` and obey ordering contract.
Runtime re-sorts deterministically before downstream delivery.

Count overflow or invalid event => plugin fault.

---

## 7. Transport state

If non-zero, `transport_state_ptr` points to immutable v1 transport record for the block:

```text
u64 runtime_sample_start
u64 event_local_sample_start
f64 tempo_bpm
u32 time_sig_num
u32 time_sig_den
u32 flags
u32 reserved
```

---

## 8. Host copy model

ABI v1 permits:

- one host->WASM input audio copy
- one WASM->host output audio copy
- event record copies

This is deliberate.
Zero-copy shared-memory is future ABI.

---

## 9. Process return

```text
0 success
1 silence/no output
2 tail finished
negative plugin-defined ABI error
```

Negative return or trap faults the instance.

---

## 10. Fault

AudioEffect:
- compatible I/O => bypass
- otherwise silence

Instrument/Generator/EventProcessor/EventGenerator:
- silence/no output events

Runtime:
- marks Faulted
- queues PLUGIN_FAULT
- never calls process again until recreation/reset path explicitly supported
- Render Thread continues

---

## 11. Memory growth

`memory.grow` during process is forbidden.

Host records memory byte length immediately before/after process; change => fault.

---

## 12. Lifecycle allocation

Plugin prepares memory in create/prepare.
Auralia Host performs no plugin allocation call in process.

---

## 13. Tail/latency

PluginManifest declares finite:

```text
initial_latency_samples u32
max_tail_samples u64
```

Core v1 performs no automatic plug-in delay compensation.
Authors must explicitly compensate parallel paths if required.

---

## 14. WebCLAP

WebCLAP may be adapted to this ABI, but browser/JavaScript call conventions are not canonical Auralia realtime semantics.


## Plugin parameter identity

Within one PluginManifest, `parameter_id u32` is unique/stable for the plugin major version. Event type Parameter, Snapshot plugin target and BindingTable plugin target use the same ID.

IDs 0..1023 reserved; third-party IDs 1024..0xFFFF_FFFE; 0xFFFF_FFFF invalid.

A Faulted instance is not processed again until debug/control `auralia_debug_reset_faulted_plugin` recreates it at a block boundary. State resets to defaults; no automatic state restoration is promised.

# 52. External Source Contract v1

**Status: NORMATIVE**

## 1. External source kinds

```text
AudioBytes
AudioStream
EventStream
GeneratedPCMProvider
```

---

## 2. Binding

ExternalSource slot is identified by ResourceId.

An EventInstance may bind source:
- before play
- immediately after play but before slot is first entered

Late binding after slot entry follows MissingPolicy.

---

## 3. AudioBytes

Host supplies immutable encoded or PCM bytes plus explicit format descriptor.

Runtime owns a reference, not necessarily a copy.

Host must keep bytes alive until release callback.

---

## 4. AudioStream

Uses same asynchronous I/O semantics as Streaming Contract through an ExternalStream provider handle.

---

## 5. EventStream

Host may enqueue block-timestamped Auralia Event records to an external stream buffer.

Events must use RuntimeSampleTime or Event-local scheduling API; raw wall-clock timestamps are not accepted.

---

## 6. GeneratedPCMProvider

Generated PCM callback MUST NOT be arbitrary host callback on Render Thread.

Provider must either:
- prefill a lock-free PCM ring from non-render thread, or
- be a conforming WASM/Native Auralia processor

---

## 7. MissingPolicy

Required:

```text
FailEvent
SkipSource
UseFallback
Wait
```

Wait requires finite timeout in samples.

---

## 8. Security

Bank may request only logical slot ResourceId.
It cannot name unrestricted filesystem paths for host resolution.

Host maps logical resource requests to allowed sources.


---

## 9. Sample-zero binding

If an ExternalSource can be entered at Event sample zero, hosts MUST use:

```text
event_create
bind_external
set instance controls
event_start
```

The convenience `event_play` API is only safe when no required pre-start binding exists.

Binding commands after an already scheduled sample-zero source has entered do not retroactively repair that source unless MissingPolicy=Wait and the timeout has not expired.

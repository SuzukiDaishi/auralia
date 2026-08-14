# 49. Streaming and Asynchronous I/O Contract v1

**Status: NORMATIVE**

## 1. Residency

```text
Resident
Stream
Prefetch
External
```

---

## 2. C Provider interface

Conceptual C ABI:

```c
typedef uint64_t AuraliaIoFile;
typedef uint64_t AuraliaIoRequest;

typedef struct AuraliaIoProviderV1 {
    uint32_t struct_size;
    uint32_t offset_alignment;
    uint32_t size_alignment;
    uint32_t destination_alignment;

    void* user;

    AuraliaResult (*open)(
        void* user, const char* locator_utf8, AuraliaIoFile* out_file);

    AuraliaResult (*read_async)(
        void* user, AuraliaIoFile file,
        uint64_t offset, uint32_t size,
        void* destination, AuraliaIoRequest request);

    AuraliaResult (*cancel)(
        void* user, AuraliaIoRequest request);

    void (*close)(
        void* user, AuraliaIoFile file);
} AuraliaIoProviderV1;
```

All provider callbacks are invoked on non-render threads.

---

## 3. Completion

Provider MUST call the thread-safe Runtime completion function exactly once for every `read_async` returning OK:

```c
AuraliaResult auralia_io_complete(
    AuraliaRuntime*,
    AuraliaIoRequest,
    AuraliaResult result,
    uint32_t bytes_read);
```

Completion may occur on any non-render thread.

---

## 4. Request identity

Non-zero `u64`, unique while outstanding.

Runtime owns request ID creation.

---

## 5. Destination ownership

Runtime owns destination buffer.

Provider may write only within requested size.

Pointer becomes invalid immediately after `auralia_io_complete` returns.

---

## 6. Cancel

`cancel` is best effort.

After cancel, exactly one completion still occurs, with:

```text
CANCELED
OK
IO_ERROR
```

Late completion from an old stream generation is accepted by Runtime then discarded semantically.

---

## 7. Alignment

All alignments powers of two and <=65536.
Value 0 in provider means 1.

Runtime rounds physical reads as required.

---

## 8. Outstanding requests

`max_io_requests` fixed at Runtime creation.

When exhausted, scheduler queues logical reads internally; it does not call provider and Render Thread never waits.

---

## 9. Buffers

Streaming voice:

```text
compressed ring
decoder
decoded PCM ring
stream generation
```

Configured at activation and not grown by Render Thread.

---

## 10. Prefetch

Playback readiness:

- mandatory prefetch resident
- at least `2 * max_block_frames` decoded frames unless media ends earlier

---

## 11. Starvation defaults

```text
ShortSFX  StopVoice
Dialogue  PauseLocalTimeline, timeout 2 seconds
Music     AdvanceTransportSilence + seek-resync
```

If music codec cannot seek to current position after recovery => stop + diagnostic.

---

## 12. Scheduler ordering

Earlier/larger priority first:

```text
deadline ascending
effective voice priority descending
buffer fill ascending
request serial ascending
```

---

## 13. Bank mount use case

I/O-backed Bank mount reads only:

```text
Header
TOC
Manifest
mandatory structured runtime tables
required embedded WASM metadata/module preparation as needed
prefetch for immediate default playback only when Player explicitly requests prepare
```

It MUST NOT read all streaming media merely to mount.

---

## 14. Web

HTTP Range is the preferred provider implementation.
If unsupported, provider may cache the complete Bank and satisfy byte reads locally.

## Generic media starvation

`media_class=Generic` defaults to `StopVoice`.

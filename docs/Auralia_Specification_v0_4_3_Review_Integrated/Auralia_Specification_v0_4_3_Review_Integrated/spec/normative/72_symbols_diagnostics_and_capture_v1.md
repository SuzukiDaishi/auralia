# 72. Symbol Files, Diagnostics Presentation and Capture v1

**Status: NORMATIVE for Studio/Profiler Extension**

`.asym` sidecar maps ResourceId -> AuthoringId, source path/span, symbol/display name and Work Unit. Runtime need not ship it; Studio can resolve shipping Runtime ResourceIds through privately retained symbols.

`.acapture` v1 is chunked and stores Runtime config, mounted Bank identities/generations, command trace, callbacks/diagnostics, Voice Decision Log, parameter/category/snapshot changes, profiler samples and optional transforms/meters. It need not contain media bytes.

Frame navigation replays diagnostic/control state by RuntimeSampleTime; sample-exact audio re-render additionally requires original Banks/external inputs.

Studio surfaces diagnostics in Console and relevant object/Property Matrix cells; unresolved source still shows ResourceId.

## `.asym` encoding

UTF-8 JSON Lines. First line is `{"schema":1,"project_namespace":"..."}`. Following records are sorted by ResourceId and contain resource_id, authoring_id, source_path, byte_start, byte_end, symbol_name, display_name, workunit.

## `.acapture` wire format v1

Header exactly 32 bytes:

```text
0  8  magic ASCII AURCAP\0\0
8  2  major=1
10 2  minor=0
12 4  header_size=32
16 8  project_namespace_hash64
24 8  reserved=0
```

Then append-only records:

```text
u32 record_size_bytes_including_header
u16 record_type
u16 flags
u64 runtime_sample_time
ASD1 payload bytes
```

Unknown record_type may be skipped by record_size. Record stream may be truncated; reader returns all complete preceding records.

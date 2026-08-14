# WebClap1 wasm32 ABI Appendix (v1)

Status: Auralia v0.4.4 temporary normative profile. Implementation id is
`auralia.webclap/v1`; incompatible revisions must use a new ABI discriminator.

## Platform

- WebAssembly 1.0, wasm32, little-endian, one non-shared linear memory.
- Pointers, `size_t`, and function-table indices are unsigned 32-bit values.
- `u64` and `double` fields are aligned to 8 bytes. Structures otherwise follow
  the field order and alignment in this appendix. Threads and shared memory are forbidden.
- The module imports nothing. Filesystem, network, clock, random, blocking calls,
  UI, state I/O, rescans, logging and allocation are forbidden during `process`.

## Entry and function pointers

The module MUST export `memory` and a function with the exact signature:

```text
clap_entry() -> i32
```

The returned non-zero unsigned offset addresses the six-word entry structure used
by Auralia's WebClap1 adapter. Callable fields are indices in
`__indirect_function_table`, never linear-memory code pointers. The factory,
descriptor and plugin IDs must agree with canonical `plugin.json`.

The required profile resolves plugin factory, audio ports, note ports, params,
state and latency. Effects may additionally expose webview UI metadata. Missing
required lifecycle functions or an invalid pointer, range, alignment, UTF-8 string,
table index or extension is a hard load error.

## Processing profile

Audio is planar `f32`; frames are bounded by the activation maximum. Note and
parameter events carry block-relative sample offsets. Equal offsets are ordered
NoteOff, parameter, NoteOn, resource identity, insertion serial. Activation fixes
the linear-memory size: growth during render faults the instance. A host-selected
fuel budget applies per block and per target profile.

NaN/Infinity output or a trap faults the instance. Effects bypass; instruments and
generators emit silence. Reset recreates the instance and restores compatible
state when available. Opaque state is limited to 4 MiB and is keyed by plugin id,
SemVer, ABI, and bundle SHA-256. Major-version mismatch is rejected unless an
explicit compatibility declaration exists.

## Legacy boundary

Supplied v0.4.4 fixtures exporting `clap_entry` as a global are imported only as
`PluginAbi::WebClapLegacy0`. They are never relabelled WebClap1. Banks persist this
discriminator so later migration can diagnose the exact conversion required.

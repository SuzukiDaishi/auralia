# 55. Implementation Completeness Checklist

**Status: NORMATIVE RELEASE GATE**

## P0 Runtime

- [ ] identity classes and UUIDv7 validation
- [ ] deterministic ResourceId
- [ ] generation RuntimeHandle
- [ ] sample clock/event order
- [ ] bounded commands/callbacks
- [ ] Render Thread RT restrictions
- [ ] Bank immutable generation + retire
- [ ] I/O-backed Bank mount
- [ ] EventInstance/Scope/ExternalSource lifetimes
- [ ] static/dynamic property composition
- [ ] exact voice limit/virtualization
- [ ] Event RNG v1
- [ ] structured payload decoder v1
- [ ] AudioIR/Event/Property/Parameter/Mixer/DSP/Binding runtime tables
- [ ] `.abank` 128-byte header
- [ ] 96-byte TOC entry
- [ ] Index SHA-256 + per-payload full SHA-256 verification
- [ ] C ABI v1 including control/category/snapshot/spatial
- [ ] WASM ABI input/output EventStream
- [ ] streaming Provider cancel/late completion
- [ ] required PCM/Opus media codecs and standard channel layouts
- [ ] Mixer routing order/no-cycle validation
- [ ] SELF_PLAYABLE validation
- [ ] dependency resolver snapshot
- [ ] recoverable/instance/runtime fatal diagnostics

## P0 Authoring

- [ ] Auralia.toml schema
- [ ] Cargo/project discovery
- [ ] `.aur` complete grammar
- [ ] Work Unit=file model
- [ ] lossless CST
- [ ] AuthoringId creation/repair
- [ ] property registry/type validation
- [ ] typed units
- [ ] deterministic lowering/linking
- [ ] structured metadata encoder
- [ ] Semantic Edit Protocol v1
- [ ] source->IR debug mapping

## P1 Use-case validation

- [ ] Footstep game SFX scenario
- [ ] weapon layering/blend/actions
- [ ] 500+ logical voice stress
- [ ] interactive MIDI/WebCLAP music
- [ ] web Range-streamed Bank
- [ ] standalone SELF_PLAYABLE Bank
- [ ] localized/external dialogue
- [ ] hot reload with active voices
- [ ] shared WASM dependency Bank
- [ ] patch overlay new-instance behavior
- [ ] AI semantic edit preserving comments
- [ ] P4 two-user Work Unit conflict
- [ ] offline/WASI deterministic render
- [ ] Web vs Native semantic parity

## Fault/fuzz validation

- [ ] queue full
- [ ] callback overflow
- [ ] WASM trap
- [ ] invalid WASM output event count
- [ ] corrupt header/TOC/hash
- [ ] unknown required feature
- [ ] stream starvation
- [ ] stream cancel late completion
- [ ] dependency missing
- [ ] duplicate AuthoringId
- [ ] reference cycle
- [ ] bus/send cycle

## Definition

> Within the declared CORE_V1 and PRODUCTION_EXTENSION_V1 feature sets,
> no implementation-visible behavior may rely on an undocumented choice.

## Review-integration release gates

- [ ] PropertyTable encoder/decoder roundtrip
- [ ] Core Property JSON schema loaded by compiler/runtime/Studio CI tests
- [ ] Attenuation Q8 reference vectors
- [ ] typed local index wrappers
- [ ] callback ABI + critical callback capacity
- [ ] required-feature unknown rejection
- [ ] Plugin parameter ID routing
- [ ] TimeTick 44.1/48 kHz portability
- [ ] Prepared bind/start QUEUE_FULL atomicity
- [ ] Runtime-owned Mixer hot-reload behavior
- [ ] locale EventInstance snapshot
- [ ] Live Tuning on already-playing loop
- [ ] Property Matrix local edit vs explicit parent promotion
- [ ] seek + SELF_PLAYABLE Presentation metadata
- [ ] `.asym` / `.acapture` roundtrip
- [ ] Live protocol disconnect clears temporary overrides
- [ ] Rename Display vs Rename Symbol multi-file behavior

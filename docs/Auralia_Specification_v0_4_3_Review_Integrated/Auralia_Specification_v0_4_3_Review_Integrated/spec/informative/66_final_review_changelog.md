# 66. Final Review Changelog

**Status: INFORMATIVE**

v0.4.2 final review corrected implementation-blocking issues found by use-case tracing:

- TOC integrity hash contradiction fixed: full SHA-256, TOC entry 96 bytes
- Bank structured payload encoding formally defined
- Runtime Event/Parameter/Category/Mixer/DSP/Media tables defined
- I/O-backed Bank mount added; streaming no longer depends on loading whole Bank into memory
- SELF_PLAYABLE Bank contract formalized
- Shared/Patch ResourceId resolver and resolver snapshot defined
- WASM EventProcessor/EventGenerator now have explicit output-event buffers
- Core WASM v1 imports fixed to none
- complete C API surface added for scope/control/category/snapshot/spatial
- render overwrite/zero semantics defined
- standard channel layout/order and Mixer processing order defined
- sample-rate conversion timing constraints defined
- `.aur` previously undefined grammar productions completed
- `.aur` file fixed as physical P4 Work Unit
- Auralia.toml/Cargo/source/media discovery defined
- `.aobj` downgraded to implementation-private cache format
- exact deterministic Event RNG defined
- use-case validation added across game/Web/non-game/P4/AI/patch/offline scenarios
- feature scope split into CORE / PRODUCTION_EXTENSION / FUTURE



No known blocking consistency hits in the automated checks.


Additional final-pass corrections:

- Whole-file mount hash replaced by Header+TOC Index SHA to preserve Range streaming
- full payload SHA remains authoritative and is checked on first fetch
- Event preparation/start lifecycle added for sample-zero programmer/external sources
- patchable top-level `event_play_resolved` semantics added
- Runtime locale API added
- required Runtime codec baseline fixed to PCM_F32 / PCM_S16 / Ogg Opus
- basic Mixer processing order/channel layouts/Builtin DSP registry fixed
- Parameter Binding table added for RTPC/AISAC-style control
- polyphonic Instrument plugin note-vs-Auralia-voice semantics clarified
- grammar undefined `domain_name`/`playable_body` fixed
- normative document set corrected to `38–55 and 58–65` (56/57 are informative)


Final automated consistency scan issues: 0

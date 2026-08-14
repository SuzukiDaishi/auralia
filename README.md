# Auralia

Reference implementation of the review-integrated Auralia v0.4.3 contract plus
the v0.4.4 Cargo / Editor / Bank-boundary update in `docs/`.

The implementation is pull-based and device-independent. It includes the
deterministic identity/time/RNG/property rules, canonical ASD1 encoding,
`.abank` validation and construction, authoring project discovery, a lossless
source token tree, atomic semantic edits, Property Matrix operations, LSP and
migration backends, runtime control/render separation, voice budgeting, Mixer
routing, WASM plug-ins, `.asym`/`.acapture`, live-session framing, a
SELF_PLAYABLE reference Player, C ABI debug/introspection calls, the Web Range /
AudioWorklet adapter, `cargo-create-auralia`, `cargo-auralia`, and the
standalone `AuraliaEditor` project host.

```powershell
cargo build --bins
$env:PATH = "$PWD\target\debug;$env:PATH"
cargo create-auralia MyGameAudio
cd MyGameAudio
cargo auralia check
cargo auralia build --profile desktop --bindings rust,c,csharp,typescript
cargo auralia test
AuraliaEditor.exe . --check
```

Banks are emitted to `target/auralia/<profile>/<bank>.abank`. Runtime-only
consumers can disable all authoring layers with
`auralia = { version = "0.4.4", default-features = false }`; this configuration
compiles without the project, syntax, semantic, compiler, or Editor modules.

The browser host adapter is exported from `web/auralia.mjs`; its generated WASM
glue is injected as the backend used by `Auralia.create()`.

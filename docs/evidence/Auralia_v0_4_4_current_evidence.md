# Auralia Studio v0.4.4 implementation evidence

Status date: 2026-08-14  
Verdict: **not release-ready; G0-G8 are not all satisfied**

This report deliberately distinguishes a working vertical slice from the complete
v0.4.4 product contract. A capability is enabled only when the Host returns
`status = REAL`; partial work remains disabled with a reason and specification
reference.

## Verified vertical slices

| Requirement | Source/implementation | Automated evidence | Result |
| --- | --- | --- | --- |
| Semantic property edit does not mutate disk during Preview, rejects an external hash conflict without overwriting bytes, commits on Apply, restores exact source bytes on Undo and reapplies them on Redo | `src/semantic.rs`, `src/source_writer.rs`, `src/editor_undo.rs`, `src/editor_host.rs` | editor-host conflict test plus `editor/ui/e2e/editor.e2e.mjs` in Browser and Tauri | Pass |
| Uncommitted source is validated as a complete overlay | `src/source_provider.rs`, `src/compiler.rs`, `src/lsp.rs`, `src/semantic.rs` | Rust unit/tooling tests and the invalid-overlay Tauri diagnostic | Pass |
| Authoring/session revisions are separate and JSON-safe | `src/editor_host.rs` | editor-host unit tests and Browser E2E theme test | Pass |
| Session state does not advance authoring revision | `src/editor_session.rs`, `src/editor_host.rs` | Browser and Tauri E2E | Pass |
| Build is asynchronous and publishes a real Bank artifact | `src/editor_build.rs`, `src/artifact.rs`, `src/bank.rs` | Browser and Tauri E2E; artifact byte/hash check | Pass for default target/profile |
| Preview uses a long-lived Runtime and reports explicit audio state | `src/editor_preview.rs`, `src/runtime/mod.rs` | Rust Runtime tests | Pass for implemented transport/offline paths |
| MIDI source uses PPQ=960, half-open notes, deterministic order and block-local sample offsets | `src/midi.rs` | MIDI unit tests | Pass at backend level |
| Localization compiles into Bank data and Runtime locale fallback resolves media | `src/compiler.rs`, `src/artifact.rs`, `src/runtime/mod.rs` | conformance localization tests | Pass at backend/read-only level |
| Canonical API, scoped credentials, WS first-message auth and bounded request policy | `src/editor_host.rs`, `docs/editor-automation-openapi.yaml` | editor-host/tooling tests | Pass for implemented endpoints |
| WebCLAP bundle/manifest/state envelope validation | `src/webclap.rs`, `src/editor_host.rs`, `editor/ui/src/lib/webclapBridge.ts` | Rust WebCLAP tests and frontend unit tests | Pass for validation/bridge; authoring E2E remains disabled |

Latest generated default Bank evidence:

- Path: `target/AuraliaE2E044Run2/target/auralia/desktop/default.abank`
- Size: 54,608 bytes
- SHA-256: `7BC7D9EDC340AEB6E3C1D53086EF3B03E318A33FD6696452A5DB74FCDC45EDFF`

## Verification commands

| Command | Result |
| --- | --- |
| `cargo test --all-targets -q` | Pass: 97 tests |
| `cargo run --quiet --bin generate-editor-contract` | Pass |
| `cargo fmt --all -- --check` | Pass |
| `npm run check` | Pass: 0 errors, 0 warnings |
| `npm run test` | Pass: 5 tests |
| `npm run lint` | Pass |
| `npm run build` | Pass |
| `npm run test:e2e` | Pass: 4 Browser E2E |
| `npm run test:e2e:tauri` | Pass: 4 Tauri E2E |

The current Browser/Tauri E2E proves source byte mutation, revision behavior and
artifact existence/hash. It does not yet prove every workflow listed by M0-M10.

## Release-gate audit

| Gate | Status | Remaining release blocker |
| --- | --- | --- |
| G0 Truthfulness | Partial | Capability audit exists and incomplete workspaces are disabled, but the full interactive action inventory has not been exhaustively proven to contain zero no-op controls. |
| G1 Durable authoring | Partial | Property Preview/Apply/Undo/Redo source-byte E2E, external-hash conflict protection, overlay validation and WAL pass; typed CRUD/move/reference/Bank operations, persistent Recent Projects, invalid/migration ProjectModel states and the complete reopen/conflict UI E2E matrix remain. |
| G2 Build/Bank | Partial | Real artifact generation and hash evidence pass; selected-bank closure, Why Included, build diff, patchability, Presentation and SELF_PLAYABLE Player evidence remain. |
| G3 Preview/telemetry | Partial | Runtime transport/offline pump exist; device-lost coverage, voice-decision evidence and full spatial renderer/audition remain. |
| G4 WebCLAP | Partial | Representative Synth/EQ/Drums validation and DSP tests plus the canonical CBOR bridge exist; UI edit→DSP→persistence and complete security negative E2E remain. |
| G5 Studio workflows | Fail | Mixer, Controls, States, Switches, Categories, Snapshots, Timeline, Spatial, Profiler, Source/LSP and Live are intentionally disabled. Localization is also disabled until typed authoring/reopen E2E is complete. |
| G6 Automation | Partial | API/auth/limits are implemented in part; full lifecycle expiry/PID/file-permission/idempotency/OpenAPI contract suite remains. |
| G7 Regression | Partial | Rust/frontend/Browser/Tauri suites pass; accessibility/security suites and the full normative use-case/recovery matrix remain. |
| G8 Visual quality | Fail | Representative screenshots exist, but the required theme/DPI/viewport/state visual-regression matrix has not been executed. |

## Disabled capability boundary

The Host capability manifest is authoritative. Current incomplete product areas
remain non-interactive: Mixer, Controls, States, Switches, Categories, Snapshots,
Localization authoring, Timeline authoring, Spatial, Profiler, Source/LSP and
WebCLAP persistent authoring. Their descriptors include a normative reference and
a concrete disabled reason.

Rooms/Portals, geometry propagation, destructive PCM editing, full DAW
automation, advanced notation/groove, built-in AI/MCP, object-audio output,
native plugin ABI, Bank signatures, automatic PDC, 2D Blend Space, dynamic phrase
assembly and custom channel layouts remain FUTURE and are not advertised as
implemented.

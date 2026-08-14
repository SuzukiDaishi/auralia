# Review Resolution Matrix — v0.4.3

**Status: INFORMATIVE**

The supplied implementation review and UI/UX use-case review were treated as formal review input.

## Implementation review

| Issue | Resolution |
|---|---|
| B-1 PropertyTable | ACCEPT — explicit table envelope + PropertySetIndex |
| B-2 Property schema | ACCEPT — machine-readable registry + document 67 |
| B-3 AttenuationTable | ACCEPT — document 68 |
| B-4 Callback ABI | ACCEPT — document 47 |
| B-5 required_features | ACCEPT — `schemas/required_features_v1.json` |
| B-6 Timeline/Dependency/String/Seek | ACCEPT — TimelineTable canonical; dependencies in Manifest; String/Dependency legacy; Seek schema defined |
| B-7 Plugin parameters | ACCEPT — stable plugin parameter_id schema |
| D-1 audibility determinism | ACCEPT — Q8 dB + deterministic millimeter-distance path |
| D-2 node activation serial | ACCEPT — EventInstance-local |
| D-3 ASD1 map-key contradiction | ACCEPT — semantic keyed maps changed to sorted arrays |
| D-4 compressed-byte determinism | MODIFY — control/ASD determinism required; independent compressor bytes not required |
| S-1 BankIndex ambiguity | ACCEPT — typed index spaces |
| S-2 victim policy ambiguity | ACCEPT — policy-specific tuples |
| S-3 media root ambiguity | ACCEPT — all roots scanned; multiple is error |
| S-4 Prepared ownership | ACCEPT — control-owned prepared snapshot + one atomic Start command |
| S-5 profile precedence | ACCEPT — highest only for profile-overridable properties |
| S-6 Mixer generations | ACCEPT — Runtime-owned merged Mixer graph |
| S-7 locale timing | ACCEPT — EventInstance snapshot |
| S-8 attenuation double-apply | ACCEPT — attenuation core once; spatial backend direction only |
| Grammar gaps | ACCEPT — weights/actions/instrument/generator/scatter/attenuation/localization added |
| Portable sample-time gap | ACCEPT — 1e9 TimeTicks |
| C ABI omissions | ACCEPT — callback/diagnostic/external/query/seek/ramp/export/pools |
| Handedness | ACCEPT — RH, +X right, +Y up, -Z forward |
| Mono/stereo asymmetry | ACCEPT — plain-media M→L/R unity, stereo→mono half-sum |
| Voice steal click | ACCEPT — 2 ms de-click tail |
| Callback reserve 64 | ACCEPT — configurable critical capacity + delayed slot reuse |
| Blend deactivation | ACCEPT — release/stop/restart semantics |
| Generic starvation | ACCEPT — StopVoice |
| Plugin fault recovery | ACCEPT — debug reset/recreate |
| Builtin DSP channel behavior | ACCEPT — linked comp/limiter + RBJ biquad semantics |
| TOC aux | ACCEPT — reserved zero |
| custom channel counts | ACCEPT — FUTURE, not Core v1 |
| project revision scaling | ACCEPT — file hashes + Merkle root + touched-file preconditions |
| rejected LogicalVoice lifecycle | ACCEPT — FinishedBeforeAudible |
| SELF_PLAYABLE external source | ACCEPT — default closure forbids any ExternalSource |

## UI/UX review

Accepted as normative additions:
- Live Tuning Layer
- Audition Context + seek/scrub
- Solo/Mute/Bypass session/debug state
- PresentationTable / Player metadata
- Effective-value introspection and Voice Decision Log
- Studio live connection protocol
- Property Matrix bulk-edit semantics
- Work Unit creation target and atomic checkout
- Media import/cook/move repair
- Studio query language
- `.asym` symbols and `.acapture`
- Auralia LSP and migration tooling
- Web loading progress
- minimal Segment/SyncPoint/Transition/Stinger model
- Cargo no longer required for non-Rust projects

Modified rather than copied literally:
- Missing media: Preview can use visible placeholder; Production build fails.
- Human bulk edit: selected local overrides are default; parent promotion is explicit, never hidden heuristic.
- UUID source representation stays canonical UUID; UI/LSP hides visual noise rather than changing identity encoding.

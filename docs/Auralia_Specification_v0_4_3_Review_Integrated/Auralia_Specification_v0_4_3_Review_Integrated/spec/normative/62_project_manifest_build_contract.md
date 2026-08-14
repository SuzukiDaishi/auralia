# 62. Project Manifest, Build, Media Resolution and Cache Contract v1

**Status: NORMATIVE for Authoring**

Only `Auralia.toml` is required for a normal project. `Cargo.toml` is required when explicit Rust/WASM extension crates are used; Studio may manage hidden/generated Cargo workspace/toolchain for non-Rust users.

Auralia.toml contains project name/namespace/language/authoring_sample_rate, source roots, media roots and build profile.

## Media resolution

Unqualified media path scans **all media roots**. Zero matches = missing error; exactly one = success; more than one = ambiguous error. Root order has no first-match behavior. Explicit `@root/path` may disambiguate.

Audio/MIDI declaration identity is AuthoringId/ResourceId, not filesystem path. Studio may store `@source_hash("sha256:...")`. If path is missing, Studio may find exactly one hash match and offer path repair.

Preview may use a silent placeholder only with explicit `allow_missing_media=true` and a visible unresolved diagnostic. Production/release build MUST fail missing required media.

Default import symbol: NFKC basename, invalid identifier chars→`_`, collapse underscores, prefix `_` for leading digit, preserve case. Studio may offer templates/grouping.

Cook cache default `.auralia/cache/media/<sha256-key>/`, keyed by source content hash + profile + codec/conversion + encoder fingerprint; P4-ignored.

Iteration build validates index/mandatory tables/reference structure and may defer full streaming-media readback. Release build verifies every stored payload hash and decodability.

`.aobj` is implementation-private cache. All writable source files must match project language version.

## Incremental build artifacts

Each build emits a machine-readable size report JSON with Bank/resource encoded size, resident estimate, initial fetch and dependency reason. Studio/CI can compare two reports. Build cache keys are content-addressed so unchanged cook/IR/plugin steps are reused.

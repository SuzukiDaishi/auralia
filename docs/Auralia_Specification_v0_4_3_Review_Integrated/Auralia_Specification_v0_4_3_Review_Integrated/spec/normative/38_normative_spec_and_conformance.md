# 38. Normative Specification and Conformance

**Status: NORMATIVE — Auralia v0.4.3 Review-Integrated Contract**

Normative documents are `38–55`, `58–65`, and `67–79`. Machine-readable registries under `schemas/` are also normative.

## Determinism

Auralia guarantees **control determinism**, not bit-identical DSP/compressed bytes across independent implementations.
Given equal Bank semantic contents, Runtime configuration, command stream, resolver/locale snapshot, external input and Event RNG seed, implementations MUST agree on Random/Sequence/Switch/Blend decisions, event ordering, voice victim/physical/virtual decisions, Category/Snapshot state and resource/locale resolution.

ASD1 logical values/order are canonical. Independent Zstd/Opus encoders MAY emit different bytes. A build claiming byte reproducibility MUST pin encoder implementation/version/options.

## Precedence

1. `38–55`, `58–65`, `67–79`, and machine-readable schemas.
2. Older v0.4 architecture/design documents.
3. Historical documents.

## Scope classes

`CORE_V1`, `PRODUCTION_EXTENSION_V1`, `FUTURE`; see 58.

## Version tuple

```text
Source Language         0.4
Runtime ABI             1
Bank                    1.0
Structured Data         1
WASM Processing ABI     1
Semantic Edit Protocol  1
Studio Live Protocol    1
Capture Format          1
Presentation Metadata   1
```

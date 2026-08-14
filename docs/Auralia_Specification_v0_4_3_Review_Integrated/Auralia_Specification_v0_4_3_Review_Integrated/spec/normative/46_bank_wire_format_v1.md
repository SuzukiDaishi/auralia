# 46. `.abank` Wire Format v1.0

**Status: NORMATIVE**

## 1. General

- little-endian
- fixed-width integers
- IEEE-754 floats
- UTF-8 text
- no native struct padding
- absolute file offsets
- file size `< 2^63`

---

## 2. Header

Exactly 128 bytes.

| Offset | Size | Field |
|---:|---:|---|
| 0 | 8 | magic ASCII `AURBANK\0` |
| 8 | 2 | format_major = 1 |
| 10 | 2 | format_minor = 0 |
| 12 | 2 | header_size = 128 |
| 14 | 2 | toc_entry_size = 96 |
| 16 | 4 | flags |
| 20 | 4 | required_runtime_abi = 1 |
| 24 | 8 | file_size |
| 32 | 8 | manifest_offset |
| 40 | 8 | manifest_size |
| 48 | 8 | toc_offset |
| 56 | 8 | toc_count |
| 64 | 8 | reserved_offset_64 = 0 |
| 72 | 8 | reserved_size_72 = 0 |
| 80 | 16 | Bank ResourceId |
| 96 | 32 | Index SHA-256, defined below |

---


## 2.1 Index SHA-256

To preserve HTTP Range / random-access mounting, the header MUST NOT require hashing the entire Bank before publication.

Header bytes `96..127` store:

```text
SHA-256(
    file bytes [0..96)
    || raw stored TOC bytes [toc_offset .. toc_offset + toc_count * toc_entry_size)
)
```

This authenticates the Bank header/index structure without reading media payloads.

Each resource payload is independently protected by the full SHA-256 in its TOC entry and is verified when first read.

Consequences:

- Bank mount may validate Header + TOC without fetching all media.
- Corruption of an unread media chunk is detected when that chunk is fetched.
- A signature extension may sign the Index SHA plus the ordered TOC payload hashes.

---

## 3. Header flags

```text
bit 0 HAS_DEBUG
bit 1 HAS_SIGNATURE
bit 2 STANDALONE
bit 3 HAS_EXTERNAL_DEPENDENCIES
bit 4 SELF_PLAYABLE
bits 5..31 reserved zero
```

`SELF_PLAYABLE` requires `STANDALONE`.

---

## 4. TOC entry

Exactly 96 bytes.

| Offset | Size | Field |
|---:|---:|---|
| 0 | 16 | ResourceId |
| 16 | 2 | ResourceType |
| 18 | 2 | Encoding |
| 20 | 4 | flags |
| 24 | 8 | payload_offset |
| 32 | 8 | stored_size |
| 40 | 8 | decoded_size |
| 48 | 4 | alignment |
| 52 | 4 | reserved zero |
| 56 | 32 | full SHA-256 of stored payload bytes |
| 88 | 8 | reserved_aux = 0 |

TOC sorted by ResourceId raw bytes.
Duplicate ResourceId forbidden.

---

## 5. ResourceType registry

```text
1  Manifest
2  AudioIR
3  EventTable
4  PropertyTable
5  ParameterTable
6  CategoryTable
7  SnapshotTable
8  MixerTable
9  TimelineTable
10 Media
11 ImportedEventStream
12 WasmModule
13 PluginManifest
14 SeekTable
15 ReservedLegacyStringTable
16 DebugSymbols
17 LocalizationTable
18 ReservedLegacyDependencyManifest
19 Signature
20 MediaDescriptorTable
21 DspGraphTable
22 AttenuationTable
23 BindingTable
24 PresentationTable
25 MusicTransitionTable
```

`26..32767` reserved.
`32768..65535` private/vendor.

---

## 6. Encoding registry

```text
0 Raw
1 Zstd
10 PCM_F32
11 PCM_S16
12 PCM_S24
20 Opus
21 Vorbis
22 FLAC
30 WasmBinary
```

For structured resources, `Raw/Zstd` describes outer compression; decoded payload uses Auralia Structured Data v1.

Media resources use media encodings.

---

## 7. Alignment

Power of two `1..65536`.

Defaults:
- structured metadata 8
- media 16
- WASM 8

---

## 8. Structured metadata

Resource types:

```text
Manifest AudioIR EventTable PropertyTable ParameterTable CategoryTable
SnapshotTable MixerTable TimelineTable ImportedEventStream PluginManifest
SeekTable LocalizationTable MediaDescriptorTable
DspGraphTable AttenuationTable BindingTable PresentationTable MusicTransitionTable
```

MUST decode to Auralia Structured Data v1 defined in `59_*`.

---

## 9. Manifest

Exactly one Manifest resource.

The header `manifest_offset/size` point to its stored payload and MUST match the corresponding TOC entry.

Required semantic fields are defined in `59_*`.

---

## 10. Validation order

Before publication:

1. header
2. file size/bounds
3. TOC bounds/size/sort
4. Index SHA-256
5. payload bounds/alignment/non-overlap unless exact duplicate region is explicitly shared
6. full payload SHA-256 when each payload is first fetched/read
7. decode mandatory structured payloads
8. schema/version validation
9. reference validation
10. dependency/plugin capability validation

Failure rejects publication.

---

## 11. Overlap

Two TOC entries MAY reference the exact same `(offset, stored_size)` only when their stored SHA-256 is identical.
Partial overlaps are forbidden.

This permits linker-level physical deduplication.

---

## 12. Compression

Per-resource only.
Whole-file compression forbidden.

Zstd dictionary is allowed only through an explicitly referenced resource declared in Manifest feature metadata; Core v1 writer SHOULD emit dictionary-free Zstd.

---

## 13. SELF_PLAYABLE

A Bank may set SELF_PLAYABLE only if:

- `default_entry` exists
- no required external Bank/plugin dependency
- every plugin reachable from default entry is Builtin or embedded WASM
- default-entry reachable closure contains no ExternalSource node of any missing policy
- all Parameters/States/Switches required by default path have defaults
- output can render using a standard channel-bed layout

This provides the WAV/MP3-like “open and play default entry” use case.

---

## 14. Signature

Optional extension in v1.
Core loader may ignore an optional Signature only when policy does not require signature verification.
Shipping hosts may make signature mandatory by host policy.


## Removed/legacy resource types

Core v1 writers MUST NOT emit ResourceType 15 or 18. Strings live in ASD1; dependencies live in Manifest. TimelineTable is canonical Timeline storage. SeekTable is ASD1 as defined in 59. `reserved_aux` MUST be zero.

## Compressed byte reproducibility

Deterministic ordering/decoded ASD1 is mandatory. Independent Zstd/Opus implementations are not required to emit identical bytes. A build claiming reproducible bytes must record exact encoder implementation/version/options in Manifest.

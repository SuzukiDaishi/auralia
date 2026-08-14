# 23. v0.3 Prototype Implementation Plan

> **Status: HISTORICAL / SUPERSEDED by v0.4.1 normative contract.**


## Phase 1: Language Skeleton

Crates:

```text
auralia-syntax
auralia-parser
auralia-ast
auralia-semantic
auralia-diagnostics
```

Implement:

- lexer
- event/audio/random/sequence grammar
- lossless CST
- Stable ID
- typed AST
- diagnostics

Acceptance:

```text
parse -> source roundtrip byte-identical
```

for unmodified valid and invalid source.

---

## Phase 2: Semantic Edit

Crates:

```text
auralia-edit
auralia-workspace
```

Implement:

- set property
- add/delete/move node
- minimal source patch
- revision hash
- transaction validation

Acceptance:

- comments preserved
- unrelated formatting unchanged
- rename/move keeps Node ID

---

## Phase 3: Compiler/IR

Crates:

```text
auralia-ir
auralia-compiler
auralia-aobj
```

Implement:

- symbol resolution
- Bus ref
- Parameter
- Event
- Random
- Sequence
- AudioSource
- lowering

---

## Phase 4: Bank v0

Crates:

```text
auralia-bank
auralia-linker
auralia-media
```

Implement:

- Header
- TOC
- content hash
- embedded PCM first
- IR chunks
- default entry
- size report

---

## Phase 5: Runtime

Crates:

```text
auralia-runtime
auralia-mixer
auralia-decoder
```

Implement:

- load bank memory
- event play
- random
- sequence
- PCM
- Bus
- Master output
- `render(frames)`

---

## Phase 6: WASM Extension

Crates:

```text
auralia-wasm-host
auralia-plugin-api
```

Implement:

- one simple gain/custom effect
- module content hash
- single-bank dedup
- memory budget
- realtime process ABI

---

## Phase 7: Web

```text
auralia-web
auralia-worklet
```

Implement:

- fetch `.abank`
- AudioWorklet
- Runtime WASM
- default entry playback
- Range loading later

---

## Phase 8: AI/Editor Service

Expose:

```text
GET project/symbols
GET node/:id
POST transaction
POST preview
GET diagnostics
```

Transport can initially be local JSON-RPC.

GUI and AI tool both use it.

---

## Recommended First Demo

Project:

```text
FootstepDemo/
├─ Cargo.toml
├─ Auralia.toml
├─ audio/footstep.aur
├─ media/*.wav
└─ crates/custom-filter/
```

Features:

- Grass/Stone switch
- random avoid-last
- Parameter
- Mixer tree
- one WASM DSP
- build Standalone `.abank`
- Native Player
- Browser Player
- AI semantic operation adds a new footstep without destroying comments

このDemoが成功すればv0.3の主要リスクを一度に検証できる。
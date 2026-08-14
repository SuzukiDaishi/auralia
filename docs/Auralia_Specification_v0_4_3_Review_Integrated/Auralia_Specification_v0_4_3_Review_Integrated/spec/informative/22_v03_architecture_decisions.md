# 22. v0.3 Architecture Decision Record

> **Status: HISTORICAL / SUPERSEDED by v0.4.1 normative contract.**


## ADR-003-01: Canonical Authoring Source

**Decision:** 独立Auralia DSL (`*.aur`)を第一候補とする。

**Status:** Accepted for prototype.

---

## ADR-003-02: Rust Role

**Decision:** RustはAuthoringの唯一言語ではなく、Cargo統合・DSP・Synth・Runtime Extension・Auralia実装言語として使用する。

---

## ADR-003-03: Editor Representation

**Decision:** Lossless CST + Typed AST + Semantic Graphを持つ。

---

## ADR-003-04: Stable Identity

**Decision:** Semantic Objectはinline Stable Node IDを持つ。

---

## ADR-003-05: AI Editing

**Decision:** AIの推奨編集経路はSemantic Edit API。Source全文rewriteはfallback。

---

## ADR-003-06: Bank

**Decision:** `.abank`はportable binaryのまま。JS fileにはしない。

---

## ADR-003-07: Single-file

**Decision:** Standalone profileで1-file完結を保証可能にする。ゲームprofileではshared dependenciesを許容。

---

## ADR-003-08: WASM Scope

**Decision:** custom DSP/Synth/extensionのみ。基本Event/Mixer処理はAuralia Runtime builtin/IR。

---

## ADR-003-09: WASM Optimization

**Decision:** Release pipelineにdead module elimination / dedup / optional Binaryen optimizationを含める。

---

## ADR-003-10: Plugin ABI

**Decision:** Management planeとRealtime process planeを分離する。

---

## ADR-003-11: Runtime

**Decision:** `render(frames)` pull modelをcanonicalに維持。

---

## ADR-003-12: GUI / AI / CLI

**Decision:** すべて同じProject Query/Edit Serviceを利用する。
# 21. v0.3 Research Notes and External Evidence

> **Status: HISTORICAL / SUPERSEDED by v0.4.1 normative contract.**


調査日: 2026-08-10

この文書はv0.3設計判断の根拠として参照した主要一次資料をまとめる。

---

## 1. Tree-sitter

Official documentation:

https://tree-sitter.github.io/tree-sitter/

Tree-sitterはincremental parsing library / parser generatorであり、source editに応じてConcrete Syntax Treeを効率よく更新し、syntax errorがある状態でも有用なtreeを返すことを設計目標としている。

Auraliaへの示唆:

- IDEの入力途中sourceに向く
- syntax highlighting/navigation向き
- AI向け構造queryにも使える
- Compiler semantic modelとは分離可能

---

## 2. rust-analyzer / Rowan

rust-analyzer syntax architecture:

https://rust-analyzer.github.io/book/contributing/syntax.html

Rowan:

https://docs.rs/rowan/

rust-analyzerのsyntax treeはlossless/full fidelityを目標とし、comment/whitespaceを保持する。Rowanはgeneric lossless syntax tree library。

Auraliaへの示唆:

- EditorがNode単位でSourceを書き換えるならlossless CSTが有力
- Green/Red treeモデルはpersistent editやtyped AST wrapperに適する
- Sourceとsemantic representationを1層で済ませない

---

## 3. Syn

https://docs.rs/syn/

SynはRust TokenStreamをRust syntax treeへparseするためのlibraryであり、custom syntax parsingも可能。

Auraliaへの示唆:

- Rust Embedded DSL prototypeには有力
- しかしAuraliaのSource全体をSynへ依存させる必要はない
- 任意Rustのfull-fidelity semantic editing問題を解決するものではない

---

## 4. Cargo Custom Subcommands

Cargo Book:

https://doc.rust-lang.org/cargo/reference/external-tools.html

Cargoは`cargo foo`を外部`cargo-foo`へ転送するcustom subcommand mechanismを持つ。

Auraliaへの示唆:

```bash
cargo auralia build
```

をCargo本体変更なしに提供できる。

---

## 5. Cargo Workspaces

https://doc.rust-lang.org/cargo/reference/workspaces.html

Workspaceは複数packageを共通lock file / target directory / settingsで管理する。

Auraliaへの示唆:

- DSP/Synth/plugin crateをAudio Projectと一緒に管理しやすい
- Work Unitそのものをcrateへ固定する必要はない
- `Cargo.toml` metadataからAuralia Toolへ情報を渡せる

---

## 6. WebAssembly Core

WebAssembly 3.0 specification introduction:

https://webassembly.github.io/spec/core/intro/introduction.html

WasmはWeb固有機能を前提にしないportable low-level code formatとして設計されている。

Rust wasm32-unknown-unknown:

https://doc.rust-lang.org/stable/rustc/platform-support/wasm32-unknown-unknown.html

このRust targetはhost environmentへの仮定が少ないbare/minimal Wasm用途。

Auraliaへの示唆:

- Project-specific DSP executableのportable fallbackに合う
- 「Web専用binary」と考えない

---

## 7. WASI / Component Model / WIT

Component Model:

https://component-model.bytecodealliance.org/

WIT:

https://component-model.bytecodealliance.org/design/wit.html

Canonical ABI:

https://component-model.bytecodealliance.org/advanced/canonical-abi.html

Auraliaへの示唆:

- Plugin metadata/control contractをlanguage-neutralに定義する参考になる
- rich type interfaceはmanagement planeに適する
- realtime audio frame pathは別の低レベルABIとして評価するのが安全

---

## 8. Binaryen / wasm-opt

https://github.com/WebAssembly/binaryen

BinaryenはWebAssembly向けoptimizer/toolchainで、`wasm-opt`や`wasm-metadce`等を提供する。

Auraliaへの示唆:

- WASM release buildのsize/performance optimization pipelineに組み込める
- Dead code eliminationとBank linker reachabilityは別層で両方行う

---

## 9. CLAP

https://github.com/free-audio/clap

CLAPはhost/plugin間のstable ABI、extension mechanism、thread contractを定義するAudio Plugin API。

Auraliaへの示唆:

- WebCLAP Host設計でhost/plugin分離を明示する
- thread safety contractをABIに含める
- optional extension方式が将来拡張に向く

---

## 10. 2026時点のWASI注意

Component Model documentationではWASI 0.3が2026-06-11にリリースされ、async / stream / futureがCanonical ABI primitiveとして追加されたと説明されている。

Auralia v0.3ではWASIのversionへRuntime Coreを強く固定しない。

理由:

- audio realtime ABIは独自Host callbackの方が安定
- WASIはHeadless tool / file I/O等のHost capabilityとして使う
- plugin control interfaceはComponent Modelを検討できる

---

## 11. 設計判断へのまとめ

調査結果からv0.3は以下を採用する。

```text
Auralia DSL
 + lossless CST
 + stable Node IDs
 + Semantic Edit API
 + Audio IR

Rust/Cargo
 + DSP/Synth extensions

WASM
 + portable custom executable

Bank
 + standalone/shared packaging

Runtime
 + pull-based render(frames)
```
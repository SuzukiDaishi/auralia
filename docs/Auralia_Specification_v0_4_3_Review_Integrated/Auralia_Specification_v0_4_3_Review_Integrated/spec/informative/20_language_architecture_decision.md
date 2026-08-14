# 20. Language Architecture Decision

> **Status: INFORMATIVE — superseded by v0.4.3 normative set on conflict.**


## 1. 候補比較

### Option A: 任意RustをAuthoring Languageにする

利点:
- Cargoとの統合
- 型システム
- WASMコンパイル
- AIが扱える

欠点:
- GUI round-trip困難
- macro/関数/if/loop等で構造が動的になる
- source rewriteが複雑
- syntax surfaceが巨大

**結論: Canonical Authoring Languageとしては不採用。**

---

### Option B: Rust Embedded DSLのみ

利点:
- Rust file内
- proc macro利用
- Cargo自然

欠点:
- Macro token領域のlossless editingが必要
- Rust formatterとの相互作用
- DSL外Rustとの境界が複雑
- StudioがRust parserまで背負う

**結論: Experimental frontendとして残す。**

---

### Option C: 独立Auralia DSL + Rust Extension

利点:
- Authoringに必要な構文だけ
- lossless parserを自前最適化
- GUI/AI Semantic Edit容易
- P4 diff制御
- syntax versioning可能
- Rust/WASM拡張は別境界

欠点:
- Parser/LSP/Formatterを作る必要
- 新言語学習コスト
- IDE ecosystemを用意する必要

**結論: v0.3第一候補。**

---

## 2. 「WASMへコンパイルできる言語である必要」は分離して考える

Audio DSLそのものはRuntimeでWASMとして実行する必要がない。

```text
.aur
 ↓ compiler
Audio IR
 ↓
Auralia Runtime VM
```

WASMにするべきなのは:

- DSP
- Synth
- Procedural code
- custom runtime extension

したがって:

```text
Authoring Language != Runtime Extension Language
```

とする。

これはBank size削減にも有利。

---

## 3. Cargo Projectは維持

```text
MyGameAudio/
├─ Cargo.toml
├─ Auralia.toml
├─ audio/
│  ├─ sfx.aur
│  ├─ music.aur
│  └─ mixer.aur
├─ crates/
│  ├─ custom-synth/
│  └─ granular-effect/
└─ media/
```

CargoはRust extensionのbuild/dependencyを担当。

Auralia CompilerはCargo metadataを利用してProject Graphを取得可能。

---

## 4. Custom Cargo Subcommand

Cargoは`cargo-<name>`形式の外部subcommandを呼べるため:

```text
cargo auralia build
```

は正式に実装可能な形である。

ただしAuralia単体CLI:

```text
auralia build
```

も提供し、Cargo非依存プロジェクトへの将来拡張を妨げない。

---

## 5. Syntax Tree実装推奨

Compiler:

```text
Lexer
Hand-written recovering parser
Rowan-style lossless CST
Typed AST wrappers
Semantic DB
```

Editor:

```text
Auralia LSP
+ optional Tree-sitter grammar
```

---

## 6. Semantic Database

将来的にincremental compiler化するなら:

```text
File
 → CST
 → AST
 → Symbols
 → References
 → Lowered IR
```

をquery dependency graphでcacheする。

Salsa系思想を参考にできるがv0.3では具体ライブラリを固定しない。

---

## 7. Versioning

Source冒頭:

```auralia
auralia 0.3;
```

またはProject側でlanguage versionを指定。

Compilerはmigration command:

```bash
auralia migrate --to 0.4
```

を将来提供する。

---

## 8. Escape Hatch

宣言DSLで表現しにくい処理は:

```auralia
processor "com.example.custom";
```

としてExtensionに逃がす。

DSLを万能プログラミング言語へ膨張させない。
# 05. Auralia Language / DSL v0.3

> **Status: INFORMATIVE — superseded by v0.4.3 normative set on conflict.**


> **Informative. v0.4.2 normative behavior is defined by documents 38–65; use those on conflict.**


## 1. v0.3の結論

AuraliaのAuthoring Sourceの第一候補は、**独立したAuralia専用宣言DSL** とする。

拡張子案:

```text
*.aur
```

Rust Embedded DSLは補助Frontendとして残してもよいが、Editor/AIが完全なRound-tripを保証するCanonical Sourceにはしない。

理由:

1. 任意RustではGUIが安全に書き戻せない
2. macro expansion後の構造と元ソースの対応が複雑
3. AIが自由コードへ変更を加えるほどEditorとの同期が壊れやすい
4. Audio Authoringに不要なRust構文まで言語表面積になる
5. P4 diffとSemantic MergeをAuralia側で制御しにくい

---

## 2. Rustを捨てるわけではない

Auralia Projectは引き続きCargo Workspaceを採用できる。

```text
Cargo Workspace
├─ Auralia DSL (*.aur)
├─ Rust DSP
├─ Rust Synth
├─ WASM/WebCLAP
├─ Runtime Extension
└─ Bank Definition
```

役割を分離する。

```text
Auralia DSL
= 宣言的Authoring

Rust
= 実装・拡張・DSP・Compiler・Runtime
```

---

## 3. Language Pipeline

```text
.aur Source
   ↓ Lexer
Tokens
   ↓ Parser
Lossless CST
   ↓ typed projection
Auralia AST
   ↓ name/type/reference resolution
Semantic Model
   ↓ lowering
Audio IR
```

### CST

保持するもの:

- whitespace
- comments
- punctuation
- source order
- unknown/invalid fragments
- source ranges

### AST

意味のある型付き構造。

```text
Event
Random
Sequence
Audio
Timeline
BusRef
ParameterRef
...
```

### Semantic Model

- GUID / Node ID
- resolved symbols
- types
- dependencies
- Work Unit ownership
- Bank reachability

---

## 4. Lossless CSTを採用する理由

Editorで一部を変更したとき、ファイル全体をpretty-printし直すとP4 diffが巨大化する。

v0.3では:

```text
Source
 ↓
Lossless CST
 ↓
対象Nodeだけ置換
 ↓
Source
```

を目指す。

変更していない領域の:

- コメント
- 空白
- 手書きフォーマット
- 改行

は保持する。

---

## 5. Stable Node ID

Editor / AIが行番号へ依存しないため、意味的ObjectはStable IDを持つ。

例:

```auralia
@id("evt_01J8R4T2")
event Footstep {
    @id("rnd_01J8R4V1")
    random {
        audio "grass01.wav";
        audio "grass02.wav";
    }
}
```

IDは人間に意味を持たせない。

### 方針

- renameしてもID維持
- file moveしてもID維持
- Work Unit moveしてもID維持
- Copy/Paste時は新IDを生成
- Source GeneratorはIDを勝手に変更しない

GUIではIDを通常非表示にしてよい。

---

## 6. DSL例

```auralia
workunit "PlayerFootstep";

parameter Surface: enum {
    Grass,
    Stone,
    Metal,
}

event Footstep {
    output /Master/SFX/Character;

    switch Surface {
        Grass => random {
            avoid_last: 2;

            audio "media/grass_01.wav";
            audio "media/grass_02.wav";
            audio "media/grass_03.wav";
        }

        Stone => random {
            audio "media/stone_01.wav";
            audio "media/stone_02.wav";
        }
    }
}
```

---

## 7. Timeline

```auralia
timeline BattleMusic {
    tempo 140;
    time_signature 4/4;

    track Drums {
        audio "music/drums.opus" at bar(1);
    }

    track Bass {
        midi "midi/bass.mid" at bar(1)
            instrument BassSynth;
    }

    automation Intensity {
        bar(1) = 0.2;
        bar(9) = 1.0;
    }
}
```

---

## 8. Mixerは別ドメイン

```auralia
mixer MainMixer {
    bus Master {
        bus SFX {
            bus Character;
            bus Weapon;
            bus Environment;
        }

        bus Music;
        bus Voice;

        aux Reverb {
            bus Indoor;
            bus Outdoor;
        }
    }
}
```

Content sourceと同じファイルに書けてもよいが、Semantic Domainは別。

---

## 9. Reuse

任意プログラム実行ではなく、GUIで展開可能な宣言的Templateを提供する。

```auralia
template VariatedOneShot(media: media_list) {
    random {
        avoid_last: 1;
        spread media;
    }
}
```

TemplateはCompile-time expansion可能だが、AST上でorigin trackingを保持する。

---

## 10. Custom Code境界

自由なコードはDSL内部へ埋め込まない。

```auralia
synth BassSynth {
    plugin "com.example.bass";
}

effect MyGranular {
    wasm "plugins/granular.wasm";
}
```

Rust側:

```rust
#[auralia::processor(id = "com.example.bass")]
pub struct BassSynth {
    // free Rust implementation
}
```

GUIはこれをBlack-box Plugin Nodeとして扱う。

---

## 11. Error Recovery

Editor用途ではSourceが入力途中でもCSTを生成する。

例:

```auralia
event Footstep {
    random {
        audio "a.wav"
        // ; missing
```

Compiler buildではerror。

Editor parserではpartial tree + diagnosticsを返す。

---

## 12. Parser候補

### Compiler Canonical Parser

推奨:

```text
Hand-written parser
+
Rowan-style lossless syntax tree
```

理由:

- Auralia syntaxに最適化可能
- error recoveryを制御可能
- full-fidelity rewriteに向く
- typed AST wrapperを生成しやすい

### Tree-sitter

有力用途:

- IDE highlighting
- incremental editor parsing
- syntax query
- AI context extraction

ただしCompilerの唯一の正本にする必要はない。

---

## 13. Language Server

`auralia-lsp` を設ける。

機能:

- diagnostics
- go to definition
- find references
- rename
- autocomplete
- hover
- semantic tokens
- code action
- Node ID lookup
- semantic edit endpoint

---

## 14. AI向け言語設計

AIがSourceを直接書くこと自体は禁止しない。

ただし推奨経路は:

```text
Natural Language
 ↓
Semantic Plan
 ↓
Semantic Edit API
 ↓
AST validation
 ↓
Minimal Source Patch
```

自由生成したSourceは最後にParser/Type Checkerを必ず通す。
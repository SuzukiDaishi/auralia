# 18. Semantic Edit Architecture

> **Status: INFORMATIVE — superseded by v0.4.3 normative set on conflict.**


## 1. 問題

「コードを正本にする」と単純に言うと以下が起きる。

```text
AIがSourceを書換
 ↓
Editorの保持していたbyte offsetが無効

人がrename
 ↓
名前検索ベースのEdit targetが壊れる

Formatter実行
 ↓
行番号が全変更
```

v0.3はこの問題をSemantic Edit Layerで解決する。

---

## 2. 5層モデル

```text
Source Text
   ↓
Lossless CST
   ↓
Typed AST
   ↓
Semantic Graph
   ↓
Audio IR
```

### Source Text
P4に保存される人間可読形式。

### CST
書式を含む構文。

### AST
型付きAuthoring object。

### Semantic Graph
ID、参照、型、ownership、dependencies。

### Audio IR
Runtime向けの最小表現。

---

## 3. Node Identity

NodeはStable `NodeId` を持つ。

```rust
struct NodeId([u8; 16]);
```

Runtime IDとは別。

```text
Authoring NodeId
 ↓ linker
Runtime compact ID
```

---

## 4. Source Anchor方式の比較

### A. Name/pathだけ

欠点:
- renameで壊れる
- duplicate name
- moveで壊れる

不採用。

### B. Byte offset

欠点:
- 1文字追加で後続がずれる

不採用。

### C. Sidecar mapping

利点:
- Sourceが綺麗

欠点:
- Sourceとsidecarのmerge整合
- Copy単体でidentity喪失
- P4で別ファイル競合

主方式にはしない。

### D. Inline Stable ID

利点:
- Source単体でidentityが完結
- move/rename可能
- AIにも確認可能

v0.3第一候補。

---

## 5. IDの表示問題

SourceがIDだらけになる欠点がある。

対策:

```text
VS Code semantic decorationでfold/hide
Auralia Studioでは非表示
auralia fmt --hide-id は不可（正本から消えるため）
```

IDは短いbase32形式も検討。

例:

```text
@id(evt_7K2M9P)
```

---

## 6. Semantic Edit Protocol

最小操作:

```text
CreateNode
DeleteNode
MoveNode
CopyNode
RenameSymbol
SetProperty
UnsetProperty
AddReference
RemoveReference
ReplaceSubtree
ReorderChildren
```

Audio-specific:

```text
AddMedia
SetOutputBus
BindParameter
AddRandomAlternative
SetRandomPolicy
AddTimelineClip
MoveTimelineClip
AddDSPNode
ConnectDSP
```

---

## 7. Transaction Schema案

```json
{
  "base_revision": "sha256:...",
  "operations": [
    {
      "op": "set_property",
      "node": "rnd_7K2M9P",
      "key": "avoid_last",
      "value": 2
    },
    {
      "op": "add_media",
      "node": "rnd_7K2M9P",
      "path": "media/grass04.wav"
    }
  ]
}
```

---

## 8. Validation Levels

### Syntax
Sourceがparseできる。

### Structural
Node type上許可されたchild/property。

### Semantic
Symbol / Parameter / Bus / type resolution。

### Build
Media/plugin/backend compatibility。

### Runtime
voice/budget/latencyなどwarning。

Edit transactionは最低Structural + Semanticを通してからcommit。

---

## 9. Conflict Handling

### Revision Conflict
Projectが変更済み。

### Node Missing
target ID削除済み。

### Property Conflict
同一propertyが双方で変更。

### Move Conflict
親が変更済み。

Semantic conflictを普通のtext conflictより高水準で説明する。

---

## 10. AI Tool Contract

AIに渡すAPIは自由テキスト編集より以下を優先。

```text
query_symbol
get_node
get_children
find_references
get_diagnostics
apply_transaction
preview_render
run_audio_test
```

将来MCP等で公開することも可能。

---

## 11. Source Patch Generation

Semantic transaction適用後:

1. modified AST node特定
2. corresponding CST subtree特定
3. subtreeだけreprint
4. trivia attachment policy適用
5. text edit list生成
6. atomic file write

---

## 12. Trivia Policy

コメントをどのNodeに所属させるか規則を持つ。

例:

```text
leading comment -> next semantic node
same-line comment -> preceding token/node
blank line boundary -> section separation
```

Node削除時のorphan commentはEditor warningまたは親へ保持。

---

## 13. Undo/Redo

Semantic transaction自体を履歴として保持。

```text
Transaction
Inverse Transaction
```

GUI・AI操作を同じUndo Stackにできる。

---

## 14. Audit

AI操作は:

```text
author = ai:<agent>
reason
timestamp
source user prompt optional
```

をEditor historyに保持可能。

P4 submit descriptionへ要約することも可能。
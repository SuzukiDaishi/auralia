# 15. Editor, AI and Tooling v0.3

> **Status: INFORMATIVE — superseded by v0.4.3 normative set on conflict.**


> **Informative. v0.4.2 normative behavior is defined by documents 38–65; use those on conflict.**


## 1. EditorはSource Text EditorではなくSemantic Editor

Auralia StudioはSourceを直接文字列置換しない。

```text
GUI gesture
 ↓
Semantic Edit
 ↓
Typed AST mutation
 ↓
Lossless CST patch
 ↓
Minimal Source Diff
```

---

## 2. AIも同じ経路

AIだけに特別な「ファイル全文編集権限」を与えない。

```text
Human GUI ─┐
AI Agent ──┼→ Auralia Edit Service
CLI ───────┘
```

これによりGUIとAIが同じ安全性・Validationを共有する。

---

## 3. Semantic Edit API

例:

```json
{
  "op": "add_child",
  "target": "rnd_01J8R4V1",
  "expected_revision": "b7a4...",
  "node": {
    "kind": "audio",
    "path": "media/grass_04.wav"
  }
}
```

別例:

```json
{
  "op": "set_property",
  "target": "rnd_01J8R4V1",
  "property": "avoid_last",
  "value": 2
}
```

---

## 4. Edit Transaction

複数Editはtransactionとして扱う。

```text
begin revision R
  set avoid_last
  add grass04
  add grass05
validate
commit -> revision R+1
```

途中でCompiler errorになった場合:

- reject
- partial diagnostics
- optional best-effort preview

を選べる。

---

## 5. Optimistic Concurrency

AIと人間が同時編集した場合に古いNodeへ書かないよう:

```text
expected_revision
```

をEdit Commandへ含める。

不一致:

```text
RevisionConflict
```

を返す。

AIは最新ASTを再取得して再計画する。

---

## 6. Stable Node ID

Edit targetは:

- line number
- byte offset
- display name

ではなくStable Node ID。

byte rangeはpatch生成時の一時情報として使う。

---

## 7. Minimal Patch

変更NodeのCST subtreeだけ再生成。

例:

変更前:

```auralia
// player grass footsteps
random {
    audio "a.wav"; // old recording
    audio "b.wav";
}
```

GUIで`c.wav`追加後:

```auralia
// player grass footsteps
random {
    audio "a.wav"; // old recording
    audio "b.wav";
    audio "c.wav";
}
```

コメントを失わない。

---

## 8. Formatter

2種類用意する。

### Minimal Edit Formatter

Editor操作で使用。
変更箇所だけAuralia canonical styleへ整形。

### Full Formatter

```bash
auralia fmt
```

Project全体をcanonical formatting。

P4上では明示的に行う。

---

## 9. AI Query API

AIは必要なProject全部を読む必要がない。

Semantic Query例:

```text
find event "Footstep"
get subtree NodeID
find references Parameter::Surface
list media under /Footsteps/Grass
get compiler diagnostics
```

Token効率・誤編集防止に重要。

---

## 10. AI Edit Flow

```text
User:
「Grassの足音を6種類にして、直前2つを避けて」

AI
 ↓ query Footstep/Grass
Semantic Graph
 ↓
Plan
 ↓
Edit Transaction
 ↓
Compiler Validation
 ↓
Preview Render/Test
 ↓
Commit Source Patch
```

---

## 11. Direct Source Editing

人間がVS Codeで直接`.aur`を書いてよい。

保存後:

```text
Parser
 ↓
CST/AST rebuild
 ↓
ID validation
 ↓
Editor refresh
```

IDが削除/重複した場合はdiagnosticを出す。

自動修復は明示的Code Actionで行う。

---

## 12. Copy/Paste

AST-aware Copy:

```text
Copy Node
 ↓
Paste
 ↓
new Stable IDs
 ↓
reference policy resolve
```

External referenceは既存IDを保持。

Owned childは新ID。

---

## 13. Rename

Rename operationはSymbol IDへ適用。

```text
Event Footstep -> PlayerFootstep
```

参照箇所はcompiler indexから更新。

---

## 14. P4

Work Unit単位checkout。

Semantic Edit開始前に:

```text
writable?
out of date?
checked out by someone?
```

を確認。

AIにも同じpreflightを適用可能。

---

## 15. Editor Parser候補

- Auralia Compiler parser + Rowan-style CST
- Tree-sitter grammarをEditor lightweight parsing用に生成

Tree-sitterは入力途中でも有用なCSTを高速更新できるため、syntax highlightingやnavigationに向く。

Compiler semantic truthはAuralia parser側に置く。

---

## 16. Preview

AST transactionをdisk commit前にtemporary IRへlowerし、そのままAuralia Runtimeへ送って試聴できる。

```text
Edit Transaction
 ↓
Preview IR
 ↓
Hot Reload
 ↓
Listen
 ↓
Commit / Cancel
```

これはGUI操作にもAI生成にも使える。
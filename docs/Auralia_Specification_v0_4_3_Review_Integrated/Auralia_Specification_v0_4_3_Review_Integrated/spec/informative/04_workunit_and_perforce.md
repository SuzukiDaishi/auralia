# 04. Work Unit and Perforce Design

> **Status: INFORMATIVE — superseded by v0.4.3 normative set on conflict.**


> **Informative. v0.4.2 normative behavior is defined by documents 38–65; use those on conflict.**


## 1. 目的

P4前提では、巨大な1ファイルProjectを避ける。

Work Unitの役割:

> **編集・保存・Source Control ownership / checkout の境界**

Work UnitはBankでもObject Identityでもない。

---

## 2. 基本原則

```text
UI Tree != Work Unit != Bank
```

- UI Tree: 論理構造
- Work Unit: collaborative editing boundary
- Bank: deployment boundary

---

## 3. Work Unit例

```text
Project/
├─ Content/
│  ├─ Character/
│  │  ├─ Player.audio-wu
│  │  ├─ EnemyHuman.audio-wu
│  │  └─ EnemyMonster.audio-wu
│  ├─ Weapon/
│  │  ├─ Rifle.audio-wu
│  │  └─ Shotgun.audio-wu
│  └─ Environment/
│     ├─ Forest.audio-wu
│     └─ City.audio-wu
├─ Mixer/
│  ├─ Master.mixer-wu
│  ├─ SFX.mixer-wu
│  └─ Music.mixer-wu
└─ Shared/
   ├─ Character.params-wu
   ├─ Music.params-wu
   └─ DSP.shared-wu
```

---

## 4. Work Unit形式

Human-readable textを基本とする。

候補:

- Rust DSL source
- JSON
- RON
- TOML

【SUPERSEDED】旧案ではRust Embedded DSLを第一候補としていた。v0.4.1では独立Auralia DSL (`*.aur`) がCanonical Authoring Sourceである。

---

## 5. 1 Object = 1 Fileにはしない

理由:

- file explosion
- P4操作量増加
- directory traversal overhead
- reviewの分散

推奨:

```text
1 Work Unit:
10〜500 objects程度
```

必要に応じて大規模Timelineのみ独立。

---

## 6. P4 Checkout

Editorはファイル状態を表示する。

例:

```text
Read-only
Checked out by me
Checked out by another user
Modified
Out of date
Not in depot
Conflict
```

編集開始時:

```text
This Work Unit is read-only.
Check out from Perforce?
```

内部:

```bash
p4 edit path/to/workunit
```

---

## 7. Work Unit Root

Mixer Treeを複数Work Unitに分割するとき、Subtree root単位でownershipを持つ。

```text
Master
├─ SFX      <- SFX.mixer-wu
├─ Music    <- Music.mixer-wu
└─ Voice    <- Voice.mixer-wu
```

Master側はExternal Work Unit Referenceを持つ。

---

## 8. Shared Object

巨大なSharedファイルを避ける。

悪い例:

```text
Parameters.audio-wu
```

良い例:

```text
Parameters/
├─ Global.params-wu
├─ Character.params-wu
├─ Vehicle.params-wu
├─ Music.params-wu
└─ UI.params-wu
```

---

## 9. GUID

Object ID:

```text
128-bit UUID
```

Build時には必要に応じて64-bit compact runtime IDへ変換可能。

MappingはBuild artifactとして残す。

```text
UUID -> RuntimeObjectId
```

---

## 10. Rename / Move

Rename:

- GUID維持
- path変更
- reference unaffected

Move between Work Units:

- GUID維持
- ownership metadata更新
- external refs自動更新

---

## 11. Merge

可能な限りtext merge可能なsource representationを用いる。

Compiler/Editor側でSemantic Mergeも将来提供する。

例:

```text
A:
Randomにwave A追加

B:
Randomにwave B追加
```

単純なline merge失敗時でもAST mergeで両方採用可能。

---

## 12. Lock粒度

P4 exclusive lockが必要になる可能性が高い対象:

- Binary media
- Certain GUI-only artifact
- Imported proprietary data

テキストWork Unitは基本mergeableを推奨。
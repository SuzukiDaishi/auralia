# 33. Bank, DLC, Patch and Dependency Model

> **Status: INFORMATIVE — superseded by v0.4.3 normative set on conflict.**


## 1. BankをDeployment Unitとして維持

Work Unit / Folderとは分離。

---

## 2. Init / Shared Data

Wwise的なInit Bankそのものを強制する必要はないが、
共通runtime definitionsをどこへ置くか明示する。

候補:

```text
Project Manifest
Shared.abank
Per-bank embedded definitions
```

v0.4推奨:

- Bankは自己記述可能
- shared profileではShared Bankを許可
- standaloneは必要情報をlink

---

## 3. Dependency

Bank Manifest:

```text
requires[]
optional[]
replaces[]
```

---

## 4. Overlay / Patch

```text
Base
 ↓
Patch 1
 ↓
DLC
 ↓
Hotfix
```

同一Resource IDが複数Layerにある場合、
後からmountしたpackageを優先する。

---

## 5. Stable Resource ID

PatchでPath変更してもidentityを維持できるようStable IDを使う。

---

## 6. Bank Version Compatibility

```text
format version
runtime ABI
project namespace
build generation
```

を検証。

---

## 7. Language

Language packageをoverlayとしてmount可能。

---

## 8. Plugin Dependency

Standalone:

```text
plugin wasm embedded
```

Shared:

```text
require hash
```

PatchでPlugin更新する場合、
ABI/version constraintsを満たす必要。

---

## 9. Why Included

Linkerがdependency edge reasonを記録できるdebug manifestを生成。

Release Bankへはstrip可能。

---

## 10. Patch Size Report

```text
Base Bank 120 MB
Changed media 4.2 MB
Changed IR 12 KB
New WASM 380 KB
Patch total 4.7 MB
```

---

## 11. Deterministic Packing

同じinputならchunk order/hashを可能な限り固定。

差分patch効率を高める。

---

## 12. Streaming/DLC

Remote chunk locatorをmanifestでoverrideできる。

ただしSecurityとしてsigned manifestを将来検討。
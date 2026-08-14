# 06. Compiler, Audio IR and Linker

> **Status: INFORMATIVE — superseded by v0.4.3 normative set on conflict.**


## 1. Build Pipeline

```text
Rust DSL / Other Frontend
        ↓
     Parse / Expand
        ↓
       Audio AST
        ↓
Type / Reference Validation
        ↓
       Audio IR
        ↓
    Optimization
        ↓
      .aobj
        ↓
   Audio Linker
        ↓
Media Cook + WASM Link
        ↓
      .abank
```

---

## 2. なぜIRが必要か

RustをそのままRuntimeで実行しない。

Audio IRにすることで:

- Native/Webで同一意味論
- optimization
- validation
- dead asset elimination
- GUI visualization
- profiler symbol
- hot reload
- bank partition
- deterministic execution
- AI analysis

が可能。

---

## 3. Audio IR例

```text
Event #120
  Root -> Node #800

Node #800
  Type = Switch
  Parameter = Surface
  Cases:
    Grass -> #810
    Stone -> #820

Node #810
  Type = Random
  Mode = Shuffle
  AvoidLast = 2
  Children = [#900, #901, #902]

Node #900
  Type = Media
  MediaId = 0x12345678
```

---

## 4. Runtime IRとAuthoring Metadataの分離

Authoring:

- display name
- comments
- GUI position
- color
- folder path
- source span
- P4 metadata

Runtime:

- IDs
- opcodes
- parameter indices
- graph edges
- routing
- numeric values

Release Bankでは不要なAuthoring情報をstrip可能。

---

## 5. Audio Object File

拡張子案:

```text
.aobj
```

C/C++の`.o`に相当する中間生成物。

含むもの:

- compiled Audio IR fragment
- symbol table
- unresolved references
- media dependency list
- plugin dependency list
- debug/source mapping
- exported events

---

## 6. Symbol

例:

```text
event::Weapon::Rifle::Fire
parameter::Surface
bus::SFX::Weapon
plugin::com.example.reverb
```

Build時にStable Runtime IDへ解決。

---

## 7. Linker

Audio Linkerは複数`.aobj`を統合。

処理:

1. symbol resolve
2. duplicate check
3. reference resolve
4. graph merge
5. bank root reachability
6. dead code elimination
7. dead media elimination
8. plugin collection
9. media cooking
10. runtime ID packing
11. TOC generation
12. package

---

## 8. Dead Asset Elimination

Bank entry/exportから到達不能なものはRelease buildで除外可能。

```text
Entry
 └─ Event A
     ├─ audio1
     ├─ audio2
     └─ synth.wasm

Unused Event B
 └─ old.wav
```

`Event B`, `old.wav`はBankに入れない。

---

## 9. Optimization候補

- constant folding
- curve resampling
- flatten simple sequence
- bus lookup pre-resolution
- parameter index packing
- node dispatch table packing
- graph topological ordering
- media deduplication
- identical sample deduplication
- WASM module deduplication
- string stripping
- alignment packing

---

## 10. Debug Symbol

Debug buildでは以下を残す。

```text
Runtime ID
↔ GUID
↔ Logical Path
↔ Source File:Line
```

Profilerから元DSLへjump可能にする。

---

## 11. Incremental Build

Hash単位:

- source AST
- media content
- media import setting
- plugin binary
- target
- compiler version

変更されていない`.aobj`は再生成しない。

Media encodeもcontent hashでcacheする。
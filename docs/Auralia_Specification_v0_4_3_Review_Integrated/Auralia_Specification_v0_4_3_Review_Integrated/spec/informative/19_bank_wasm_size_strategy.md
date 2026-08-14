# 19. Bank and WASM Size Strategy

> **Status: INFORMATIVE — superseded by v0.4.3 normative set on conflict.**


## 1. 想定される問題

AuraliaのPortable Bankは魅力的だが、単純実装すると:

```text
Bank A -> reverb.wasm 2MB
Bank B -> reverb.wasm 2MB
Bank C -> reverb.wasm 2MB
```

のように重複する。

さらにAudio自体が大部分を占めるため、「WASMだけ」に注目しても不十分。

---

## 2. Sizeを4種類に分ける

### Distribution Size
disk/CDN上。

### Compressed Transfer Size
HTTP compression等を含む転送量。

### Resident Memory
decode/cache後。

### Executable/Compiled Code Memory
WASM JIT/AOT後のcode cache。

Build reportでは混ぜない。

---

## 3. 基本戦略

### Builtin First

一般DSPはRuntime builtin。

### Reachability

Bank exportsから到達しないcode/mediaを除外。

### Content Hash Dedup

同一resourceを1回だけ格納。

### Shared Profile

複数Bank共通WASMをPlugin Storeへ外出し。

### Standalone Profile

必要時だけ依存をbundle。

---

## 4. WASM Optimization Pipeline

例:

```text
Rust/C/C++/Other
 ↓
WASM
 ↓
strip debug/name
 ↓
wasm-opt profile
 ↓
Auralia ABI validation
 ↓
content hash
 ↓
Bank Link
```

---

## 5. Suggested Profiles

### web-small

- aggressive size opt
- strip debug
- builtin DSP preferred
- Opus media
- HTTP Range friendly

### desktop-performance

- speed-oriented wasm opt
- SIMD allowed if target supports
- larger media blocks

### standalone-share

- full dependencies embedded
- reproducible package
- optional signature

### game-shared

- plugin dedup across banks
- external shared cache
- bank patch friendliness

---

## 6. Plugin Granularity

巨大な万能WASM pluginより、必要機能だけLinkできる構造も検討。

ただしmodule分割しすぎると:

- instantiation overhead
- metadata overhead
- call boundary

が増える。

Auralia profilerで実測して決める。

---

## 7. Mediaが通常最大

Bank size UIでは:

```text
Media
WASM
IR
Metadata
Seek Tables
```

を分ける。

「Bankが大きい」問題の原因がAudioなのかWASMなのか即分かるようにする。

---

## 8. Build Failure Budget

```toml
[profile.web.budget]
bank_max_mb = 25
wasm_max_mb = 2
initial_fetch_mb = 1.5
resident_max_mb = 64
```

CIに使う。

---

## 9. Initial Fetch Budget

WebではBank全体sizeより:

```text
最初に再生可能になるまで何byte必要か
```

が重要。

TOC/IR/default-entry dependenciesだけ先にfetchする。

`auralia size`で:

```text
Total: 120 MB
Initial playable set: 820 KB
```

のように出す。

---

## 10. Compiled WASM Cache

Web/Native hostが同じContent Hashのmoduleを複数Bankから要求した場合:

```text
compile once
instantiate many
```

を可能にする。

---

## 11. Optional AOT

Native向けにはtrusted buildでWASMをAOT compile/cacheする余地を残す。

Bank canonical dependencyはportable module hashで保持する。

---

## 12. Recommendation v0.3

最初のprototypeでは:

1. Standalone Bank
2. in-bank content hash dedup
3. Builtin DSP
4. wasm-opt integration
5. size report

まで実装。

Shared Plugin Storeはv0.4以降でもよいが、format上はexternal dependencyを表現できるよう先に予約する。
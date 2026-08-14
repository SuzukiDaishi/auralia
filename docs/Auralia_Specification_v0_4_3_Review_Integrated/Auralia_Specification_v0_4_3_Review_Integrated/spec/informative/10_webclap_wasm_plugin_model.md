# 10. WebCLAP / WASM Plugin Model v0.3

> **Status: INFORMATIVE — superseded by v0.4.3 normative set on conflict.**


> **Informative. v0.4.2 normative behavior is defined by documents 38–65; use those on conflict.**


## 1. v0.3方針

WASMはAuraliaの重要なPortable Extension形式だが、**すべてのDSPをWASM化するものではない**。

```text
Runtime DSP
├─ Builtin DSP
├─ Portable Raw WASM
├─ WebCLAP/WASM
└─ Optional Native Fast Path
```

基本演算をBuiltinに寄せることでBank肥大化を防ぐ。

---

## 2. WASMの位置づけ

WASM:

- portable executable format
- sandbox可能
- Web/Native両方でホスト可能
- Project-specific logicを持ち運べる

Auralia Bankへ入れる対象:

- custom synth
- procedural generator
- special DSP
- WebCLAP plugin
- optional user logic

入れない対象:

- Audio DSLそのもの
- Event Graphの一般処理
- Random/Sequence/Timeline VM
- 基本Bus mixing

これらはRuntime IR + Builtin Runtimeで処理する。

---

## 3. Raw DSP ABI

Realtime処理は最小ABIを採用する。

概念:

```c
create()
prepare(sample_rate, max_frames, layout)
process(frames, audio_io, events)
reset()
destroy()
```

block内events:

- parameter
- note on/off
- transport
- modulation

sample_offset付き。

---

## 4. Component Modelの使いどころ

WIT/Component Modelは管理面のinterface定義に有力。

例:

- plugin metadata
- capabilities
- preset/state
- configuration
- resource lifecycle

一方、Audio blockを高水準listとして毎callback受け渡す方式はコピー・lifting/loweringコストを評価する必要がある。

したがってv0.3では:

```text
Control / Discovery
  → Component-style interfaceを検討

Realtime Audio Process
  → dedicated low-level ABI
```

と分離する。

---

## 5. WebCLAP

CLAPの考え方から:

- stable ABI
- host/plugin separation
- extension mechanism
- explicit thread contract

を取り入れる。

WebCLAPを採用する場合も、Auralia Runtime内部では共通`AudioProcessor` abstractionへ変換する。

---

## 6. Plugin Identity

```text
PluginId
Version
ABI Version
Content Hash
Capabilities
```

例:

```text
com.example.granular
1.2.0
abi=3
sha256=...
```

---

## 7. Deduplication

同一Content HashのWASMはStandalone Bank内で1回だけ格納。

Shared profileでは:

```text
PluginStore[hash]
```

へ外出し可能。

---

## 8. wasm-opt

Release profileでBinaryen `wasm-opt`相当の最適化をbuild pipelineへ組み込める設計とする。

Profile例:

```toml
[profile.release.wasm]
opt = "size"
strip_names = true
```

速度優先Profileではsize最小化を強制しない。

---

## 9. Code SizeとInstance Sizeを分けて測る

Profiler/Build reportでは:

- compressed file size
- uncompressed module size
- compiled code cache estimate
- linear memory initial/max
- instance count
- shared instance eligibility

を別々に表示する。

---

## 10. Instance Sharing

Stateless/Shareable pluginは複数Nodeからmodule compiled artifactを共有できる。

ただしplugin stateはinstanceごとに分離。

```text
Compiled Module = shared
Instance State  = per node/voice as needed
```

---

## 11. Per-Voice WASMを避ける

Synthなど本当にvoice-specificな場合を除き:

```text
1 voice = 1 WASM VM
```

をデフォルトにしない。

可能ならplugin instanceが複数voiceを内部処理する設計を許可する。

---

## 12. Native Fast Path

Portable WASMをcanonical fallbackとして保持しつつtrusted platformではnative implementationを使える。

```text
plugin ID
├─ portable wasm
└─ native override
```

Bank semanticsは変えない。

---

## 13. Security

Untrusted Bankでは:

- Native extension禁止
- WASM capability制限
- file/network unavailable
- CPU budget
- memory budget
- optional signature verification

を適用可能にする。
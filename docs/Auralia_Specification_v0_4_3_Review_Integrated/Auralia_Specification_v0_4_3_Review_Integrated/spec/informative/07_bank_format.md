# 07. Auralia Bank Format v0.3

> **Status: INFORMATIVE — superseded by v0.4.3 normative set on conflict.**


> **Informative. v0.4.2 normative behavior is defined by documents 38–65; use those on conflict.**


## 1. 目的

Auralia Bank (`*.abank`) は:

> **Audio Program + Media + Portable Extensionを格納する、Random Access可能なPortable Binary Container**

である。

「ゲーム以外ではWAV/MP3のように1ファイルで渡せる」性質を維持する。

ただし大規模ゲームで毎Bankに同じWASMを複製しないため、v0.3ではPackaging Profileを正式に分離する。

---

## 2. Logical BankとPhysical Packageを分離

```text
Logical Bank
├─ Events
├─ Timeline
├─ Mixer refs
├─ Media refs
└─ Plugin refs
```

これをPackaging時に:

```text
Standalone
Shared
Streaming
```

へ変換する。

---

## 3. Standalone Bank

```text
Battle.abank
├─ Manifest
├─ Audio IR
├─ Audio
├─ MIDI
├─ Required WASM
├─ Required WebCLAP
├─ DSP metadata
└─ Entry Point
```

特徴:

- 1ファイル
- 外部依存を最小化
- Auralia Playerで即再生
- Web demoに置きやすい
- Asset販売/共有にも向く

共通Auralia Runtime自体は通常外部だが、Bankに必要なProject-specific executableは内包する。

---

## 4. Shared Game Bank

```text
Auralia Runtime
Shared Plugin Store
├─ reverb@hash.wasm
├─ granular@hash.wasm
└─ synth@hash.wasm

Banks/
├─ Player.abank
├─ Weapon.abank
└─ Music.abank
```

BankにはPlugin Content Hash / Requirementだけを持てる。

目的:

- 重複WASM削減
- patch size削減
- memory sharing
- startup time改善

---

## 5. 同じProjectから両方出せる

```bash
auralia build --bank Battle --profile standalone
auralia build --bank Battle --profile game-shared
```

Authoring定義は変更しない。

---

## 6. WASM肥大化への対策

LinkerはBank rootから到達可能なPluginだけ収集。

```text
Entry
 ↓
Events
 ↓
DSP Graph
 ↓
Plugin Dependencies
```

未使用Pluginは入れない。

さらに:

1. content hash dedup
2. identical module dedup
3. unused export elimination
4. wasm-opt size profile
5. debug/name section strip
6. shared plugin resolution
7. optional native implementation selection

を行う。

---

## 7. Runtime Builtin DSPを優先できる

Gain/Biquad/Panなど基本処理まで個別WASMにしない。

```text
Builtin DSP
├─ Gain
├─ Pan
├─ Biquad
├─ Dynamics basic
└─ utility nodes

Portable Extension
├─ special synth
├─ custom granular
└─ custom proprietary DSP
```

これでBankのコード量を抑える。

---

## 8. Container Layout

```text
+----------------------------------+
| Fixed Header                     |
+----------------------------------+
| Bootstrap Manifest               |
+----------------------------------+
| TOC / Chunk Index                |
+----------------------------------+
| Runtime IR                       |
+----------------------------------+
| Curves / Tables                  |
+----------------------------------+
| MIDI                             |
+----------------------------------+
| WASM/WebCLAP                     |
+----------------------------------+
| Audio Media Chunks               |
+----------------------------------+
| Debug Symbols (optional)         |
+----------------------------------+
| Signature (optional)             |
+----------------------------------+
```

---

## 9. Header Draft

```c
struct ABankHeaderV3 {
    uint8_t magic[8];
    uint16_t format_major;
    uint16_t format_minor;

    uint32_t flags;

    uint64_t file_size;

    uint64_t manifest_offset;
    uint64_t manifest_size;

    uint64_t toc_offset;
    uint64_t toc_size;

    uint8_t bank_content_hash[32];

    uint32_t required_runtime_abi;
    uint32_t reserved;
};
```

---

## 10. TOC Entry

```c
struct ABankEntryV3 {
    uint64_t resource_id;

    uint32_t resource_type;
    uint32_t codec_or_encoding;

    uint64_t offset;
    uint64_t stored_size;
    uint64_t decoded_size;

    uint32_t alignment;
    uint32_t flags;

    uint8_t content_hash[16];
};
```

---

## 11. Compression

Bank全体圧縮を避ける。

- Metadata/IR: zstd候補
- WASM: zstd候補
- PCM: optional lossless compression
- Music/SFX: Opus/Vorbis/FLAC/PCM等
- already-compressed mediaは二重圧縮しない

---

## 12. Browser Partial Loading

StandaloneでもTOCを先頭近くに置くことで:

```text
1. Header
2. Manifest
3. IR
4. Default Entryが必要とするMedia
```

の順にRange Fetch可能にする。

「1ファイル」と「全部先読み」は同義にしない。

---

## 13. Default Entry Point

Bankは:

```text
default_entry
named_exports[]
```

を持つ。

Auralia Player:

```text
open Battle.abank
→ default_entryをplay
```

ゲーム:

```text
bank.play("Weapon.Fire")
```

---

## 14. Bank Size Report

Build時に必ずsize breakdownを出せるようにする。

```text
Battle.abank        18.2 MiB
  Audio             15.8 MiB
  MIDI              0.2 MiB
  Runtime IR        0.08 MiB
  WASM              1.5 MiB
  Metadata          0.1 MiB
  Seek Tables       0.4 MiB
  Other             0.12 MiB
```

さらに:

```text
duplicate prevented
shared candidate
largest resources
unused candidates
```

を表示。

---

## 15. Bank Budget

Project profile:

```toml
[bank.Battle.budget]
total_mb = 32
wasm_mb = 4
resident_mb = 8
```

CIで超過をerror/warningにできる。

---

## 16. Canonical Definition

Auraliaでは:

```text
1-file portability
```

を重要機能として維持するが、

```text
every Bank must duplicate every dependency
```

とは定義しない。

Standalone packagingは**明示的なlink mode**である。
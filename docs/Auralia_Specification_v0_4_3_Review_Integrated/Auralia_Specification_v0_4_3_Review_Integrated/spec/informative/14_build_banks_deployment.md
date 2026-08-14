# 14. Build, Banks and Deployment

> **Status: INFORMATIVE — superseded by v0.4.3 normative set on conflict.**


## 1. BuildをCompilerとして扱う

```text
Authoring Source
      ↓
Compile
      ↓
.aobj
      ↓
Link
      ↓
.abank
```

「Cook」はMedia transformの一工程。

---

## 2. Bank定義

Bankはdeployment boundary。

Work Unitとは無関係。

```text
10 Work Units -> 1 Bank
1 Work Unit  -> 3 Banks
```

どちらも可能。

---

## 3. Bank Root

Bankは:

- default entry
- named exports
- include roots

を持つ。

Linkerはそこから依存Graphを辿る。

---

## 4. Build Profile

```toml
[profile.desktop]
audio_codec = "opus"
quality = 0.9
stream_threshold_kb = 512

[profile.mobile]
audio_codec = "opus"
quality = 0.65
stream_threshold_kb = 256

[profile.web]
audio_codec = "opus"
quality = 0.75
wasm_plugins = true
```

---

## 5. Media Cook

Assetごとに:

- decode source
- channel conversion
- resample
- loudness normalize optional
- trim
- encode
- seek table
- chunk

を行う。

Source mediaはBankに直接そのまま入れる必要はない。

---

## 6. Embedded Bank

1ファイル完結。

```text
battle.abank
```

ゲーム外でwav/mp3のような「1ファイル再生感覚」を狙う形式。

---

## 7. Split Bank

AAA等の大規模用途。

```text
level.abank
level.amedia
```

ただしportable single-file思想を壊さないためoptional。

---

## 8. Streaming

HTTP/CDNまたはlocal fileからchunk fetch。

Bank TOCにremote chunk mappingを持てる。

---

## 9. Web配布

本体:

```text
battle.abank
```

共通Runtime:

```text
auralia-runtime.js
auralia-runtime.wasm
```

使用:

```js
const bank = await runtime.loadBank(fetch("battle.abank"));
bank.play();
```

BankをJS化しない。

---

## 10. Native Embed

必要なら:

```text
battle.abank
```

をresourceへ埋め込み可能。

CLIで:

```bash
cargo auralia embed --bank Battle --lang cpp
```

生成:

```text
battle_bank.h
battle_bank.bin
```

---

## 11. Incremental Bank

Large project向けにLinker cacheを持つ。

変更のないMedia/WASM chunkは再利用。

---

## 12. Manifest

Bank Manifestには:

```text
name
version
default entry
exports
required runtime ABI
channel capability
required plugins
estimated memory
bank dependencies
metadata
```

を含む。

---

## 13. Bank依存

Init Bankなど共通Bankを許可する。

```text
LevelForest.abank
  requires Init.abank
```

ただしStandalone Embedded Profileでは依存Bank内容をlinkして1ファイル化できる。
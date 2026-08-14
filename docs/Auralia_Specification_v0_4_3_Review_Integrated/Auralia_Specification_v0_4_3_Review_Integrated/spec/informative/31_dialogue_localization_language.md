# 31. Dialogue, Localization and Language

> **Status: INFORMATIVE — superseded by v0.4.3 normative set on conflict.**


## 1. LocalizationをBuild後のファイル置換だけにしない

AuraliaではLanguageを正式なControl / Deployment dimensionとする。

```text
Language
Locale
Voice Variant
Subtitle Metadata
```

---

## 2. Localized Asset

```auralia
dialogue ShopGreeting {
    ja-JP => audio "voice/ja/shop_greeting.wav";
    en-US => audio "voice/en/shop_greeting.wav";
}
```

Fallback:

```text
ja-JP
 ↓
ja
 ↓
project default
```

---

## 3. Language Bank

Build:

```text
Common.abank
Voice.ja-JP.abank
Voice.en-US.abank
```

またはStandaloneへbundle。

---

## 4. External Dialogue

大量音声はExternal Sourceと統合。

```text
Dialogue event structure
+
runtime-resolved voice media
```

---

## 5. Dialogue Metadata

```text
dialogue id
speaker id
subtitle key/text
duration
lip-sync metadata
phoneme timing
localization status
take/version
```

Runtimeに不要なworkflow metadataはstrip可能。

---

## 6. Dynamic Dialogue

条件ツリー:

```text
Character
Situation
Mood
PreviousLine
Random
```

からlineをresolve。

ただしEvent Switch treeを巨大化させず、専用Decision Table/Treeを持つ案を採用。

---

## 7. Dialogue Resolver

Input:

```text
variables/context
```

Output:

```text
Playable/ExternalSource key
```

---

## 8. Runtime Dynamic Sequence

Resolved phrase/wordをsample-aware sequenceへ追加する機能を将来許可。

実況・スポーツゲーム等を想定。

---

## 9. MIDI/Synthとの関係

Dialogue DomainはNote/Event Streamとは別Semantic Domain。

ただしcallback/action infrastructureは共有可能。

---

## 10. List Editor

Localization table:

```text
ID           ja-JP   en-US   Status JA  Status EN  Subtitle
Greeting     ✓       ✓       Final      Final
Damage01     ✓       -       Final      Missing
```

---

## 11. AI

AI利用例:

- missing localization検出
- naming consistency
- bank allocation提案
- metadata補完

音声生成自体はAuralia Core仕様外。
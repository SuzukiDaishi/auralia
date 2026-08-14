# Auralia Specification v0.4.2 — 実装観点レビュー

対象: `Auralia_Specification_v0_4_2_Final_Reviewed`（70ファイル） 正本: `38–55` および `58–65`。`56/57/66` は informative、`00–37` は背景資料。

---

## 0. 総評

正本セット（38–55, 58–65）は、ゲームオーディオミドルウェアの仕様としてはかなり踏み込んで書かれている。特に以下は「二実装が一致する」レベルまで到達している。

- `.abank` ヘッダ/TOC のバイトレイアウト（46）
- Event RNG（64: SplitMix64 + SHA-256 seed + Lemire rejection）
- 同一サンプル時刻のイベント順序（41 §8）
- スレッド/RT制約（40）
- Bank generation とホットリロードの非移行モデル（42, 63）
- リゾルバスナップショットによるパッチ意味論（63 §3）

一方で、**「正本の中で参照されているのに、どこにも本体スキーマが定義されていないもの」が複数あり、そこが実質的な着手ブロッカー**になっている。また 38 §6 が掲げる決定論保証と、44 §4 の "estimate" 記述が論理的に噛み合っていない。

以下、重大度順に整理する。

---

## 1. 実装ブロッカー（これがないとコードが書けない）

### B-1. `PropertyTable` の本体スキーマが存在しない ★最重要

- 46 §5 に ResourceType 4 `PropertyTable` が登録されている。
- 59 §16 の singleton テーブル一覧にも含まれている。
- **しかし 59 に** **`PropertyTable`** **の body 定義がない。**
- 一方で `property_set_index u32` は EventTable(59 §5) / MixerTable(59 §10) / DspGraphTable(59 §11) / AudioIR Node(45 §3) の全てで使われている。

59 §7 が定義しているのは `PropertySet = array of [PropertyId u16, typed_value]` という**要素の形**だけで、テーブル全体（PropertySet の配列である、という envelope）が未定義。`property_set_index` が何の配列への添字なのかが正本上どこにも書かれていない。

→ Bank ライタも Bank ローダも書けない。

### B-2. Core PropertyId 20個の型・単位・既定値・合成規則の表がない ★最重要

43 §4 は「全プロパティスキーマは value type / unit / static default / allowed static scopes / **runtime composition rule** / range / clamp behavior を宣言しなければならない」と MUST で要求している。

しかし 59 §7 の Core PropertyId レジストリは **ID と名前だけ**の20行リストで、上記7項目が一つも書かれていない。

具体的に困る例:

| PropertyId 不明点             |                                                                                           |
| -------------------------- | ----------------------------------------------------------------------------------------- |
| `PitchRandomMin/Max` (3,4) | 単位は semitone か %か。54 §12 の例では `pitch_random 2%` と単一プロパティ名で書かれており、レジストリの Min/Max 二分割と対応しない |
| `VoiceLimitScope` (12)     | 取りうる enum 値の一覧が未定義（Global / Category / Scope / Event?）                                    |
| `SpatialMode` (14)         | enum 値未定義（2D / 3D / Passthrough?）                                                         |
| `MediaResidency` (9)       | 49 §1 の Resident/Stream/Prefetch/External と対応するはずだが、External は Media 側で指定できるのか不明          |
| `CategoryMembership` (17)  | PropertySet の要素として配列を持てるのか（typed\_value の型体系が未定義）                                         |
| 全般                         | 43 §5 の "Ratio scalar" 扱いか "Continuous DSP scalar" 扱いかがどれも判定できない                          |

→ 43 §5 の合成規則は書かれているが、**どのプロパティにどの規則を適用するかが決まらない**ので、実効値計算が実装依存になる。38 §6 の決定論要求と直接衝突する。

### B-3. `AttenuationTable` が完全に未定義

- 46 §5 に ResourceType 22 として登録。
- 59 §16 の singleton 一覧にも記載。
- PropertyId 15 `AttenuationResource` が参照する。
- 53 §7「Distance curves evaluate before voice audibility/virtualization score」が前提にする。
- 58 の分類表では「Emitter/Listener/basic attenuation」は **CORE\_V1**。
- 65 §1 のパスケースでも `attenuation CharacterNear` が使われている。

**にもかかわらず、距離減衰カーブのデータ形式（カーブ点列か関数型か、min/max distance、ロールオフ種別、コーン減衰パラメータ、LPF連動）が一行も定義されていない。**

CORE\_V1 の必須機能でこれは致命的。しかも B-2 と組み合わさって、44 §4 の audibility 推定も定まらない。

### B-4. Callback レコードのABI / 登録APIが未定義

- 40 §7 が callback ring と `auralia_runtime_dispatch_callbacks()` を規定。
- 47 §16 は「Callbacks are registered by a non-render API」と書くが、**その API のシグネチャが 47 に存在しない**。
- コールバックレコードの構造体（種別、EventInstanceHandle、ResourceId、marker id、sample time、user data）も未定義。
- 45 §16 の `EmitCallback` / opcode 11 と 12 `Trigger` が何をペイロードとして運ぶかも未定義（`callback_or_trigger_id u32` のみ）。

→ 65 §6 の「subtitle/marker callback delivered off Render Thread」が検証不能。C ABI v1 適合の判定ができない。

### B-5. `required_features` レジストリがない

- 59 §4 Manifest key 5 = `required_features array(u32)`。
- 46 §10 の validation step 8、55 のfuzz項目「unknown required feature」、65 §13 のテストが全てこれに依存。
- **feature ID の値が一つも定義されていない。**

特に 60 §11 が「optional codec を使う Bank は Manifest で required codec feature を宣言しなければならない」と MUST しているのに、そのIDが無い。

### B-6. `TimelineTable` / `DependencyManifest` の本体未定義、`StringTable` は完全に孤児

| リソース 状況                      |                                                                                                                                                      |
| ---------------------------- | ---------------------------------------------------------------------------------------------------------------------------------------------------- |
| `TimelineTable` (RT 9)       | 46/59 §16 に名前のみ。body 未定義。しかも 45 §2 で Playable node kind 8 = Timeline も存在し、**どちらに格納するのかが二重定義**                                                        |
| `DependencyManifest` (RT 18) | 名前のみ。59 §4 の Manifest key 6 `dependencies` と役割が重複。どちらが正か不明                                                                                           |
| `StringTable` (RT 15)        | 46 §2 のヘッダに `string_table_offset/size` があり、RT 15 にも登録。**59 には一切登場しない。** ASD1 は CBOR text を直接埋めるので、そもそも何のための機構か不明                                     |
| `SeekTable` (RT 14)          | 60 §11 に `(source_sample u64, media_payload_byte_offset u64)` とあるが、これが ASD1 なのか raw 配列なのかが 46 §8 の「structured metadata」一覧に SeekTable が含まれる一方で形式明記がない |

### B-7. PluginManifest の `parameters array` に要素スキーマがない

59 §13 key 7 = `parameters array`。中身が未定義。

48 §6 の Event record type 9 `Parameter` は `id u32` でパラメータを指すが、**この id と PluginManifest のパラメータ定義の対応付けが規定されていない**。59 §9 SnapshotTable / §15 BindingTable の `target_kind 2 = PluginParameter` + `property_or_parameter_id u32` も同じ id 空間に依存している。

→ WASM プラグインにパラメータを送れない。CORE\_V1 の「WASM AudioEffect/Instrument/Generators」が成立しない。

---

## 2. 決定論保証と矛盾している箇所

### D-1. 38 §6 vs 44 §4 — victim 選択が実装依存になる

38 §6 は実装間で一致しなければならない項目に **「voice limits/victim」「physical/virtual state」** を明記している。

しかし 44 §4 の `estimated_audibility_db` は:

- `parent bus static/runtime gain estimate` ← **"estimate" とだけ書かれ算出法が未定義**
- `spatial distance/cone attenuation` ← B-3 によりカーブ形式が未定義
- `If estimate unavailable: 0 dB is used` ← **「不可能なとき」の条件が未定義**

audibility は victim tuple の第2キーであり、`StopQuietest` では第1キーである。ここが実装依存だと 38 §6 の保証が破れる。

**これは仕様全体の看板である「二実装の一致」を直接崩している最大の論理穴。**

### D-2. 64 §4 の `node_activation_serial` のスコープが未定義

```
node_state = u64_le(SHA-256(
  u64_le(instance state initial seed) || Node ResourceId[16] || u64_le(node_activation_serial)
)[0..8])

```

この `node_activation_serial` が **EventInstance ローカルなのか Runtime グローバルなのか書かれていない**。

グローバルだと、無関係な他イベントの再生回数によって同一イベントの乱数列が変わる → 38 §6 の determinism boundary（Bank/config/seed/command stream が同一なら一致）は保たれるものの、**単体テストやゴールデンレンダの再現性が実質失われる**。

→ EventInstance ローカルの活性化カウンタと明記すべき。

### D-3. 59 §1 の決定論エンコーディングを 59 §4 / §17 自身が破っている

59 §1: 「map keys are unsigned integers」「map entries sorted by numeric key ascending」

しかし:

- 59 §4 Manifest key 4: `exports map(text -> bytes16)` ← **text キー**
- 59 §17 LocalizationTable: `entries map(ResourceId -> ...)` ← **byte string キー**

いずれもプロファイル違反であり、かつ**これらのソート順が未定義**なので「deterministic Bank writer」（38 §4 Authoring 適合要件）が成立しない。

### D-4. ビルド再現性: Zstd のバージョン/レベルが未固定

46 §12 でリソース単位 Zstd を許可、38 §4 が deterministic Bank writer を要求。Manifest には `compiler_id` はあるが zstd のバージョン・レベル・パラメータがない。zstd は実装/レベルでバイト列が変わるため、**同一ソースから bit-identical な** **`.abank`** **は現状保証されない**。

---

## 3. 仕様が揺れている / 二重定義になっている箇所

### S-1. 「BankIndex」という語が3つ以上の別々の索引空間に使われている ★重要

39 §5 の `BankIndex` は「到達可能な Bank ローカルリソースを (ObjectKind, ResourceId) でソートして 0..N-1 を振る」もの。

一方 45 では:

- `children[] BankIndex`（Random/Sequence の子）
- `fallback_node: local BankIndex`
- Node は `resource_index u32 // INVALID_INDEX for anonymous node` を別途持つ

**匿名ノードは ResourceId を持たないため、39 §5 のアルゴリズムでは BankIndex を割り当てられない。** つまり 45 の `children[] BankIndex` は実際には **AudioIR nodes 配列の添字**であって、39 の BankIndex とは別物。

さらに 59 では以下が全部「index」と呼ばれ、全部別の配列を指している:

| フィールド 実際の指し先                    |                              |
| ------------------------------- | ---------------------------- |
| `root_node_index` (EventTable)  | AudioIR nodes 配列             |
| `category_indices` (EventTable) | CategoryTable 配列             |
| `output_bus_index` (EventTable) | MixerTable 配列                |
| `property_set_index`            | PropertyTable 配列（B-1 により未定義） |
| `dsp_graph_index` (MixerTable)  | DspGraphTable 配列             |
| `parent_bus_index` (MixerTable) | MixerTable 配列                |

39 §5 のグローバル BankIndex がこのどれとも一致しない。**用語を分離しないと、リンカとローダで確実にバグる。**

### S-2. 44 §2 の victim tuple と §7/§8 が矛盾

- §2「victim tuple = priority → audibility → start → serial（昇順、先頭が victim）」を汎用ルールとして提示
- §6 StopLowestPriority = フルタプル（= §2）
- §7 StopOldest = `(start, serial)` のみ、priority/audibility 無視
- §8 StopQuietest = `(audibility, priority, start, serial)`

→ §2 は実際には汎用ではなく StopLowestPriority 専用。そして **`VirtualizeVictim`** **がどのタプルで victim を選ぶのか一切書かれていない**（§5 で必須ポリシーとして列挙されているのに）。

### S-3. 62 §5 メディア解決の記述が自己矛盾

> Media path in source resolves against declared media roots **in order**. Resolution MUST yield **exactly one** file. Zero => error. **More than one => ambiguous media error.**

「in order」なら先勝ちで複数ヒットは正常。「exactly one / ambiguous error」なら全ルート走査。どちらか一方に決める必要がある。

### S-4. 42 §5 の `Prepared` 状態の所有スレッドが未定義

`event_create` は Prepared インスタンスを作り、start 前に instance parameter と ExternalSource をバインドできる（52 §9 が sample-zero バインドのためにこの経路を MUST 化）。

しかし:

- インスタンスプールは 40 §9 でRender Thread 所有として preallocate
- Prepared 中の状態はコントロールスレッドから複数回書き換えられる
- **その受け渡し（コマンドキュー経由か、共有スロット直書きか）が未定義**

コマンドキュー経由なら「bind → start」の順序保証は自然に得られるが、キュー満杯時に bind だけ落ちて start が通る危険がある。ここは明示が必要。

### S-5. 43 §2 静的優先順位で Build/Profile が Folder default に負ける

```
3. Build/Profile override
4. Folder defaults from root to leaf
5. Object local override

```

「Web ビルドでは Music を全部 Stream にする」といった典型的なプロファイル用途が、Folder default に負けて効かない。実務的にはプロファイルは leaf override より上に置くか、少なくとも「プロファイルは特定プロパティ集合に対してのみ最上位」という但し書きが要る。

### S-6. Bank 世代とミキサーツリーの関係が未定義 ★

42 §4 は「世代 N のインスタンスは N を使い続ける」。しかし:

- Mixer/Bus は Bank ごとの `MixerTable`（59 §10）
- Category gain / Snapshot は Runtime スコープの状態（50 §2）
- 60 §2 のミキサー処理順は**単一の Bus グラフ**を前提

問い:

1. 世代 N と N+1 で同じ ResourceId の Bus が定義されているとき、Bus は2本走るのか1本に統合されるのか
2. 複数 Bank をマウントしたとき（63 の Shared/DLC）、各 Bank の Mixer ツリーはどう合流するのか。Master は誰のものか
3. パッチ Bank が Bus のゲインを差し替えたとき、再生中の旧世代ボイスはどちらの Bus を通るのか

**これは 58 が CORE\_V1 とする「Shared Bank dependencies」と「Bus/Mixer」の交差点であり、未定義のままだと実装が分岐する。**

### S-7. Locale の捕捉タイミングが他と不整合

- 63 §3: リゾルバスナップショットは EventInstance 生成時に捕捉
- 50 §15: Category membership も生成時に捕捉
- 47 §17: locale は Runtime グローバル、「変更は以後の localized source resolution に影響、再生中メディアは差し替えない」

locale はスナップショットに含まれるのか、参照時に都度読むのか。「以後の resolution」が「以後の EventInstance」なのか「以後のノード進入」なのかで、長いダイアログシーケンスの途中で言語が切り替わるかどうかが変わる。

### S-8. 43 §5 の spatial\_attenuation\_db と 60 §6 の Spatial Backend で二重適用の恐れ

- 43 §5: `effective_db = ... + spatial_attenuation_db`（プロパティ合成の一部）
- 60 §6: 「3D source は Spatial Backend が bed layout にレンダリングする」

距離減衰をプロパティ合成側で掛けるのか、パンナ側で掛けるのかの境界が未定義。両方で掛けると -12dB のはずが -24dB になる。

---

## 4. `.aur` 文法（54）と IR / ユースケースの乖離

54 は「Status: NORMATIVE」だが、45 の IR と 58/65 の必須ユースケースに対して**構文が明確に足りていない**。

| 必要なもの IR/要求側 54 の構文                                           |                                                                       |                                                                              |
| ------------------------------------------------------------- | --------------------------------------------------------------------- | ---------------------------------------------------------------------------- |
| Random の子ごとの weight                                           | 45 §6 `weights[] f32`、65 §9 が「author changes Random weights」を必須テストに指定 | **なし**（`random_expr` は `property_stmt \| playable_entry` のみ）                 |
| Action 全般（Play/Stop/SetParameter/ApplySnapshot/EmitCallback…） | 45 §16 に12オペコード、58 §4/§8 のユースケース B/F が依存                              | **なし**                                                                       |
| Timeline 上の Action アイテム                                       | 45 §11 `kind = Action`                                                | **なし**（`clip_decl` は audio/midi/play のみ）                                     |
| Instrument / Generator / Scatter ノード                          | 45 §2 kind 9,10,12                                                    | **なし**（§8 の散文に "Instrument reference" とあるが `playable_expr` に production がない） |
| Attenuation 宣言                                                | PropertyId 15、65 §1 の `attenuation CharacterNear`                     | **なし**（`declaration` に含まれない）                                                 |
| Localization 宣言                                               | domain に `Localization` が存在、59 §17                                    | **なし**                                                                       |
| ExternalSource の missing\_policy / timeout / fallback         | 45 §5                                                                 | **なし**（`external_expr = "external" qualified` のみ、property\_block 不可）         |
| Blend の curve (Linear/EqualPower)                             | 45 §10                                                                | **なし**（`blend_expr` は `number => expr;` のみ）                                  |
| `play` 参照子へのゲイン等の指定                                           | Layer で各層の音量を変えるのは基本操作                                                | **なし**（`ref_expr = "play" qualified`、property\_block 不可）                     |

さらに:

### G-1. mount パスと `::` 修飾名の対応が未定義

54 §2 の `mount "SFX/Weapon"` と §20 の「qualified names resolve within logical Domain/Mount namespace」から、`playable Fire` が `Content::SFX::Weapon::Fire` になるのか `SFX::Weapon::Fire` なのか `Fire` なのかが決まらない。**全てのクロスファイル参照に影響する。**

### G-2. `samples` 単位と Runtime サンプルレートの不一致 ★重要

- 54 §4 で `samples` 単位が使える
- 45 では start/end/loop/interval が全て `u64 samples`
- 62 §2 の `Auralia.toml [runtime] sample_rate = 48000` は**プロジェクト設定**
- 41 §1 の Runtime sample rate は**Runtime 生成時に決まる**（8000–384000）

Bank にサンプルレートが記録されていない（59 §4 Manifest に `sample_rate` フィールドがない）ため、48kHz でビルドした Bank を 44.1kHz Runtime で再生したとき、`500ms` と書いた authored time がどうなるかが未定義。

- Bank 内をビルド時サンプル値で焼くなら → 8.8% ずれる
- Runtime 側で有理数変換するなら → その規則が必要（60 §7 は**メディアの**SRCしか規定していない）

Web（AudioContext は 44.1k のことが多い）と Native（48k）で同じ Bank を鳴らす、というのが製品コンセプトの中核なので、ここは必ず埋める必要がある。

---

## 5. C API / ABI（47）の不足面

47 は「complete C API surface added」と 66 で謳っているが、実際には以下が欠けている。

- **診断の取り出し API**（51 が診断レコードを MUST 化しているのに取得手段なし）
- **コールバック登録 API**（B-4）
- **ExternalSource 生成 API**（47 §12「Provider-specific creation APIs」とだけ書かれ未定義。52 の4種別に対する生成手段が無い）
- **状態照会 API**（`is_playing` / インスタンス状態 / パラメータ getter / 実効値ブレークダウン取得。43 §9 が「Runtime MUST be able to provide breakdown for debug builds」と MUST しているのに API がない）
- **`RampParameter`** はアクションオペコードにあるが C API に無い
- **Bank の export 列挙 / 名前引き**（59 §4 の `exports map` を使う手段がない）
- **Snapshot ハンドルの寿命**（`snapshot_release` はあるが、フェード完了後に自動で無効化されるのか、明示解放が必要かが未定義）
- **`auralia_io_complete`** が 49 側にしか書かれておらず 47 のヘッダ定義に無い

また 47 §5 の `AuraliaRuntimeConfig` に、40 §9 が要求する **Snapshot handle プール / Action プール / AudioScope プール**の上限フィールドが無い（`max_event_instances` / `max_logical_voices` / `max_physical_voices` のみ）。

---

## 6. 細かい誤り・要修正点

| # 箇所 内容  |            |                                                                                                                                                                                    |
| -------- | ---------- | ---------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| E-1      | 53 §5      | 「right-handed / +X right / +Y up / **+Z forward**」は**左手系**の定義。右手系で X=右, Y=上なら +Z は手前（backward）。Unity(左手Y上Z前)/Unreal(左手Z上X前) のアダプタを書く際に確実に事故る。意図がどちらかを明記すべき                         |
| E-2      | 60 §5      | Mono→Stereo が ×0.70710678（パワー保存）、Stereo→Mono が ×0.5（振幅保存）で非対称。mono→stereo→mono で 0.707 倍になる                                                                                        |
| E-3      | 44 §9      | voice steal 時の release が **0 samples**。実装するとクリックノイズが必ず出る。最低でも 2–5 ms のフェードアウトを既定にすべき                                                                                               |
| E-4      | 40 §7      | クリティカルなライフサイクルレコード用の予約が **64 エントリ固定**。55 の「500+ logical voice stress」でホストが1フレーム dispatch を怠ると溢れる。`callback_queue_capacity` に対する比率か、設定可能値にすべき                                       |
| E-5      | 59         | セクション番号が 1–14 → 17, 18 → 15, 16 の順に並んでいる（追記の痕跡）。§6 に「Enum runtime value is zero-based u32」が二重に書かれている                                                                               |
| E-6      | 45 §10     | Blend1D で「at most two adjacent children active」とあるが、パラメータが移動して子が非アクティブになったときの挙動（即停止/リリース/-inf でボイス保持）が未定義。Switch は §9 で「entry 時に1回評価、live migration なし」と明示しているのに Blend には対応する明示がない |
| E-7      | 49 §11     | starvation 既定が ShortSFX / Dialogue / Music の3つのみ。59 §12 の `media_class` には **Generic** があるが既定が無い                                                                                   |
| E-8      | 48 §10     | 「recreation/reset path explicitly supported」— その復旧 API/手順が未定義                                                                                                                      |
| E-9      | 60 §12     | Compressor/Limiter のチャンネルリンク（linked / per-channel）が未定義。「channel behavior … must follow this contract」と書きつつ contract に無い。Biquad も係数の導出式（RBJ か否か）が無く、Peaking/Shelf の Q の意味が実装で変わる    |
| E-10     | 46 §4      | TOC entry の `aux u8[8]` の用途が未定義                                                                                                                                                    |
| E-11     | 47 §5 / §4 | `output_channels` は 1..32 だが標準レイアウトは最大12。4ch や 16ch（Ambisonics 等）を指定したときのレイアウト定義が無い                                                                                                |
| E-12     | 61 §2      | プロジェクトリビジョンが全 `.aur` の全バイトの SHA-256。数千ファイル規模ではトランザクションごとに全ファイル読み直しになる。ファイル単位ハッシュのマークルにすべき                                                                                          |
| E-13     | 44 §9      | 物理ボイス枠を取れず「terminated/rejected before audible start」となった LogicalVoice が、EventInstance のライフサイクル（42 §5）でどう扱われるか（Finished 扱いか、診断が出るか）が未定義                                             |
| E-14     | 46 §13     | SELF\_PLAYABLE は `SkipSource` / `UseFallback` の ExternalSource を許容するため、「自己完結再生可能」と言いつつ黙って音が抜けるケースが成立する                                                                             |

---

## 7. 自分ならこうする（設計提案）

### 7.1 用語と索引空間を機械的に分離する

`BankIndex` という語を廃し、以下に改名する。効果が大きい割にコストが最も低い修正。

```
NodeIndex        AudioIR nodes 配列
PropertySetIndex PropertyTable 配列
BusIndex         MixerTable 配列
CategoryIndex    CategoryTable 配列
DspGraphIndex    DspGraphTable 配列
ResourceIndex    39 §5 のグローバル索引（クロス参照解決用）

```

型レベルで newtype 化して混同をコンパイルエラーにする。

### 7.2 「プロパティスキーマレジストリ」を独立した正本ドキュメントにする

B-1/B-2 を解消する最短路。59 §7 を machine-readable な表に格上げし、各行に:

```
id, name, value_type, unit, static_default, allowed_scopes,
composition_rule (AdditiveDb | AdditiveSemitone | MultiplicativeRatio |
                  LerpTarget | PriorityOverride | Immutable),
min, max, clamp_behavior, snapshot_modifier_kinds_allowed,
binding_target_allowed, sample_ramp_supported

```

これを **単一の TOML/JSON として仕様に同梱し、コンパイラ・ランタイム・Studio がそれを読む**構成にする。散文で20項目×7属性を維持するのは必ず腐る。

同時に、Snapshot の weight が各 modifier kind にどう掛かるかを明記する:

```
AddDb        : value += weight * delta_db
AddSemitone  : value += weight * delta_semitone
Multiply     : value *= lerp(1.0, m, weight)
LerpTo       : value  = lerp(value, target, weight)
OverrideBool : weight >= 0.5 で適用（あるいは weight 無視と明記）
OverrideEnum : 同上

```

現状 43 §5 は Gain について "sum(weighted\_snapshot\_db\_offsets)" と書くだけで、他の kind への weight の効き方が定義されていない。

### 7.3 決定論の境界を「制御決定論」に限定して再定義する

D-1 を解くには二択しかない。

- **案A（推奨）**: audibility 推定を完全に規定する。「bus gain は静的ゲインのみ、ランタイム bus ゲインは含めない」「spatial attenuation は AttenuationTable のカーブを規定の補間で評価した値のみ」「estimate unavailable は存在しない（全項目が常に計算可能）」と閉じる。ボイスの取り合いはゲーム体験に直結するので、ここは実装自由度を残すべきでない。
- **案B**: 38 §6 から victim / physical-virtual state を外し、「同一実装内での再現性」に格下げする。

案A を取り、audibility を\*\*専用の正規化された整数（例: 1/256 dB 単位の i32）\*\*で計算すると規定すると、浮動小数の丸め差で victim が入れ替わる問題も同時に消える。これは実務上かなり効く。

### 7.4 Bank にサンプルレートと時間基準を持たせる

G-2 の対策。Manifest に追加する:

```
authoring_sample_rate u32
time_base 1=Samples@AuthoringRate 2=Rational(numerator, denominator)

```

そのうえで **authored time は Bank 内では有理数（秒）で保持し、Bank 公開時に Runtime レートへ一括変換する**方式を推す。ロードは制御スレッドなので変換コストは問題にならず、44.1k/48k の混在が原理的に消える。メディアのループ点だけは 60 §7 通りソース座標で保持する。

### 7.5 Mixer は「Runtime 所有・Bank は寄与するだけ」にする

S-6 の対策。Bus ツリーを Bank 世代に紐づけると、ホットリロードと DLC で必ず破綻する。

```
Runtime が単一の Bus グラフを所有
Bank マウント時に MixerTable の Bus を ResourceId でマージ（同一 ResourceId は「既存 Bus の定義提供者」として扱う）
Bus プロパティは 63 のリゾルバ順（mount_priority → mount_serial）で解決
Bus 自体は Bank 世代のリタイア対象外（参照カウントで生存）

```

こうすれば「旧世代ボイスが旧 Bus を通る」問題自体が消え、DLC による Mixer 差し替えも自然に説明できる。

### 7.6 `.aur` にアクションと重みの構文を追加する

54 に最低限これだけは足す。既存の文法スタイルと衝突しない形:

```
random {
    avoid_last 2;
    play SFX::Grass01 weight 2.0;
    play SFX::Grass02 weight 1.0;
}

event Fire {
    root layer {
        play SFX::Transient;
        play SFX::Mech { gain -6db; }
    };
    on start {
        snapshot apply Mixer::CombatDuck weight 1.0 fade 50ms;
        callback "muzzle_flash";
    }
    on stop {
        snapshot release Mixer::CombatDuck fade 300ms;
    }
}

attenuation CharacterNear {
    min_distance 1m;
    max_distance 30m;
    curve [ [1.0, 0db], [10.0, -12db], [30.0, -60db] ];
    interpolation Linear;
}

```

ポイント:

- `ref_expr` に `[ property_block ]` を許可する（これが無いとレイヤーごとの音量すら書けない）
- `playable_entry` に `weight` 修飾を許可
- `on <trigger> { action_stmt* }` を declaration レベルに導入し、45 §16 の12オペコードを1対1で対応させる
- `attenuation` を declaration に追加し、`m`（メートル）単位を `unit_number` に追加

### 7.7 CBOR プロファイルを厳格化する

D-3 の対策。`exports` と `LocalizationTable.entries` を**マップから配列に変更**する。

```
exports: array of [name text, resource_id bytes16]  ← name の UTF-8 バイト列辞書順でソート
entries: array of [key bytes16, value bytes16]      ← key バイト列辞書順でソート

```

これで「map keys are unsigned integers」を例外なしに維持でき、決定論的ライタが素直に書ける。あわせて Zstd は「レベル固定 + 辞書なし + 参照実装バージョンを Manifest に記録」を MUST にする。

### 7.8 informative 資料を物理的に分離する

70ファイル中、正本は 30ファイル。`00–37` は「候補」「案」「有力」「将来」を大量に含み（56 が170件を検出）、AI や新規参画者が読むと確実に混乱する。

```
spec/normative/   38–55, 58–65
spec/informative/ 00–37, 56, 57, 66

```

とディレクトリを分け、informative 側の全ファイル冒頭に `Status: INFORMATIVE — superseded by normative set` を機械挿入する。将来 AI にこの仕様を読ませて実装させるなら、この分離の有無で結果がかなり変わる。

---

## 8. 着手順の提案

**Phase 0（仕様の穴埋め、コード着手前）**

1. PropertyTable スキーマ + Core Property レジストリ表（B-1, B-2）
2. AttenuationTable（B-3）
3. Callback レコード ABI + 登録 API（B-4）
4. required\_features レジストリ（B-5）
5. PluginManifest.parameters スキーマ（B-7）
6. BankIndex の用語分離（S-1）
7. audibility の完全規定（D-1）
8. サンプルレート/時間基準（G-2）

この8点が埋まらないうちにランタイムを書き始めると、必ず後戻りする。

**Phase 1（縦に薄く貫く）**

`.aur`（audio + event + folder + gain/priority のみ）→ IR → `.abank` 書き出し → メモリロード → `render()` で PCM が出る、までを最小構成で通す。ここで 39/46/59 のバイトレイアウトを実物で検証する。

**Phase 2**

Random（64 の RNG をリファレンスベクタ付きで）→ Switch/Sequence/Layer → Voice limit/Virtualization（44）→ Category/Snapshot（50）。

**Phase 3**

Mixer/Bus（60）→ Builtin DSP 5種 → WASM ABI（48）→ ストリーミング（49）。

**Phase 4**

Semantic Edit / Studio（61）、パッチ・DLC（63）、ローカライズ。

**横断**

65 の14シナリオを最初から統合テストのスケルトンとして置き、Phase が進むごとに `#[ignore]` を外していく運用にすると、55 のリリースゲートがそのまま CI になる。

---

## 9. 補足: よくできていると思った点

批判ばかりでは公平でないので。

- **63 のリゾルバスナップショット**は、パッチ適用中の再生インスタンスという最も厄介な問題に対して非常に素直な答えになっている。`event_play` と `event_play_resolved` を分けた判断（63 §10）も的確。
- **46 §2.1 の Index SHA-256**（ヘッダ+TOC のみをハッシュし、ペイロードは個別 SHA で初回フェッチ時に検証）は、HTTP Range ストリーミングと完全性検証を両立させる正しい設計。
- **64 の RNG** は seed 導出・ノード分離・modulo bias 回避・ShuffleBag の履歴衝突処理まで書かれており、そのまま実装できる数少ない章。
- **41 §8 の同一サンプル順序**（NoteOff → Control → State → Stop → NoteOn → Callback）は、State/Switch が同時刻の Play より先に効くという実用上重要な性質を正しく定めている。
- **42 の世代モデル**（インスタンスを移行させない）は、ホットリロード仕様として現実的な割り切り。
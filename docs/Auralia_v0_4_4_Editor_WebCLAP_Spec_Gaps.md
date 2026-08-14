# Auralia v0.4.4 Editor / WebCLAP 暫定仕様と未確定点

この文書は `Auralia Specification v0.4.3 Review Integrated` と
`Auralia_v0_4_4_Project_Editor_Bank_Update.md` に未定義または曖昧な事項について、
v0.4.4 実装で採用する暫定仕様を記録する。暫定仕様には `auralia.editor-automation/v1`、
`auralia.webclap/v1`、`auralia.bank-authoring/v1` のバージョンを付け、将来の正式仕様で
置換する際は読み込み時の migration と明示的な診断を提供する。

## 回答反映状況（2026-08-12）

`Auralia_v0_4_4_Editor_WebCLAP_暫定仕様への回答.md` を採用した。規範値は
[WebClap1 ABI](WebClap1_Wasm32_ABI_Appendix.md)、
[plugin.json schema](schemas/webclap-plugin-v1.schema.json)、
[AEM1](AEM1_Wire_Spec.md)、[Automation API](editor-automation-openapi.yaml) に分離した。
保持する代表3 fixtureはglobal exportを用いるため `WebClapLegacy0` と明示し、canonical
`clap_entry() -> i32` の `WebClap1` とはBank metadata上でも区別する。

## 1. WebCLAP bundle schema

### 不明点

WebCLAP の manifest、UI bridge、CLAP ABI の組み合わせに Auralia 側の規範的な
bundle schema がない。特に archive のルート、複数 plugin、最大サイズ、symlink、
WASM export、UI entry point の扱いが未定義である。

### v1 暫定仕様

- bundle は `.wclap` directory または単一ルートを持つ `.wclap.tar.gz` とする。
- ルート直下に UTF-8 の `plugin.json` と `module.wasm` を必須とする。
- `manifest_version` は `1`、`id` は小文字規則に適合してbundle間で一意、`license`、
  `abi`、`plugin_kind`、`entry` を必須とする。
- pathは`/`、Unicode NFCへ正規化する。traversal、絶対/drive path、control文字、
  symlink/hardlink、case-only衝突、末尾dot/space、Windows device名を拒否する。
- 展開後上限は 64 MiB、単一 file は 32 MiB、file 数は 2048 とする。
- `has_ui=true` の場合は `ui.entry/width/height/resizable` を必須とする。UI asset は
  Editor 専用であり Bank へ格納しない。
- `module.wasm` はhost importを持たず、`memory`と関数`clap_entry() -> i32`を必須とする。
- normalized manifest に全file SHA-256、bundle SHA-256、正確なABI discriminatorを保存する。

互換方針: 未知の追加 field は保持して警告しない。既知 field の型違いと将来の
`manifest_version` は hard error とする。複数 plugin entry の選択が必要になった場合は
`plugin Name "bundle.wclap#plugin-id"` へ拡張する。

## 2. WebCLAP runtime ABI adaptation

### 不明点

CLAP C ABI を WASM32 linear memory 上で呼び出す正式な WebCLAP ABI、host callback、
threading、state stream、GUI extension の規範が Auralia 仕様にない。

### v1 暫定仕様

- `clap_entry`、plugin factory、audio/note ports、params、state、latency の標準 CLAP
  extension を解決する。未使用 host extension は null を返す。
- time は block-relative sample offset へ変換し、同一 offset は note-off、parameter、
  note-on の安定順にする。
- activate 後の process path では host 側 heap allocation、memory growth、filesystem、
  network、clock、random を許可しない。
- instance ごとに fuel、memory 上限、finite output、parameter range を検査する。
  trap または非有限出力時は effect を bypass、instrument/generator を silence し、
  reset 成功まで fault 状態を維持する。
- state は Editor/Bank metadata 上では opaque bytes として扱い、最大 4 MiB とする。

互換方針: ABI discriminator を Bank に保存し、既存 manifest の discriminator 欠落は
`AuraliaV1` とみなす。WebCLAP ABI 変更時は `WebClap2` を追加し v1 decoder を残す。

## 3. WebCLAP UI bridge と security

### 不明点

parameter message の encoding、origin、lifetime、resource access の正式仕様がない。

### v1 暫定仕様

- plugin UI は Editor API と異なるランダム loopback origin の sandbox iframe
  (`allow-scripts` のみ) で表示する。
- CSP は `default-src 'none'`、bundle 内 script/style/image/font のみを許可する。
  外部 URL、navigation、download、popup、filesystem、clipboard を許可しない。
- bridge は source window と正確な origin の両方を検証する。
- bundle 既存互換として CBOR の `"ready"`、`{params:{id:value}}`、
  `{set:[id,value]}` を受け付ける。Auralia native message は
  `{version:1,type,payload}` に正規化する。
- UI 変更は semantic transaction を経由し、preview instance と authoring value を
  同じ revision で更新する。

## 4. Authoring grammar と Bank partition

### 不明点

規範 grammar は `plugin` と `bank` を top-level declaration として列挙するが、production
rule と export/default/reachability を定義していない。

### v1 暫定仕様

```auralia
plugin SimpleSynth "plugins/z-audio-simple-synth.wclap";

instrument Lead {
    processor SimpleSynth;
}

bank Main {
    default Main.Play;
    export Main.Play;
    export Lead;
}
```

- plugin path は `Auralia.toml` の `[plugins].roots` 内に解決されなければならない。
- `[plugins] roots = { local = "plugins" }` と `@local/path.wclap` をcanonical形とする。
- `bank` は名前付き root setで、`default` は最大1個かつ同じBankの`export`にも必須。
  Eventまたは直接play可能なPlayableをentryにできる。
- event/node、media、mixer bus、plugin、MIDI、music table の依存 closure のみを埋める。
- bank 宣言がないprojectはimplicit `default` bankを生成し、出力名を`default.abank`とする。
- `cargo auralia build --bank <name>` は1 bank、指定なしは全 bank を build する。

互換方針: grammar version を compiler metadata に記録する。正式文法と衝突した場合は
`auralia migrate` が機械変換できる範囲を変換し、曖昧なものは source span 付きで停止する。

## 5. MIDI persistence

### 不明点

UI 操作の必須範囲は規定されているが、note/CC/pitch bend/sustain の source syntax と
`ImportedEventStream` wire payload が未定義である。

### v1 暫定仕様

- Editor Host の canonical model は tick base (PPQ=960)、half-open `[start,end)`、
  channel 0..15、note/velocity 0..127、CC 0..127、pitch bend -8192..8191 とする。
- sourceは`.aem.json` sidecarへ固定し、`.aur`から`midi Name "@source/file.aem.json"`で参照する。同一 tick は
  note-off、CC/pitch、note-on、ResourceId の順にする。
- Bank の `ImportedEventStream` は32-byte `AEM1` header + 40-byte little-endian event record
  とする。正式 ASD schema 採用時は resource type を変えず payload version で分岐する。
- quantize/transpose は preview を生成してから同一 semantic transaction で commit する。

## 6. Waveform editing

破壊的 PCM 編集の undo、source control、cook cache semantics が未定義である。v0.4.4 は
非破壊の source replacement、trim/loop metadata、fade metadata のみを実装する。
切断・normalize・sample 単位描画は無効表示とし、元 asset を書き換えない。

## 7. Editor automation protocol

### v1 暫定仕様

- `--automation` のときのみ 256-bit random bearer token を生成し、project 内
  `.auralia/session/automation.json` に URL、PID、発行/失効時刻と共に保存する。
- server は random loopback port のみに bindする。起動URLのtokenはfragmentからmemoryへ移すが、
  session fileのURLはtokenを含めない。tokenは256-bit base64url、時刻はISO-8601とする。
  browser bootstrap 後に memory へ移して address bar/history から除去する。
- WebSocket tokenはqueryへ置かず、最初の認証messageで送る。mutationはBearer token、
  `command_id`、`expected_revision`を必須とし、同一id/hashは以前の結果、異なるhashは
  `COMMAND_ID_REUSE`を返す。revision競合はstructured 409で再同期する。
- 任意 shell、任意 filesystem path、外部 network interface を公開しない。
- session file は process 終了時に削除し、異常終了後は PID/expiry 検査で無効化する。

## 8. P4 preflight

P4 workspace mapping と changelist policy は project ごとに異なる。v0.4.4 は `p4` が PATH
にある場合のみ `p4 fstat` と `p4 edit` を用い、transaction preview に全対象 Work Unit と
結果を表示する。P4 がない場合は通常の read-only/writeability 検査へ fallback する。
自動 submit、revert、resolve は行わない。

## 9. Studio FUTURE 項目

Rooms/Portals、geometry propagation、破壊的 waveform editor、完全な DAW automation lane、
内蔵 AI provider/API、MCP server は v0.4.4 の実行対象外である。UI には無効状態、理由、
参照仕様を表示する。AI panel は外部 VS Code/Codex workflow と将来の MCP 接続点のみを示し、
Editor automation token/API とは権限も transport も共有しない。

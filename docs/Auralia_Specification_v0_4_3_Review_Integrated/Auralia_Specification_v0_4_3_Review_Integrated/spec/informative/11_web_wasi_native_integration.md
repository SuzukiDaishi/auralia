# 11. Web / WASI / Native Integration

> **Status: INFORMATIVE — superseded by v0.4.3 normative set on conflict.**


## 1. 共通原則

全環境で:

```text
load bank
send command
render(frames)
```

を維持する。

---

## 2. Web

推奨構成:

```text
Main JS Thread
   │ commands
   ▼
Shared Command Queue
   │
AudioWorklet
   │
Runtime WASM
   │
Bank
   │
render(128)
   ▼
Web Audio Output
```

### Web API例

```js
const runtime = await AudioRuntime.create({
  sampleRate: audioContext.sampleRate
});

const bank = await runtime.loadBank(
  await fetch("battle.abank")
);

bank.playDefault();
```

AudioWorklet process内:

```js
process(inputs, outputs) {
    runtime.render(outputs[0], 128);
    return true;
}
```

実際にはJS callback内部で重い処理をせず、WASMへ即delegate。

---

## 3. WASI

WASIではAudio Deviceを前提にしない。

用途:

- offline renderer
- CI
- test
- server-side audio generation
- asset validation

```bash
audio-render battle.abank \
  --entry Main \
  --duration 30 \
  --out battle.wav
```

---

## 4. Windows

Adapter:

```text
WASAPI callback
  ↓
runtime.render(N)
```

---

## 5. macOS/iOS

```text
CoreAudio / AudioUnit callback
  ↓
runtime.render(N)
```

---

## 6. Linux

ALSA/PipeWire/JACK等のadapterからRuntimeを呼ぶ。

Coreは依存しない。

---

## 7. Android

AAudio/Oboe adapter。

---

## 8. Unity

選択肢:

### Unity Audio ThreadにMaster Outputとして挿入

```text
Unity audio callback
  ↓
runtime.render()
```

### Native PluginでOutput

GameObject/Component APIはthin wrapper。

---

## 9. Unreal

候補:

- USynthComponent
- Audio Mixer source/submix plugin
- custom audio device integration

最初はUSynth/Submix bridgeのような薄いadapterから始める。

---

## 10. Sample Rate

RuntimeをHost sample rateで動かすことを基本とする。

Media sample rateが異なる場合はRuntime内resample。

Bank fixed 48kHz強制はしないが、profileで推奨値を設定可能。

---

## 11. Block Size

Runtimeはfixed internal blockまたはvariable frame countを選べる。

Canonical public APIはvariable `frame_count`。

内部DSP Graphはsub-blocking可能。

---

## 12. Threading

Platform AdapterがAudio Threadを所有する。

Runtime側で勝手にAudio Threadを作らない。

Streaming decode workerなどの補助ThreadはRuntime service層で管理可能。
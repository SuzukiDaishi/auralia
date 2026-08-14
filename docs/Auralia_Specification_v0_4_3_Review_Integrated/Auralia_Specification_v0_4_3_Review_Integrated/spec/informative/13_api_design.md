# 13. Public API Design

> **Status: INFORMATIVE — superseded by v0.4.3 normative set on conflict.**


> **Informative. v0.4.2 normative behavior is defined by documents 38–65; use those on conflict.**


## 1. 最下層はC ABI

理由:

- Rust
- C++
- C#
- Swift
- Kotlin/JNI
- JS/WASM
- Unity
- Unreal

すべてからbindingしやすい。

---

## 2. Runtime Lifecycle

```c
AudioRuntime* audio_runtime_create(const AudioRuntimeConfig*);
void audio_runtime_destroy(AudioRuntime*);
```

Config:

```c
struct AudioRuntimeConfig {
    uint32_t sample_rate;
    AudioChannelLayout layout;
    uint32_t max_block_frames;

    uint32_t max_logical_voices;
    uint32_t max_physical_voices;
};
```

---

## 3. Bank

```c
AudioBankHandle audio_bank_load_memory(
    AudioRuntime*,
    const void* data,
    size_t size
);

void audio_bank_unload(AudioRuntime*, AudioBankHandle);
```

Streaming source abstractionは別API。

---

## 4. Play

```c
AudioInstanceHandle audio_bank_play_default(
    AudioRuntime*,
    AudioBankHandle
);

AudioInstanceHandle audio_bank_play_event(
    AudioRuntime*,
    AudioBankHandle,
    AudioObjectId event_id
);
```

---

## 5. Control

```c
audio_stop(instance, fade_ms);
audio_pause(instance);
audio_resume(instance);
audio_seek(instance, seconds);
```

---

## 6. Parameter

```c
audio_set_parameter(
    runtime,
    target,
    parameter_id,
    float value
);
```

sample accurate:

```c
audio_set_parameter_at(
    runtime,
    target,
    parameter_id,
    value,
    sample_time
);
```

---

## 7. Render

```c
AudioResult audio_render(
    AudioRuntime*,
    uint32_t frames,
    AudioBufferView output
);
```

Master Bus resultを返す。

---

## 8. Rust API

```rust
let mut runtime = AudioRuntime::new(config)?;

let bank = runtime.load_bank(bytes)?;

let instance = bank.play_default()?;

runtime.set_parameter(instance, params::INTENSITY, 0.8);

runtime.render(&mut buffer)?;
```

---

## 9. C++ API

```cpp
AudioRuntime runtime(config);
auto bank = runtime.loadBank(data);

auto h = bank.playDefault();
h.setParameter(Params::Intensity, 0.8f);
```

---

## 10. JS API

JSはWeb Adapter。

```js
const runtime = await AudioRuntime.create();

const bank = await runtime.loadBank(
    await fetch("music.abank")
);

const instance = await bank.play();

instance.setParameter("Intensity", 0.8);
```

文字列はJS wrapper内でID resolveし、Audio threadへはIDを送る。

---

## 11. Object Model

Game Object:

```text
id
transform
velocity
parameters
switches
listeners
```

API:

```c
audio_object_create
audio_object_set_transform
audio_post_event(event, object)
```

v0.1で3D spatializationを後回しにしてもObject modelは先に入れておく。

---

## 12. Generated API

Build時にtyped constantsを生成可能。

Rust:

```rust
events::RIFLE_FIRE
params::SPEED
buses::SFX_WEAPON
```

C++:

```cpp
Events::RifleFire
Params::Speed
```

文字列 typoをなくす。
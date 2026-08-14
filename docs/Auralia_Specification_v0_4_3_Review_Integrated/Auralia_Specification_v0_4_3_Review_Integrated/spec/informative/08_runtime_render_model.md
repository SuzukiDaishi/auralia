# 08. Runtime and Render Model

> **Status: INFORMATIVE — superseded by v0.4.3 normative set on conflict.**


## 1. Canonical Runtime Model

最重要:

> **Runtimeはpull-basedである。**

```text
Host
  │
  │ render(N frames)
  ▼
Auralia Runtime
  │
  ├─ command consume
  ├─ event execution
  ├─ voice render
  ├─ synth
  ├─ DSP
  ├─ spatialization
  └─ bus mix
  │
  ▼
Master Bus
  │
  ▼
N Frames
```

---

## 2. RuntimeはAudio Deviceを知らない

Coreに含めない:

- WASAPI
- CoreAudio
- ALSA
- PulseAudio
- AAudio
- WebAudio
- Unity callback
- Unreal Audio Mixer

これらはPlatform Adapter。

---

## 3. Render API概念

```c
typedef struct AudioRenderContext {
    uint32_t frame_count;
    uint32_t sample_rate;
    uint64_t sample_position;
} AudioRenderContext;

AudioResult audio_runtime_render(
    AudioRuntime* runtime,
    const AudioRenderContext* ctx,
    AudioBufferView output
);
```

---

## 4. AudioBufferView

Planar推奨。

```c
typedef struct AudioBufferView {
    float** channels;
    uint32_t channel_count;
    uint32_t frame_count;
} AudioBufferView;
```

内部SIMD等でinterleavedが有利な箇所は変換可能。

---

## 5. Command APIとRender APIの分離

Game/UI Thread:

```text
play
stop
pause
resume
set_parameter
set_switch
set_state
seek
load_bank
unload_bank
```

Render Thread:

```text
render
```

Game ThreadがRuntime内部stateを直接変更しない。

---

## 6. Command Queue

SPSC/MPSC lock-free ring bufferを候補とする。

Command例:

```c
struct AudioCommand {
    uint64_t sample_time;
    uint32_t type;
    uint32_t target;
    Payload payload;
};
```

---

## 7. Sample Accurate Scheduling

すべてのCommandはsample timestampを持てる。

```text
play_at(sample_position)
set_parameter_at(sample_position)
stop_at(sample_position)
```

Music/MIDI/Timelineでは重要。

---

## 8. Realtime Thread禁止事項

Render callback内で禁止:

- heap allocation
- deallocation
- blocking mutex
- file I/O
- network
- logging with locks
- dynamic module loading
- page faultを誘発しやすい処理
- uncontrolled user callback

---

## 9. Preallocation

Runtime creation時:

```text
max logical voices
max physical voices
max DSP nodes
max events
max command queue
max active timelines
max wasm instances
```

を確保可能にする。

Dynamic growthはnon-RT threadで行う。

---

## 10. Voice Model

Logical VoiceとPhysical Voiceを分離。

### Logical

再生状態は存在するがDSP/decoderを必ずしも実行しない。

### Physical

実際にdecoder/DSP/mixされる。

Virtualization条件:

- low priority
- inaudible
- too far
- masked
- bus muted
- user policy

---

## 11. Voice Stealing

Score候補:

```text
priority
audibility
distance
age
category
estimated loudness
loop/non-loop
critical flag
```

---

## 12. Master Bus

通常 `render()` はMaster Bus outputを返す。

ただしdebug / DAW integration向けにStem outputを許可。

```text
render_master()
render_bus(bus_id)
render_stems([Music, SFX, Voice])
```

---

## 13. Output Format

Runtime creation:

```text
sample rate
channel layout
block size hint
speaker positions
```

Channel Layout:

- Mono
- Stereo
- 5.1
- 7.1
- 7.1.4
- Ambisonics
- custom speaker layout

---

## 14. Determinism

可能な限り:

- seeded random
- sample-based timeline
- deterministic event VM

を実現する。

DSP floating point差はplatform-dependentを許容するが、random event selectionはseed指定で再現可能にする。

---

## 15. Offline Render

Realtimeと同じ`render(frames)`をloopで呼ぶだけ。

```text
while samples_remaining:
    render(block)
    write file
```

Headless / CI / WASIに利用。

---

## v0.4 Addendum

Runtime render pipelineへ以下を正式追加する。

```text
Command Queue
 ↓
Action/Event VM
 ↓
Logical Voice Manager
 ↓
Limit / Priority / Virtualization
 ↓
Streaming / Decoder / Generator
 ↓
Spatial Backend
 ↓
Bus Mixer / Snapshot
 ↓
Master
```

詳細:
- `25_voice_polyphony_virtualization.md`
- `26_category_group_snapshot_ducking.md`
- `27_action_command_callback_model.md`
- `29_streaming_io_codec_pipeline.md`
- `30_spatial_audio_scene_model.md`

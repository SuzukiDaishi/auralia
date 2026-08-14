# 00. Auralia Architecture Overview

> **Status: INFORMATIVE — superseded by v0.4.3 normative set on conflict.**


## 1. 全体像

```text
                         AUTHORING
┌─────────────────────────────────────────────────────────────┐
│ Cargo Workspace                                             │
│                                                             │
│ Rust DSL      Media      MIDI      WASM/WebCLAP             │
│    │            │          │             │                  │
│    └────────────┴──────────┴─────────────┘                  │
│                         │                                   │
│                     Compiler                                │
│                         │                                   │
│                      Audio IR                               │
│                         │                                   │
│                      .aobj                                  │
│                         │                                   │
│                      Linker                                 │
└─────────────────────────┼───────────────────────────────────┘
                          │
                          ▼
                     Portable Bank
                       *.abank
                          │
       ┌──────────────────┼───────────────────┐
       ▼                  ▼                   ▼
      Web                WASI               Native
 AudioWorklet        Offline Renderer    Game / Engine
       │                  │                   │
       └──────────────────┼───────────────────┘
                          ▼
                  Portable Runtime Core
                          │
               Commands + render(frames)
                          │
                          ▼
                      Master Bus
                          │
                          ▼
                    Audio Frames
```

---

## 2. Authoring Domain

```text
Project
├─ Content Tree
│  ├─ Audio
│  ├─ MIDI
│  ├─ Synth
│  ├─ Timeline
│  ├─ Random
│  ├─ Sequence
│  ├─ Layer
│  └─ Switch
│
├─ Mixer Tree
│  ├─ Bus
│  ├─ Aux
│  ├─ Send
│  ├─ DSP
│  └─ Snapshot
│
├─ Control
│  ├─ Parameter
│  ├─ State
│  ├─ Switch
│  └─ Curve
│
└─ Deployment
   └─ Bank
```

---

## 3. Runtime

```text
Game / Host Thread
    │
    │ command
    ▼
Command Queue
    │
    ▼
Audio Render
├─ Event Runtime
├─ Timeline/MIDI
├─ Voice Manager
├─ Decoder
├─ Synth/WASM
├─ DSP
├─ Spatializer
└─ Mixer
    │
    ▼
Master Bus
    │
    ▼
Host buffer
```

---

## 4. 最重要な境界

### Authoring vs Runtime

Authoring DSLそのものを毎block解釈しない。
CompilerがRuntime用IRへ変換する。

### Runtime vs Platform

Runtimeはdevice APIを知らない。

### Bank vs Runtime

BankはProgram/Assets。
RuntimeはExecutor。

### Content vs Mixer

Contentはplayback semantics。
Mixerはsignal routing。

### Work Unit vs Bank

Work Unitはcollaboration。
Bankはdeployment。

### WASM vs WebCLAP

WASMはexecution format。
WebCLAPはplugin contract。

---

## 5. 「普通の音声ファイル感覚」

`.abank`はDefault Entry Pointを持つ。

そのため専用Playerは:

```text
open battle.abank
→ load runtime
→ play default entry
→ render()
```

だけで再生できる。

一方ゲームではnamed event/parameterを利用できる。

この二面性を製品の重要な特徴とする。
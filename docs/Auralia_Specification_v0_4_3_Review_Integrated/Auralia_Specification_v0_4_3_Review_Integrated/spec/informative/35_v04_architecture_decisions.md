# 35. v0.4 Architecture Decisions

> **Status: INFORMATIVE — superseded by v0.4.3 normative set on conflict.**


## ADR-004-01 Voice

VoiceをLogical / Physical / Virtualへ正式分離する。

## ADR-004-02 Limit

Content instance limitとPhysical voice budgetを別レイヤーとする。

## ADR-004-03 Category

CategoryはBusと別Domain。複数Category所属を許可する。

## ADR-004-04 Scope

Voice limit / Action / Category制御用のAudioScope概念を導入する。

## ADR-004-05 Snapshot

Snapshotは一時的Property Override Layerとして扱う。

## ADR-004-06 Ducking

Snapshot / rule-based ducking / DSP sidechainを分離する。

## ADR-004-07 Action

Playback/Control/Mix/Callbackを共通ActionとしてAudio IRへcompileする。

## ADR-004-08 External Source

External mediaをSource abstractionへ統合する。

## ADR-004-09 Streaming

OS I/OをRuntime Coreから分離しAsync I/O Providerを設ける。

## ADR-004-10 Blend

Continuous Parameter BlendをPlayableとして正式導入する。

## ADR-004-11 Scatter

ScatterをGeneratorとして実装しSpatial distributionを扱えるようにする。

## ADR-004-12 Spatial

Core spatial modelと高度Acoustic Scene providerを分離する。

## ADR-004-13 Localization

Language/Dialogueを独立Authoring/Deployment Domainとして追加する。

## ADR-004-14 Profiler

Runtime→IR→Node ID→SourceのtracingをAuralia固有の主要機能とする。

## ADR-004-15 Bank Patch

Bank overlay/mountによるDLC/Patchモデルを予約する。

## ADR-004-16 UI

Auralia Studioの主操作はTree → List → Dedicated Editor。Graphは必要領域のみ。

## ADR-004-17 MIDI

MIDIはEvent Stream inputの一形態とし、生成/加工WebCLAPと同列に扱う。

## ADR-004-18 Priority

0.4では新規独自機能よりProduction-ready middleware foundationを優先する。
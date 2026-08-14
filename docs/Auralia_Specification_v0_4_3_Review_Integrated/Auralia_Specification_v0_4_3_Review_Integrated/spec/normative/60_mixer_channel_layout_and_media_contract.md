# 60. Mixer, Channel Layout, Builtin DSP and Media Contract v1

**Status: NORMATIVE**

Core layouts: Mono `FC`; Stereo `FL FR`; 5.1 `FL FR FC LFE SL SR`; 7.1 `FL FR FC LFE SL SR BL BR`; 7.1.4 adds `TFL TFR TBL TBR`. Custom counts are FUTURE.

## Runtime-owned Mixer graph

Runtime owns one active Mixer graph per ProjectNamespace. Mounted Banks contribute Bus definitions by Bus ResourceId. Highest `(mount_priority,mount_serial)` provider wins conflicts. Voices store output Bus ResourceId, not generation-pinned BusIndex. Event content stays generation-pinned, but all voices route through current Mixer graph after block-boundary graph publication. One active Master is required.

Processing: sum voices/children → inserts → PreFader sends → fader → PostFader sends → parent. Routing graph is a DAG.

Solo/Mute/DSP Bypass are debug/session state, not persistent authored properties.

Plain-media conversion: Mono→Stereo `L=M,R=M`; Stereo→Mono `0.5*(L+R)`. Spatial constant-power center behavior is separate. No implicit surround upmix.

Core attenuation applies before spatial panning/HRTF; backend does not reapply distance gain.

Required codecs: PCM_F32, PCM_S16, Ogg Opus. Optional feature-gated PCM_S24/Vorbis/FLAC.

Builtin DSP: Gain, Biquad, Delay, Compressor, Limiter. Biquad parameter semantics follow RBJ Audio EQ Cookbook; per-channel independent state. Compressor/Limiter are channel-linked using max-absolute detector and shared gain reduction; no lookahead, zero algorithmic latency. Delay channels are independent with no cross-channel feedback.

Studio required meters: Sample Peak and 300 ms rectangular RMS per channel. Optional True Peak/LUFS must be labeled as such.

Default fader mapping is piecewise linear: 0–0.15 => -120..-60dB, 0.15–0.70 => -60..-12dB, 0.70–1 => -12..+24dB. UI shows authored base handle separately from effective runtime value when modifiers are active.

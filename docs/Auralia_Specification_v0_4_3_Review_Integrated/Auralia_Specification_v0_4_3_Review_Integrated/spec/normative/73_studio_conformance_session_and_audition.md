# 73. Studio Conformance, Session State and Audition

**Status: NORMATIVE for Studio**

Session-only state never enters `.aur`/`.abank`: solo, mute, bypass, Live Tuning, selected/pinned views, temporary filters and Audition listener. Default storage `.auralia/session/`, P4-ignored.

Studio owns a long-lived Preview Runtime.

Audition Context contains Parameter values, State/Switch, Snapshots, Category state, Listener transform/distance, AudioScope scenario and locale; contexts can be saved/shared.

Audition modes:
- Isolated: default, dedicated audition scope, bypass authored voice/category limits while retaining Mixer/DSP.
- Game-Accurate: all authored limits/categories apply.

Required playback UX: Space play/stop, pause, seek/scrub when seekable, loop toggle, A/B contexts/tuning, sequential audition of multi-selection.

Top bar shows active temporary SOLO/MUTED/BYPASS/LIVE TUNING state.

## Professional-tool ergonomics

Studio must provide a command palette and rebindable keyboard shortcuts. Property Matrix must support keyboard-only navigation, editing, Unset-to-inherit and Why inspection. High-DPI scaling and light/dark appearance are product requirements; UI locale may differ from source-language keywords.

Snapshot editor must display explicit modifier rows rather than hidden “captured state”, and provide a Snapshot Stack view ordered by runtime priority/activation showing stage-by-stage effective values.

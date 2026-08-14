# 77. Interactive Music and MIDI Authoring Scope v1

**Status: NORMATIVE for PRODUCTION_EXTENSION_V1**

MIDI editing scope: note add/delete/move/resize, velocity, channel, CC, pitch bend, sustain, quantize, transpose and loop range. Advanced score notation/groove/full DAW composition are FUTURE.

Interactive music extension defines Segment (Timeline + Entry/Exit cue + optional post-tail), SyncPoint (Immediate/NextBeat/NextBar/NextGrid/NamedCue), TransitionRule (from/to/condition/sync/fades/optional transition segment) and Stinger. Multiple matching rules resolve by explicit priority then source order.

Studio Music Transport View shows current Segment, pending target/sync, remaining beat/bar, Stingers and tempo/position.

Runtime lacking required interactive-music feature ID rejects the Bank.

## Extension authoring syntax

```auralia
music_graph BattleMusic {
    segment Explore timeline Content::Music::Explore;
    segment Combat  timeline Content::Music::Combat;

    transition Explore => Combat {
        sync NextBar;
        fade_out 250ms;
        fade_in 250ms;
        priority 10;
    }

    stinger Hit Content::Music::HitStinger { sync NextBeat; }
}
```

Compiler lowers this into ResourceType 25 `MusicTransitionTable` defined in 59. A Bank containing it MUST declare required feature 203.

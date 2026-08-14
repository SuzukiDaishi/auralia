# 69. Presentation Metadata and Player Contract v1

**Status: NORMATIVE**

Presentation metadata survives release stripping and is distinct from DebugSymbols.

PresentationTable entries: ResourceId, display_name, group_path, order, widget_hint (Auto/Slider/Knob/Toggle/Combo/ReadOnly), unit_text, skew (Linear/Log/Exp), tooltip, localized_names. Bank metadata: title, author, description, artwork Media ResourceId, optional duration hint.

Display rename changes Presentation metadata only; source symbol/ResourceId unchanged.

Reference SELF_PLAYABLE Player supports Open, Play/Pause/Stop, seek when seekable, position, loop toggle, volume, default-entry Parameters using widget hints, export selection and title/author/artwork. Duration may be unknown/infinite.

## Patchability presentation

Bank Inspector must expose whether an exported/referenceable item is Patchable (External ResourceId reference) or local-only, and show the dependency path explaining that status.

## Authoring source

Presentation entry defaults are compiled from `@display`, `@tooltip`, `@group`, `@order` attributes. Bank-level title/author/description/artwork are authored as `presentation.*` Bank properties. Presentation metadata is not DebugSymbols and is retained in release Banks when Presentation feature is enabled.

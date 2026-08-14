# 54. Auralia Language Core Grammar v0.4

**Status: NORMATIVE**

Each file begins with language + one physical Work Unit:

```auralia
auralia "0.4";
workunit WeaponSfx { domain Content; mount "SFX/Weapon"; }
```

Canonical absolute name is `<Domain>::<mount>::<folder>::<symbol>`, e.g. `Content::SFX::Weapon::Rifle::Fire`. Unqualified names are allowed only in the same logical namespace; other references MUST be absolute Domain-qualified.

Units: `db ms s hz khz % bpm samples m deg st`.

Top-level declarations include Folder, Audio, MIDI, Playable, Event, Parameter, State, SwitchDef, Mixer, Category, Snapshot, Timeline, Instrument, Generator, Attenuation, Localization, Plugin and Bank.

## Media

```ebnf
audio_decl = {attribute}, "audio", ident, string, [property_block], ";" ;
midi_decl  = {attribute}, "midi", ident, string, [property_block], ";" ;
```

Studio may maintain `@source_hash("sha256:...")` for move repair.

## Named Playable

```ebnf
playable_decl = {attribute}, "playable", ident, "{",
  {property_stmt}, "root", playable_expr, ";", "}" ;
```

## Playable expressions

```ebnf
playable_expr = inline_audio | ref_expr | random_expr | sequence_expr | layer_expr |
                switch_expr | blend_expr | timeline_ref | instrument_ref |
                generator_ref | scatter_expr | external_expr ;

ref_expr        = "play", qualified, [property_block] ;
timeline_ref    = "timeline", qualified, [property_block] ;
instrument_ref  = "instrument", qualified, [property_block] ;
generator_ref   = "generator", qualified, [property_block] ;
external_expr   = "external", qualified, [property_block] ;
```

## Random

```ebnf
random_expr = "random", "{", { property_stmt | weighted_entry }, "}" ;
weighted_entry = playable_expr, ["weight", number], ";" ;
```

Default weight=1.0. ShuffleBag treats weight only as zero/non-zero eligibility.

## Blend

```ebnf
blend_expr = "blend", qualified, "{",
  ["curve", ("Linear"|"EqualPower"), ";"],
  ["release", time_expr, ";"],
  {number, "=>", playable_expr, ";"}, "}" ;
```

## Scatter

```ebnf
scatter_expr = "scatter", "{", "source", playable_expr, ";", {property_stmt}, "}" ;
```

## Instrument / Generator

```ebnf
instrument_decl = {attribute}, "instrument", ident, "{", "processor", qualified, ";", {property_stmt}, "}" ;
generator_decl  = {attribute}, "generator", ident, "{", "processor", qualified, ";", {property_stmt}, "}" ;
```

## Event + Actions

```ebnf
event_decl = {attribute}, "event", ident, "{", {property_stmt}, "root", playable_expr, ";", {action_block}, "}" ;
action_block = "on", trigger_spec, "{", {action_stmt}, "}" ;
trigger_spec = "start" | "stop" | "finish" | "marker", string | "trigger", string ;
```

Action statements map 1:1 to IR: play, stop/fade, parameter set, ramp, state, switch, snapshot apply/release, callback, trigger.

## Timeline

Timeline tracks may contain audio/midi/play clips and exact-time actions. MIDI clip may specify `instrument <qualified>` routing.

## Attenuation

```ebnf
attenuation_decl = {attribute}, "attenuation", ident, "{",
  "min_distance", unit_number, ";",
  "max_distance", unit_number, ";",
  { attenuation_curve_decl | property_stmt }, "}" ;
attenuation_curve_decl = "curve", ident, "{", {unit_number, "=>", property_value, ";"}, "}" ;
```

Curve names and types are document 68.

## Localization

```ebnf
localization_decl = {attribute}, "localization", ident, "{",
  "locale", string, ";",
  {"entry", qualified, "=>", qualified, ";"},
  ["fallback", string, ";"], "}" ;
```

Dynamic sentence assembly is FUTURE.

## Display vs symbol rename

Declaration `ident` is source symbol. Human-facing display name is Presentation metadata and may change without rewriting references.

All writable project files MUST match `Auralia.toml project.language`. Mixed versions are migration/read-only only.

## Presentation attributes

Referenceable declarations may use normative attributes:

```auralia
@display("Rifle Fire")
@tooltip("Main rifle shot")
@group("Weapons/Rifle")
@order("10")
```

If `@display` is absent, Presentation display name defaults to source symbol. Studio Display Rename edits/creates `@display`; Rename Symbol edits the declaration identifier and references.

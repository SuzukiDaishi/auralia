# 75. Property Matrix, Work Unit Targeting and Bulk Edit Contract

**Status: NORMATIVE for Studio**

Direct spreadsheet edit writes **local overrides only to selected objects**. Studio MUST NOT silently promote to a parent and affect unselected descendants.

Separate explicit command `Promote to Common Folder Default…` shows common parent, selected count, extra unselected impact and redundant overrides before confirmation.

Numeric cell input: absolute value; `+=`, `-=`, `*=` where schema permits; `~` = UnsetProperty/inherit. Relative edit evaluates each row's current effective static base, then writes local value.

One gesture/paste/fill/multi-edit = one Semantic Transaction and one Undo.

Property Matrix must use virtualized rows and support at least 10,000 filterable items, sort/filter/column presets and tabular copy/paste.

New-object Work Unit target: project preferred mapping, then local last choice, then only writable contributor, otherwise prompt. Tree displays Work Unit/P4 badges. Multi-file checkout is shown before commit; no partial apply.

## Project-preferred write targets

Optional `Auralia.toml` mapping:

```toml
[studio.default_workunit]
"Content::SFX::Footstep" = "audio/footsteps.aur"
```

Longest matching logical path wins. Session-local last choice may override only when no project mapping exists.

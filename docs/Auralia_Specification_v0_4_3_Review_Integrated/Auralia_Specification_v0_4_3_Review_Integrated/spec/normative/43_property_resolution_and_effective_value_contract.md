# 43. Property Resolution and Effective Value Contract

**Status: NORMATIVE**

## Static precedence

For scopes allowed by the property schema:

```text
Built-in default
→ Project default
→ Folder defaults root→leaf
→ Object local override
→ Build/Profile override
```

Build/Profile is highest only when the property schema has `profile_override_allowed=true`; it is intended mainly for media/platform policy.

## Live Tuning base override

Studio Live Tuning is non-persistent and is inserted after static resolution but before ordinary runtime modifiers:

```text
static base
→ Live Tuning base override
→ Parameter binding
→ instance modifier
→ Category
→ Snapshot
→ Spatial attenuation
→ Bus processing
```

This previews an authored base edit while retaining Snapshot/Category behavior.

Only schema properties with `live_tunable=true` may be tuned.

## Control lookup

EventInstance override → attached AudioScope → parent scopes → global/root → definition default.

## Snapshot weighting

```text
AddDb        value += weight * delta_db
AddSemitone  value += weight * delta_st
Multiply     value *= lerp(1,multiplier,weight)
LerpTo       value  = lerp(value,target,weight)
OverrideBool applies when weight >= 0.5
OverrideEnum applies when weight >= 0.5
```

Instances compose by `(priority, activation_serial)` ascending.

## Spatial boundary

Core attenuation computes distance/cone gain once. Spatial backend receives already distance-attenuated audio and MUST NOT apply distance gain again.

## Introspection

Debug/Studio MUST be able to report: StaticBase, LiveTuning, Binding, Instance, Category, Snapshot, Spatial, Bus, Effective.

Studio cell states are `inherited`, `local`, `override`, `invalid`, `unresolved`.

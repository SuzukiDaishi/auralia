# 59. Structured Payload Encoding and Runtime Tables v1

**Status: NORMATIVE**

## ASD1

Deterministic CBOR profile: definite lengths, unsigned-integer map keys only, numeric key order, no duplicate keys, UTF-8 text, runtime scalar floats binary32, NaN/Inf forbidden. Semantically keyed text/ResourceId collections use sorted arrays, not non-integer-key maps.

## Manifest

Keys include Bank ResourceId, name, default entry, `exports array([name,ResourceId])` sorted by UTF-8 name bytes, required_features, dependencies, build target/profile, compiler id, project namespace, authoring_sample_rate, optional PresentationTable id, reproducible_bytes flag and encoder fingerprint.

Dependencies live only in Manifest. ResourceType 18 is legacy/reserved.

## PropertyTable

```text
1 property_sets array(PropertySet)
```

`property_sets[0]` MUST be empty. Every PropertySet is a strictly PropertyId-sorted array `[property_id u16, typed_value]`; every PropertySetIndex indexes this array.

Typed values: bool, i32, u32, f32, ResourceId bytes16, array(ResourceId), enum u32, TimeTick u64. Type must match document 67/schema JSON.

## EventTable

Events array: resource_id, root_node_index NodeIndex, category_indices CategoryIndex[], output_bus_index BusIndex, property_set_index PropertySetIndex, flags.

## Control Definition Table

ParameterTable stores Parameter/State/Switch records with semantic kind, value type, default, min/max, enum values and flags.

## Category / Snapshot

CategoryTable defines resource_id, default gain, priority offset, optional limit and policy. Snapshot modifiers target CoreProperty or PluginParameter.

## MixerTable

Buses array: resource_id, parent BusIndex, PropertySetIndex, DspGraphIndex, sends. Exactly one canonical Master exists in the active project mixer contribution set.

## TimelineTable

Canonical Timeline storage. Record: ResourceId, items, tempo segments, flags. Timeline item uses `start_ticks`, `duration_ticks`, track index, kind, payload, insertion serial. AudioIR Timeline node only stores TimelineIndex.

## MediaDescriptorTable

Includes source sample rate/layout/channels/decoded frames/source loop samples/SeekTable id/media class/residency/prefetch TimeTick/source content SHA-256.

## SeekTable

ASD1 `entries array([source_sample u64, media_payload_byte_offset u64])`, sorted ascending.

## PluginManifest

Parameters have:

```text
parameter_id u32
symbol_name
display_name
type F32|I32|Bool|Enum
default/min/max
enum_values
unit_text
flags AUTOMATABLE|SAMPLE_RAMP|READ_ONLY|HIDDEN
```

Sorted by parameter_id; unique. Event Parameter, BindingTable and Snapshot plugin target use the same ID space.

## AttenuationTable

Document 68.

## BindingTable

Binding record maps source control ResourceId to CoreProperty/PluginParameter target, interpolation, sorted curve points and Block/SampleRamp rate.

## LocalizationTable

`entries array([logical_resource_id, media_or_slot_resource_id])`, sorted by ResourceId. Locale captured at EventInstance creation.

## PresentationTable

Document 69.

## Legacy removals

StringTable and DependencyManifest are not emitted by Core v1 writers. Strings live in ASD1; dependencies live in Manifest.

## Derived ResourceDirectory

`ResourceIndex` does not require a serialized ResourceTable. Linker and loader deterministically construct the same derived directory from all referenceable records in structured tables, sorted by `(ObjectKind, ResourceId)`. Each entry stores ObjectKind, ResourceId and a typed locator (table kind + typed local index). AudioIR `resource_index` is validated against this derived directory.

## MusicTransitionTable

When required feature `INTERACTIVE_MUSIC_TRANSITIONS_V1` is present, ResourceType 25 stores ASD1:

```text
segments[] { resource_id, timeline_index, entry_cue/null, exit_cue/null, post_exit_tail_ticks }
transitions[] { from_segment/null, to_segment, condition/null, sync_kind, grid_division/null, named_cue/null, fade_out_ticks, fade_in_ticks, transition_segment/null, priority, source_order }
stingers[] { resource_id, playable_resource_id, sync_kind, grid_division/null, named_cue/null }
```

Records are ResourceId/source-order deterministic.

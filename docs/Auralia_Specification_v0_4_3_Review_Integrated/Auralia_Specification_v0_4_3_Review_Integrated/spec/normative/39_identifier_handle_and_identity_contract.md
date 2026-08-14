# 39. Identifier, Index and Handle Contract

**Status: NORMATIVE**

## Persistent identity

`ProjectNamespaceId` and `AuthoringId` are 128-bit UUIDs; new IDs use UUIDv7.

`ResourceId` is:

```text
SHA-256(
  "AURALIA_RESOURCE_V1"
  || ProjectNamespaceId[16]
  || u16_le(ObjectKind)
  || AuthoringId[16]
)[0..16]
```

Move/rename preserves AuthoringId/ResourceId.

## Typed local index spaces

The normative term `BankIndex` is removed. All are encoded `u32` but MUST be treated as distinct nominal types:

```text
ResourceIndex
NodeIndex
PropertySetIndex
BusIndex
CategoryIndex
TimelineIndex
DspGraphIndex
AttenuationIndex
BindingIndex
MediaDescriptorIndex
```

`0xFFFF_FFFF` is invalid for each type.

`ResourceIndex` indexes the Bank-local referenceable-resource array sorted by `(ObjectKind, ResourceId)`. Anonymous nodes have no ResourceIndex.

`NodeIndex` indexes AudioIR `nodes[]`, including anonymous nodes. Other typed indices index only their named table. Cross-Bank references use ResourceId, never a local index.

## RuntimeHandle

`u64`: low 32 slot, high 32 generation; zero invalid; generation increments on reuse and skips zero.

## Serials

Runtime-local monotonic `u64`: EventInstanceSerial, LogicalVoiceSerial, ActionInsertionSerial, SnapshotActivationSerial, MountSerial.
Random node activation serial is **EventInstance-local**, see 64.

## Source names vs display names

`.aur` references use readable symbolic qualified names. Compiler resolves them to AuthoringId/ResourceId.

Studio operations:
- **Display Rename** changes Presentation metadata only and does not rewrite references.
- **Rename Symbol** is an explicit multi-file refactor and rewrites symbolic references atomically.

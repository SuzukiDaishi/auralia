# 63. Standalone, Shared Dependencies, Locale Snapshot and Patch Resolution

**Status: NORMATIVE**

One Runtime mount set accepts one ProjectNamespaceId.

Resolver order: mount_priority descending, mount_serial descending.

At EventInstance creation capture a resolver snapshot containing eligible mounted generations, resolver order and locale string. Later mount/unmount/locale changes do not alter that instance.

`event_play(exact handle)` uses exact Bank context. `event_play_resolved(logical bank id)` uses highest matching mounted logical Bank.

Mixer exception: Event content remains generation-pinned, but output Bus ResourceId resolves through Runtime-owned current Mixer graph (60).

SELF_PLAYABLE reachable default closure contains **no ExternalSource node**, no required external Bank/plugin and defaults for required controls.

Patchable cross-Bank content must compile as External ResourceId Reference; local NodeIndex edges are not individually overlaid. Studio exposes Patchable/Not Patchable.

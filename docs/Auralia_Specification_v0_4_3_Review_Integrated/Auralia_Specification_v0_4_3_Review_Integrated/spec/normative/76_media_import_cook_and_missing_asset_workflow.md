# 76. Media Import, Cook and Missing-Asset Workflow

**Status: NORMATIVE for Studio**

Drag/drop import preview shows source path, proposed symbol, source format/rate/channels, destination Work Unit and duplicate-content status. Numbered siblings may be offered as a Random group, never silently grouped.

File watcher may correlate missing old path + new matching `@source_hash` and offer atomic source-path repair.

Missing media: Preview may use silence only with explicit option and visible red unresolved badge; Production/release build is error.

Cook stages surfaced: Hashing, Decoding, Channel/Sample conversion, Encoding, Seek table, Packing, Validation. Cache-hit status is visible.

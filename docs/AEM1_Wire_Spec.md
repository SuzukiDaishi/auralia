# AEM1 MIDI Event Stream Wire Specification

Status: temporary normative payload v1 for Auralia v0.4.4. All integers are
little-endian. PPQ is exactly 960. Decoders reject unknown version, non-zero
reserved data, length mismatch and out-of-range events.

## Header (32 bytes)

| Offset | Size | Field |
|---:|---:|---|
| 0 | 4 | ASCII `AEM1` |
| 4 | 2 | version = 1 |
| 6 | 2 | header size = 32 |
| 8 | 4 | PPQ = 960 |
| 12 | 4 | record size = 40 |
| 16 | 8 | record count |
| 24 | 8 | reserved = 0 |

## Event record (40 bytes)

| Offset | Size | Field |
|---:|---:|---|
| 0 | 8 | tick `u64` |
| 8 | 2 | type `u16` |
| 10 | 1 | channel `u8` |
| 11 | 1 | flags; bit 0 means NoteId present |
| 12 | 4 | note/controller/id `u32` |
| 16 | 4 | value0 `i32` |
| 20 | 4 | value1 `i32` |
| 24 | 8 | insertion serial `u64` |
| 32 | 8 | NoteId `u64` |

Types are 1 NoteOn, 2 NoteOff, 3 CC, 4 PitchBend, 5 ChannelPressure,
6 PolyPressure, and 7 ProgramChange. Sustain is CC 64. Equal ticks sort as
NoteOff, CC/Pitch/pressure/program, NoteOn, then identity and insertion serial.

Authoring source is a UTF-8, BOM-free, two-space-indented `.aem.json` sidecar
with LF and a final newline. It uses schema `auralia.midi-source/v1`, fixed key
order, integer values, retained unknown fields and the same canonical event order.

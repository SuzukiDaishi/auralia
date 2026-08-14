//! Canonical v0.4.4 MIDI sidecar and AEM1 Bank payload support.

use crate::error::{AuraliaError, AuraliaResult};
use serde::{Deserialize, Serialize};
use serde_json::Value;
use std::collections::BTreeMap;

pub const MIDI_SOURCE_SCHEMA: &str = "auralia.midi-source/v1";
pub const MIDI_PPQ: u32 = 960;
pub const AEM1_HEADER_SIZE: usize = 32;
pub const AEM1_RECORD_SIZE: usize = 40;

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct MidiSource {
    pub schema: String,
    pub ppq: u32,
    pub events: Vec<MidiEvent>,
    #[serde(flatten)]
    pub extensions: BTreeMap<String, Value>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct MidiEvent {
    pub tick: u64,
    #[serde(rename = "type")]
    pub kind: MidiEventKind,
    pub channel: u8,
    #[serde(default)]
    pub flags: u8,
    #[serde(default)]
    pub id_or_note: u32,
    #[serde(default)]
    pub value0: i32,
    #[serde(default)]
    pub value1: i32,
    #[serde(default)]
    pub insertion_serial: u64,
    #[serde(default)]
    pub note_id: u64,
    #[serde(flatten)]
    pub extensions: BTreeMap<String, Value>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
#[repr(u16)]
pub enum MidiEventKind {
    NoteOn = 1,
    NoteOff = 2,
    Cc = 3,
    PitchBend = 4,
    ChannelPressure = 5,
    PolyPressure = 6,
    ProgramChange = 7,
}

impl MidiEventKind {
    fn from_wire(value: u16) -> AuraliaResult<Self> {
        match value {
            1 => Ok(Self::NoteOn),
            2 => Ok(Self::NoteOff),
            3 => Ok(Self::Cc),
            4 => Ok(Self::PitchBend),
            5 => Ok(Self::ChannelPressure),
            6 => Ok(Self::PolyPressure),
            7 => Ok(Self::ProgramChange),
            _ => Err(AuraliaError::InvalidBank(format!(
                "unknown AEM1 event type {value}"
            ))),
        }
    }

    fn order(self) -> u8 {
        match self {
            Self::NoteOff => 0,
            Self::Cc
            | Self::PitchBend
            | Self::ChannelPressure
            | Self::PolyPressure
            | Self::ProgramChange => 1,
            Self::NoteOn => 2,
        }
    }
}

impl MidiSource {
    /// Lower canonical PPQ events into the Runtime's block-local event ABI.
    /// The block range is half-open, so boundary events are delivered exactly
    /// once by the following block.
    pub fn events_for_sample_block(
        &self,
        block_start: u64,
        block_frames: u32,
        sample_rate: u32,
        tempo_bpm: f64,
    ) -> AuraliaResult<Vec<crate::wasm::WasmEvent>> {
        if block_frames == 0 || sample_rate == 0 || !tempo_bpm.is_finite() || tempo_bpm <= 0.0 {
            return Err(AuraliaError::InvalidArgument(
                "invalid MIDI Runtime scheduling domain".into(),
            ));
        }
        let block_end = block_start
            .checked_add(u64::from(block_frames))
            .ok_or_else(|| AuraliaError::InvalidArgument("MIDI block range overflow".into()))?;
        let samples_per_tick = f64::from(sample_rate) * 60.0 / (tempo_bpm * f64::from(MIDI_PPQ));
        let mut output = Vec::new();
        for event in &self.events {
            let sample = ((event.tick as f64) * samples_per_tick).round();
            if !(0.0..=(u64::MAX as f64)).contains(&sample) {
                return Err(AuraliaError::InvalidArgument(
                    "MIDI event sample position overflow".into(),
                ));
            }
            let sample = sample as u64;
            if sample < block_start || sample >= block_end {
                continue;
            }
            output.push(crate::wasm::WasmEvent {
                event_type: event.kind as u16,
                flags: u16::from(event.flags),
                sample_offset: u32::try_from(sample - block_start)
                    .expect("offset is bounded by block_frames"),
                note_or_target_id: u64::from(event.id_or_note),
                value0: match event.kind {
                    MidiEventKind::NoteOn | MidiEventKind::NoteOff | MidiEventKind::Cc => {
                        event.value0 as f32 / 127.0
                    }
                    _ => event.value0 as f32,
                },
                value1: event.value1 as f32,
                id: u32::from(event.channel),
            });
        }
        Ok(output)
    }

    pub fn validate_and_sort(&mut self) -> AuraliaResult<()> {
        if self.schema != MIDI_SOURCE_SCHEMA || self.ppq != MIDI_PPQ {
            return Err(AuraliaError::InvalidArgument(
                "MIDI sidecar must use auralia.midi-source/v1 at PPQ 960".into(),
            ));
        }
        for event in &mut self.events {
            event.flags = (event.flags & !1) | u8::from(event.note_id != 0);
            if event.channel > 15 {
                return Err(AuraliaError::InvalidArgument(
                    "MIDI channel must be 0..15".into(),
                ));
            }
            match event.kind {
                MidiEventKind::NoteOn | MidiEventKind::NoteOff => {
                    if event.id_or_note > 127 || !(0..=127).contains(&event.value0) {
                        return Err(AuraliaError::InvalidArgument(
                            "MIDI note and velocity must be 0..127".into(),
                        ));
                    }
                }
                MidiEventKind::Cc => {
                    if event.id_or_note > 127 || !(0..=127).contains(&event.value0) {
                        return Err(AuraliaError::InvalidArgument(
                            "MIDI CC number and value must be 0..127".into(),
                        ));
                    }
                }
                MidiEventKind::PitchBend if !(-8192..=8191).contains(&event.value0) => {
                    return Err(AuraliaError::InvalidArgument(
                        "MIDI pitch bend must be -8192..8191".into(),
                    ));
                }
                _ => {}
            }
        }
        self.events.sort_by_key(|event| {
            (
                event.tick,
                event.kind.order(),
                event.id_or_note,
                event.insertion_serial,
            )
        });
        Ok(())
    }

    pub fn canonical_json(&self) -> AuraliaResult<Vec<u8>> {
        let mut normalized = self.clone();
        normalized.validate_and_sort()?;
        let mut bytes = serde_json::to_vec_pretty(&normalized)?;
        bytes.push(b'\n');
        Ok(bytes)
    }

    pub fn encode_aem1(&self) -> AuraliaResult<Vec<u8>> {
        let mut normalized = self.clone();
        normalized.validate_and_sort()?;
        let count = u64::try_from(normalized.events.len())
            .map_err(|_| AuraliaError::InvalidArgument("too many MIDI events".into()))?;
        let capacity = AEM1_HEADER_SIZE
            .checked_add(normalized.events.len().saturating_mul(AEM1_RECORD_SIZE))
            .ok_or_else(|| AuraliaError::InvalidArgument("AEM1 size overflow".into()))?;
        let mut output = Vec::with_capacity(capacity);
        output.extend_from_slice(b"AEM1");
        output.extend_from_slice(&1_u16.to_le_bytes());
        output.extend_from_slice(&(AEM1_HEADER_SIZE as u16).to_le_bytes());
        output.extend_from_slice(&MIDI_PPQ.to_le_bytes());
        output.extend_from_slice(&(AEM1_RECORD_SIZE as u32).to_le_bytes());
        output.extend_from_slice(&count.to_le_bytes());
        output.extend_from_slice(&0_u64.to_le_bytes());
        for event in normalized.events {
            output.extend_from_slice(&event.tick.to_le_bytes());
            output.extend_from_slice(&(event.kind as u16).to_le_bytes());
            output.push(event.channel);
            output.push(event.flags | u8::from(event.note_id != 0));
            output.extend_from_slice(&event.id_or_note.to_le_bytes());
            output.extend_from_slice(&event.value0.to_le_bytes());
            output.extend_from_slice(&event.value1.to_le_bytes());
            output.extend_from_slice(&event.insertion_serial.to_le_bytes());
            output.extend_from_slice(&event.note_id.to_le_bytes());
        }
        Ok(output)
    }

    pub fn decode_aem1(bytes: &[u8]) -> AuraliaResult<Self> {
        if bytes.len() < AEM1_HEADER_SIZE || &bytes[..4] != b"AEM1" {
            return Err(AuraliaError::InvalidBank("invalid AEM1 header".into()));
        }
        let u16_at = |offset| u16::from_le_bytes(bytes[offset..offset + 2].try_into().unwrap());
        let u32_at = |offset| u32::from_le_bytes(bytes[offset..offset + 4].try_into().unwrap());
        let u64_at = |offset| u64::from_le_bytes(bytes[offset..offset + 8].try_into().unwrap());
        if u16_at(4) != 1
            || usize::from(u16_at(6)) != AEM1_HEADER_SIZE
            || u32_at(8) != MIDI_PPQ
            || u32_at(12) as usize != AEM1_RECORD_SIZE
            || u64_at(24) != 0
        {
            return Err(AuraliaError::InvalidBank(
                "unsupported AEM1 header fields".into(),
            ));
        }
        let count = usize::try_from(u64_at(16))
            .map_err(|_| AuraliaError::InvalidBank("AEM1 event count overflow".into()))?;
        if bytes.len() != AEM1_HEADER_SIZE + count.saturating_mul(AEM1_RECORD_SIZE) {
            return Err(AuraliaError::InvalidBank("AEM1 length mismatch".into()));
        }
        let mut events = Vec::with_capacity(count);
        for record in bytes[AEM1_HEADER_SIZE..].chunks_exact(AEM1_RECORD_SIZE) {
            events.push(MidiEvent {
                tick: u64::from_le_bytes(record[0..8].try_into().unwrap()),
                kind: MidiEventKind::from_wire(u16::from_le_bytes(
                    record[8..10].try_into().unwrap(),
                ))?,
                channel: record[10],
                flags: record[11],
                id_or_note: u32::from_le_bytes(record[12..16].try_into().unwrap()),
                value0: i32::from_le_bytes(record[16..20].try_into().unwrap()),
                value1: i32::from_le_bytes(record[20..24].try_into().unwrap()),
                insertion_serial: u64::from_le_bytes(record[24..32].try_into().unwrap()),
                note_id: u64::from_le_bytes(record[32..40].try_into().unwrap()),
                extensions: BTreeMap::new(),
            });
        }
        let mut source = Self {
            schema: MIDI_SOURCE_SCHEMA.into(),
            ppq: MIDI_PPQ,
            events,
            extensions: BTreeMap::new(),
        };
        source.validate_and_sort()?;
        Ok(source)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn aem1_40_byte_records_preserve_u64_note_ids_and_order() {
        let event = |kind, serial| MidiEvent {
            tick: 10,
            kind,
            channel: 0,
            flags: 0,
            id_or_note: 60,
            value0: 100,
            value1: 0,
            insertion_serial: serial,
            note_id: u64::MAX - serial,
            extensions: BTreeMap::new(),
        };
        let source = MidiSource {
            schema: MIDI_SOURCE_SCHEMA.into(),
            ppq: MIDI_PPQ,
            events: vec![
                event(MidiEventKind::NoteOn, 2),
                event(MidiEventKind::NoteOff, 1),
            ],
            extensions: BTreeMap::new(),
        };
        let encoded = source.encode_aem1().unwrap();
        assert_eq!(encoded.len(), AEM1_HEADER_SIZE + AEM1_RECORD_SIZE * 2);
        let decoded = MidiSource::decode_aem1(&encoded).unwrap();
        assert_eq!(decoded.events[0].kind, MidiEventKind::NoteOff);
        assert_eq!(decoded.events[1].note_id, u64::MAX - 2);
        assert_eq!(source.canonical_json().unwrap().last(), Some(&b'\n'));
    }

    #[test]
    fn runtime_blocks_use_half_open_sample_offsets() {
        let source = MidiSource {
            schema: MIDI_SOURCE_SCHEMA.into(),
            ppq: MIDI_PPQ,
            events: vec![
                MidiEvent {
                    tick: 1,
                    kind: MidiEventKind::NoteOn,
                    channel: 2,
                    flags: 0,
                    id_or_note: 60,
                    value0: 127,
                    value1: 0,
                    insertion_serial: 1,
                    note_id: 7,
                    extensions: BTreeMap::new(),
                },
                MidiEvent {
                    tick: 2,
                    kind: MidiEventKind::NoteOff,
                    channel: 2,
                    flags: 0,
                    id_or_note: 60,
                    value0: 0,
                    value1: 0,
                    insertion_serial: 2,
                    note_id: 7,
                    extensions: BTreeMap::new(),
                },
            ],
            extensions: BTreeMap::new(),
        };
        // 48kHz / 120 BPM / PPQ960 = 25 samples per tick.
        let first = source
            .events_for_sample_block(20, 30, 48_000, 120.0)
            .unwrap();
        assert_eq!(first.len(), 1);
        assert_eq!(first[0].sample_offset, 5);
        assert_eq!(first[0].id, 2);
        assert_eq!(first[0].value0, 1.0);
        let second = source
            .events_for_sample_block(50, 30, 48_000, 120.0)
            .unwrap();
        assert_eq!(second.len(), 1, "block-end event is delivered once");
        assert_eq!(second[0].sample_offset, 0);
        assert_eq!(second[0].event_type, MidiEventKind::NoteOff as u16);
    }
}

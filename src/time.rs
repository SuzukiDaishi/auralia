use crate::error::{AuraliaError, AuraliaResult};
use serde::{Deserialize, Serialize};

pub const TICKS_PER_SECOND: u64 = 1_000_000_000;

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(transparent)]
pub struct TimeTick(pub u64);

impl TimeTick {
    pub fn from_millis(ms: u64) -> AuraliaResult<Self> {
        ms.checked_mul(1_000_000)
            .map(Self)
            .ok_or_else(|| AuraliaError::InvalidArgument("time overflow".into()))
    }
    pub fn from_authoring_samples(samples: u64, authoring_rate: u32) -> AuraliaResult<Self> {
        if authoring_rate == 0 {
            return Err(AuraliaError::InvalidArgument(
                "authoring sample rate is zero".into(),
            ));
        }
        let numerator = (samples as u128) * (TICKS_PER_SECOND as u128);
        Ok(Self(round_half_up_u128(numerator, authoring_rate as u128)?))
    }
    pub fn to_runtime_samples(self, runtime_rate: u32) -> AuraliaResult<u64> {
        if runtime_rate == 0 {
            return Err(AuraliaError::InvalidArgument(
                "runtime sample rate is zero".into(),
            ));
        }
        round_half_up_u128(
            (self.0 as u128) * runtime_rate as u128,
            TICKS_PER_SECOND as u128,
        )
    }
}

fn round_half_up_u128(numerator: u128, denominator: u128) -> AuraliaResult<u64> {
    let value = numerator
        .checked_add(denominator / 2)
        .ok_or_else(|| AuraliaError::InvalidArgument("time overflow".into()))?
        / denominator;
    u64::try_from(value).map_err(|_| AuraliaError::InvalidArgument("time overflow".into()))
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
pub enum EventClass {
    NoteOffVoiceRelease = 0,
    ParameterControl = 1,
    StateSwitch = 2,
    StopPause = 3,
    NoteOnPlay = 4,
    MarkerCallback = 5,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct EventOrderKey {
    pub sample_offset: u32,
    pub class: EventClass,
    pub source_node_index: u32,
    pub insertion_serial: u64,
}

impl Ord for EventOrderKey {
    fn cmp(&self, other: &Self) -> std::cmp::Ordering {
        (
            self.sample_offset,
            self.class,
            self.source_node_index,
            self.insertion_serial,
        )
            .cmp(&(
                other.sample_offset,
                other.class,
                other.source_node_index,
                other.insertion_serial,
            ))
    }
}
impl PartialOrd for EventOrderKey {
    fn partial_cmp(&self, other: &Self) -> Option<std::cmp::Ordering> {
        Some(self.cmp(other))
    }
}

use crate::{
    error::{AuraliaError, AuraliaResult},
    ids::ResourceId,
};
use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum Interpolation {
    Linear,
    Step,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct CurvePointQ8 {
    pub distance_mm: u32,
    pub value_q8: i32,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct CurveQ8 {
    pub interpolation: Interpolation,
    pub points: Vec<CurvePointQ8>,
}

impl CurveQ8 {
    pub fn validate(&self) -> AuraliaResult<()> {
        if self.points.is_empty() {
            return Err(AuraliaError::InvalidArgument(
                "attenuation curve is empty".into(),
            ));
        }
        if self
            .points
            .windows(2)
            .any(|w| w[0].distance_mm >= w[1].distance_mm)
        {
            return Err(AuraliaError::InvalidArgument(
                "curve distances must increase strictly".into(),
            ));
        }
        Ok(())
    }
    pub fn evaluate(&self, distance_mm: u32) -> i32 {
        if distance_mm <= self.points[0].distance_mm {
            return self.points[0].value_q8;
        }
        let last = *self.points.last().expect("validated nonempty");
        if distance_mm >= last.distance_mm {
            return last.value_q8;
        }
        let right = self.points.partition_point(|p| p.distance_mm < distance_mm);
        let a = self.points[right - 1];
        let b = self.points[right];
        if self.interpolation == Interpolation::Step {
            return a.value_q8;
        }
        let num = (distance_mm - a.distance_mm) as i64 * (b.value_q8 - a.value_q8) as i64;
        let den = (b.distance_mm - a.distance_mm) as i64;
        a.value_q8 + round_half_away_from_zero(num, den) as i32
    }
}

fn round_half_away_from_zero(num: i64, den: i64) -> i64 {
    if num >= 0 {
        (num + den / 2) / den
    } else {
        -((-num + den / 2) / den)
    }
}

#[derive(Debug, Clone, Copy, Serialize, Deserialize)]
pub struct Cone {
    pub inner_millideg: u32,
    pub outer_millideg: u32,
    pub outer_gain_q8: i32,
    pub outer_lpf_hz: f32,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct AttenuationRecord {
    pub resource_id: ResourceId,
    pub min_distance_mm: u32,
    pub max_distance_mm: u32,
    pub gain: CurveQ8,
    pub lpf_hz: Option<Vec<(u32, f32)>>,
    pub hpf_hz: Option<Vec<(u32, f32)>>,
    pub spread: Option<Vec<(u32, f32)>>,
    pub reverb_send_q8: Option<CurveQ8>,
    pub priority_offset: Option<Vec<(u32, i16)>>,
    pub cone: Option<Cone>,
}

impl AttenuationRecord {
    pub fn validate(&self) -> AuraliaResult<()> {
        if self.min_distance_mm > self.max_distance_mm {
            return Err(AuraliaError::InvalidArgument(
                "attenuation min > max".into(),
            ));
        }
        self.gain.validate()?;
        if let Some(c) = self.cone {
            if c.inner_millideg > c.outer_millideg
                || c.outer_millideg > 360_000
                || !c.outer_lpf_hz.is_finite()
            {
                return Err(AuraliaError::InvalidArgument("invalid cone".into()));
            }
        }
        Ok(())
    }
}

pub fn distance_mm(a: [f32; 3], b: [f32; 3]) -> u32 {
    let q = |v: f32| -> i64 { (v * 1000.0).round() as i64 };
    let dx = q(a[0]) - q(b[0]);
    let dy = q(a[1]) - q(b[1]);
    let dz = q(a[2]) - q(b[2]);
    isqrt((dx * dx + dy * dy + dz * dz) as u64).min(u32::MAX as u64) as u32
}

fn isqrt(n: u64) -> u64 {
    if n < 2 {
        return n;
    }
    let mut x = n;
    let mut y = (x + 1) / 2;
    while y < x {
        x = y;
        y = (x + n / x) / 2;
    }
    x
}

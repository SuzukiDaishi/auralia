//! Auralia Structured Data v1: deterministic CBOR subset.

use crate::error::{AuraliaError, AuraliaResult};
use std::collections::BTreeMap;

#[derive(Debug, Clone, PartialEq)]
pub enum Value {
    Null,
    Bool(bool),
    U64(u64),
    I64(i64),
    F32(f32),
    Bytes(Vec<u8>),
    Text(String),
    Array(Vec<Value>),
    Map(BTreeMap<u64, Value>),
}

impl Value {
    pub fn encode(&self) -> AuraliaResult<Vec<u8>> {
        let mut out = Vec::new();
        encode_value(self, &mut out)?;
        Ok(out)
    }
    pub fn decode(bytes: &[u8]) -> AuraliaResult<Self> {
        let mut cursor = 0;
        let value = decode_value(bytes, &mut cursor)?;
        if cursor != bytes.len() {
            return Err(AuraliaError::InvalidStructuredData("trailing bytes".into()));
        }
        Ok(value)
    }
    pub fn as_map(&self) -> AuraliaResult<&BTreeMap<u64, Value>> {
        if let Self::Map(v) = self {
            Ok(v)
        } else {
            Err(AuraliaError::InvalidStructuredData("expected map".into()))
        }
    }
    pub fn as_array(&self) -> AuraliaResult<&[Value]> {
        if let Self::Array(v) = self {
            Ok(v)
        } else {
            Err(AuraliaError::InvalidStructuredData("expected array".into()))
        }
    }
    pub fn as_u64(&self) -> AuraliaResult<u64> {
        if let Self::U64(v) = self {
            Ok(*v)
        } else {
            Err(AuraliaError::InvalidStructuredData("expected u64".into()))
        }
    }
    pub fn as_text(&self) -> AuraliaResult<&str> {
        if let Self::Text(v) = self {
            Ok(v)
        } else {
            Err(AuraliaError::InvalidStructuredData("expected text".into()))
        }
    }
    pub fn as_bytes16(&self) -> AuraliaResult<[u8; 16]> {
        if let Self::Bytes(v) = self {
            v.as_slice()
                .try_into()
                .map_err(|_| AuraliaError::InvalidStructuredData("expected bytes16".into()))
        } else {
            Err(AuraliaError::InvalidStructuredData("expected bytes".into()))
        }
    }
}

fn encode_value(value: &Value, out: &mut Vec<u8>) -> AuraliaResult<()> {
    match value {
        Value::Null => out.push(0xf6),
        Value::Bool(false) => out.push(0xf4),
        Value::Bool(true) => out.push(0xf5),
        Value::U64(v) => encode_head(0, *v, out),
        Value::I64(v) if *v >= 0 => encode_head(0, *v as u64, out),
        Value::I64(v) => encode_head(1, (-1i128 - *v as i128) as u64, out),
        Value::F32(v) => {
            if !v.is_finite() {
                return Err(AuraliaError::InvalidStructuredData(
                    "NaN/Inf forbidden".into(),
                ));
            }
            out.push(0xfa);
            out.extend_from_slice(&v.to_bits().to_be_bytes())
        }
        Value::Bytes(v) => {
            encode_head(2, v.len() as u64, out);
            out.extend_from_slice(v)
        }
        Value::Text(v) => {
            encode_head(3, v.len() as u64, out);
            out.extend_from_slice(v.as_bytes())
        }
        Value::Array(v) => {
            encode_head(4, v.len() as u64, out);
            for item in v {
                encode_value(item, out)?
            }
        }
        Value::Map(v) => {
            encode_head(5, v.len() as u64, out);
            for (key, value) in v {
                encode_head(0, *key, out);
                encode_value(value, out)?
            }
        }
    }
    Ok(())
}

fn encode_head(major: u8, value: u64, out: &mut Vec<u8>) {
    let prefix = major << 5;
    match value {
        0..=23 => out.push(prefix | value as u8),
        24..=0xff => {
            out.push(prefix | 24);
            out.push(value as u8)
        }
        0x100..=0xffff => {
            out.push(prefix | 25);
            out.extend_from_slice(&(value as u16).to_be_bytes())
        }
        0x1_0000..=0xffff_ffff => {
            out.push(prefix | 26);
            out.extend_from_slice(&(value as u32).to_be_bytes())
        }
        _ => {
            out.push(prefix | 27);
            out.extend_from_slice(&value.to_be_bytes())
        }
    }
}

fn decode_value(bytes: &[u8], cursor: &mut usize) -> AuraliaResult<Value> {
    let initial = *bytes
        .get(*cursor)
        .ok_or_else(|| AuraliaError::InvalidStructuredData("unexpected EOF".into()))?;
    *cursor += 1;
    let major = initial >> 5;
    let ai = initial & 31;
    match major {
        0 => Ok(Value::U64(decode_arg(bytes, cursor, ai)?)),
        1 => {
            let n = decode_arg(bytes, cursor, ai)?;
            let v = -1i128 - n as i128;
            Ok(Value::I64(i64::try_from(v).map_err(|_| {
                AuraliaError::InvalidStructuredData("negative integer overflow".into())
            })?))
        }
        2 => {
            let len = decode_arg(bytes, cursor, ai)? as usize;
            Ok(Value::Bytes(take(bytes, cursor, len)?.to_vec()))
        }
        3 => {
            let len = decode_arg(bytes, cursor, ai)? as usize;
            let raw = take(bytes, cursor, len)?;
            Ok(Value::Text(
                std::str::from_utf8(raw)
                    .map_err(|_| AuraliaError::InvalidStructuredData("invalid UTF-8".into()))?
                    .to_owned(),
            ))
        }
        4 => {
            let len = decode_arg(bytes, cursor, ai)? as usize;
            let mut out = Vec::with_capacity(len);
            for _ in 0..len {
                out.push(decode_value(bytes, cursor)?)
            }
            Ok(Value::Array(out))
        }
        5 => {
            let len = decode_arg(bytes, cursor, ai)? as usize;
            let mut out = BTreeMap::new();
            let mut last = None;
            for _ in 0..len {
                let key = match decode_value(bytes, cursor)? {
                    Value::U64(v) => v,
                    _ => {
                        return Err(AuraliaError::InvalidStructuredData(
                            "map key must be unsigned integer".into(),
                        ));
                    }
                };
                if last.is_some_and(|v| key <= v) {
                    return Err(AuraliaError::InvalidStructuredData(
                        "map keys duplicate or unsorted".into(),
                    ));
                }
                last = Some(key);
                out.insert(key, decode_value(bytes, cursor)?);
            }
            Ok(Value::Map(out))
        }
        7 => match ai {
            20 => Ok(Value::Bool(false)),
            21 => Ok(Value::Bool(true)),
            22 => Ok(Value::Null),
            26 => {
                let raw = take(bytes, cursor, 4)?;
                let value = f32::from_bits(u32::from_be_bytes(raw.try_into().expect("length")));
                if !value.is_finite() {
                    return Err(AuraliaError::InvalidStructuredData(
                        "NaN/Inf forbidden".into(),
                    ));
                }
                Ok(Value::F32(value))
            }
            25 | 27 => Err(AuraliaError::InvalidStructuredData(
                "ASD1 permits only binary32 floats".into(),
            )),
            _ => Err(AuraliaError::InvalidStructuredData(
                "unsupported simple value".into(),
            )),
        },
        _ => Err(AuraliaError::InvalidStructuredData(
            "tags/indefinite values are forbidden".into(),
        )),
    }
}

fn decode_arg(bytes: &[u8], cursor: &mut usize, ai: u8) -> AuraliaResult<u64> {
    let (value, min) = match ai {
        0..=23 => (ai as u64, 0),
        24 => (take(bytes, cursor, 1)?[0] as u64, 24),
        25 => (
            u16::from_be_bytes(take(bytes, cursor, 2)?.try_into().expect("length")) as u64,
            256,
        ),
        26 => (
            u32::from_be_bytes(take(bytes, cursor, 4)?.try_into().expect("length")) as u64,
            65536,
        ),
        27 => (
            u64::from_be_bytes(take(bytes, cursor, 8)?.try_into().expect("length")),
            4_294_967_296,
        ),
        _ => {
            return Err(AuraliaError::InvalidStructuredData(
                "indefinite/reserved additional info".into(),
            ));
        }
    };
    if ai >= 24 && value < min {
        return Err(AuraliaError::InvalidStructuredData(
            "non-minimal integer/length".into(),
        ));
    }
    Ok(value)
}
fn take<'a>(bytes: &'a [u8], cursor: &mut usize, len: usize) -> AuraliaResult<&'a [u8]> {
    let end = cursor
        .checked_add(len)
        .ok_or_else(|| AuraliaError::InvalidStructuredData("length overflow".into()))?;
    let slice = bytes
        .get(*cursor..end)
        .ok_or_else(|| AuraliaError::InvalidStructuredData("unexpected EOF".into()))?;
    *cursor = end;
    Ok(slice)
}

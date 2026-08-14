use crate::{
    asd1::Value,
    error::{AuraliaError, AuraliaResult},
};
use std::io::{Read, Write};
pub const CAPTURE_MAGIC: &[u8; 8] = b"AURCAP\0\0";
#[derive(Debug, Clone)]
pub struct CaptureRecord {
    pub record_type: u16,
    pub flags: u16,
    pub runtime_sample_time: u64,
    pub payload: Value,
}
pub struct CaptureWriter<W: Write> {
    writer: W,
}
impl<W: Write> CaptureWriter<W> {
    pub fn new(mut writer: W, project_namespace_hash64: u64) -> AuraliaResult<Self> {
        let mut h = [0u8; 32];
        h[..8].copy_from_slice(CAPTURE_MAGIC);
        h[8..10].copy_from_slice(&1u16.to_le_bytes());
        h[10..12].copy_from_slice(&0u16.to_le_bytes());
        h[12..16].copy_from_slice(&32u32.to_le_bytes());
        h[16..24].copy_from_slice(&project_namespace_hash64.to_le_bytes());
        writer.write_all(&h)?;
        Ok(Self { writer })
    }
    pub fn append(&mut self, record: &CaptureRecord) -> AuraliaResult<()> {
        let payload = record.payload.encode()?;
        let size = u32::try_from(16 + payload.len())
            .map_err(|_| AuraliaError::InvalidArgument("capture record too large".into()))?;
        self.writer.write_all(&size.to_le_bytes())?;
        self.writer.write_all(&record.record_type.to_le_bytes())?;
        self.writer.write_all(&record.flags.to_le_bytes())?;
        self.writer
            .write_all(&record.runtime_sample_time.to_le_bytes())?;
        self.writer.write_all(&payload)?;
        Ok(())
    }
    pub fn flush(&mut self) -> AuraliaResult<()> {
        self.writer.flush()?;
        Ok(())
    }
}
pub fn read_capture<R: Read>(mut reader: R) -> AuraliaResult<(u64, Vec<CaptureRecord>)> {
    let mut h = [0u8; 32];
    reader.read_exact(&mut h)?;
    if &h[..8] != CAPTURE_MAGIC
        || u16::from_le_bytes(h[8..10].try_into().expect("length")) != 1
        || u32::from_le_bytes(h[12..16].try_into().expect("length")) != 32
        || h[24..].iter().any(|b| *b != 0)
    {
        return Err(AuraliaError::InvalidArgument(
            "invalid .acapture header".into(),
        ));
    }
    let ns = u64::from_le_bytes(h[16..24].try_into().expect("length"));
    let mut records = Vec::new();
    loop {
        let mut size = [0u8; 4];
        match reader.read_exact(&mut size) {
            Ok(()) => {}
            Err(e) if e.kind() == std::io::ErrorKind::UnexpectedEof => break,
            Err(e) => return Err(e.into()),
        }
        let size = u32::from_le_bytes(size) as usize;
        if size < 16 {
            return Err(AuraliaError::InvalidArgument(
                "capture record too short".into(),
            ));
        }
        let mut rest = vec![0u8; size - 4];
        if reader.read_exact(&mut rest).is_err() {
            break;
        }
        let record_type = u16::from_le_bytes(rest[0..2].try_into().expect("length"));
        let flags = u16::from_le_bytes(rest[2..4].try_into().expect("length"));
        let runtime_sample_time = u64::from_le_bytes(rest[4..12].try_into().expect("length"));
        let payload = Value::decode(&rest[12..])?;
        records.push(CaptureRecord {
            record_type,
            flags,
            runtime_sample_time,
            payload,
        })
    }
    Ok((ns, records))
}

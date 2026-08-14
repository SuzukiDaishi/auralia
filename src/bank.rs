use crate::{
    BANK_FORMAT_MAJOR, BANK_FORMAT_MINOR, RUNTIME_ABI_VERSION,
    asd1::Value,
    error::{AuraliaError, AuraliaResult},
    ids::ResourceId,
};
use sha2::{Digest, Sha256};
use std::{
    collections::{BTreeMap, BTreeSet},
    sync::Arc,
};

pub const HEADER_SIZE: usize = 128;
pub const TOC_ENTRY_SIZE: usize = 96;
pub const MAGIC: &[u8; 8] = b"AURBANK\0";

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[repr(u16)]
pub enum ResourceType {
    Manifest = 1,
    AudioIr = 2,
    EventTable = 3,
    PropertyTable = 4,
    ParameterTable = 5,
    CategoryTable = 6,
    SnapshotTable = 7,
    MixerTable = 8,
    TimelineTable = 9,
    Media = 10,
    ImportedEventStream = 11,
    WasmModule = 12,
    PluginManifest = 13,
    SeekTable = 14,
    DebugSymbols = 16,
    LocalizationTable = 17,
    Signature = 19,
    MediaDescriptorTable = 20,
    DspGraphTable = 21,
    AttenuationTable = 22,
    BindingTable = 23,
    PresentationTable = 24,
    MusicTransitionTable = 25,
}
impl TryFrom<u16> for ResourceType {
    type Error = AuraliaError;
    fn try_from(v: u16) -> AuraliaResult<Self> {
        Ok(match v {
            1 => Self::Manifest,
            2 => Self::AudioIr,
            3 => Self::EventTable,
            4 => Self::PropertyTable,
            5 => Self::ParameterTable,
            6 => Self::CategoryTable,
            7 => Self::SnapshotTable,
            8 => Self::MixerTable,
            9 => Self::TimelineTable,
            10 => Self::Media,
            11 => Self::ImportedEventStream,
            12 => Self::WasmModule,
            13 => Self::PluginManifest,
            14 => Self::SeekTable,
            16 => Self::DebugSymbols,
            17 => Self::LocalizationTable,
            19 => Self::Signature,
            20 => Self::MediaDescriptorTable,
            21 => Self::DspGraphTable,
            22 => Self::AttenuationTable,
            23 => Self::BindingTable,
            24 => Self::PresentationTable,
            25 => Self::MusicTransitionTable,
            _ => {
                return Err(AuraliaError::InvalidBank(format!(
                    "unknown/reserved resource type {v}"
                )));
            }
        })
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[repr(u16)]
pub enum Encoding {
    Raw = 0,
    Zstd = 1,
    PcmF32 = 10,
    PcmS16 = 11,
    PcmS24 = 12,
    Opus = 20,
    Vorbis = 21,
    Flac = 22,
    WasmBinary = 30,
}
impl TryFrom<u16> for Encoding {
    type Error = AuraliaError;
    fn try_from(v: u16) -> AuraliaResult<Self> {
        Ok(match v {
            0 => Self::Raw,
            1 => Self::Zstd,
            10 => Self::PcmF32,
            11 => Self::PcmS16,
            12 => Self::PcmS24,
            20 => Self::Opus,
            21 => Self::Vorbis,
            22 => Self::Flac,
            30 => Self::WasmBinary,
            _ => return Err(AuraliaError::InvalidBank(format!("unknown encoding {v}"))),
        })
    }
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct BankFlags(pub u32);
impl BankFlags {
    pub const HAS_DEBUG: u32 = 1;
    pub const HAS_SIGNATURE: u32 = 2;
    pub const STANDALONE: u32 = 4;
    pub const HAS_EXTERNAL_DEPENDENCIES: u32 = 8;
    pub const SELF_PLAYABLE: u32 = 16;
    pub fn contains(self, flag: u32) -> bool {
        self.0 & flag != 0
    }
}

#[derive(Debug, Clone)]
pub struct TocEntry {
    pub resource_id: ResourceId,
    pub resource_type: ResourceType,
    pub encoding: Encoding,
    pub flags: u32,
    pub payload_offset: u64,
    pub stored_size: u64,
    pub decoded_size: u64,
    pub alignment: u32,
    pub sha256: [u8; 32],
}

#[derive(Debug, Clone)]
pub struct Manifest {
    pub bank_id: ResourceId,
    pub name: String,
    pub default_entry: Option<ResourceId>,
    pub exports: Vec<(String, ResourceId)>,
    pub required_features: Vec<u32>,
    pub dependencies: Vec<ResourceId>,
    pub build_target: String,
    pub build_profile: String,
    pub compiler_id: String,
    pub project_namespace: [u8; 16],
    pub authoring_sample_rate: u32,
    pub presentation_table: Option<ResourceId>,
    pub reproducible_bytes: bool,
    pub encoder_fingerprint: String,
}

impl Manifest {
    pub fn to_asd1(&self) -> Value {
        let mut m = BTreeMap::new();
        m.insert(1, Value::Bytes(self.bank_id.0.to_vec()));
        m.insert(2, Value::Text(self.name.clone()));
        m.insert(
            3,
            self.default_entry
                .map_or(Value::Null, |v| Value::Bytes(v.0.to_vec())),
        );
        m.insert(
            4,
            Value::Array(
                self.exports
                    .iter()
                    .map(|(n, id)| {
                        Value::Array(vec![Value::Text(n.clone()), Value::Bytes(id.0.to_vec())])
                    })
                    .collect(),
            ),
        );
        m.insert(
            5,
            Value::Array(
                self.required_features
                    .iter()
                    .map(|v| Value::U64(*v as u64))
                    .collect(),
            ),
        );
        m.insert(
            6,
            Value::Array(
                self.dependencies
                    .iter()
                    .map(|v| Value::Bytes(v.0.to_vec()))
                    .collect(),
            ),
        );
        m.insert(7, Value::Text(self.build_target.clone()));
        m.insert(8, Value::Text(self.build_profile.clone()));
        m.insert(9, Value::Text(self.compiler_id.clone()));
        m.insert(10, Value::Bytes(self.project_namespace.to_vec()));
        m.insert(11, Value::U64(self.authoring_sample_rate as u64));
        m.insert(
            12,
            self.presentation_table
                .map_or(Value::Null, |v| Value::Bytes(v.0.to_vec())),
        );
        m.insert(13, Value::Bool(self.reproducible_bytes));
        m.insert(14, Value::Text(self.encoder_fingerprint.clone()));
        Value::Map(m)
    }
    pub fn from_asd1(value: &Value) -> AuraliaResult<Self> {
        let m = value.as_map()?;
        let required = |key: u64| {
            m.get(&key).ok_or_else(|| {
                AuraliaError::InvalidStructuredData(format!("missing manifest key {key}"))
            })
        };
        let exports = required(4)?
            .as_array()?
            .iter()
            .map(|v| {
                let a = v.as_array()?;
                if a.len() != 2 {
                    return Err(AuraliaError::InvalidStructuredData("bad export".into()));
                }
                Ok((a[0].as_text()?.to_owned(), ResourceId(a[1].as_bytes16()?)))
            })
            .collect::<AuraliaResult<Vec<_>>>()?;
        if exports
            .windows(2)
            .any(|w| w[0].0.as_bytes() >= w[1].0.as_bytes())
        {
            return Err(AuraliaError::InvalidStructuredData(
                "exports not UTF-8-byte sorted".into(),
            ));
        }
        let required_features = match m.get(&5) {
            None => Vec::new(),
            Some(v) => v
                .as_array()?
                .iter()
                .map(|x| {
                    u32::try_from(x.as_u64()?)
                        .map_err(|_| AuraliaError::InvalidStructuredData("feature overflow".into()))
                })
                .collect::<AuraliaResult<Vec<_>>>()?,
        };
        let dependencies = match m.get(&6) {
            None => Vec::new(),
            Some(v) => v
                .as_array()?
                .iter()
                .map(|x| Ok(ResourceId(x.as_bytes16()?)))
                .collect::<AuraliaResult<Vec<_>>>()?,
        };
        let optional_text = |key: u64, default: &str| -> AuraliaResult<String> {
            match m.get(&key) {
                Some(v) => Ok(v.as_text()?.to_owned()),
                None => Ok(default.to_owned()),
            }
        };
        let optional_id = |key: u64| -> AuraliaResult<Option<ResourceId>> {
            match m.get(&key) {
                None | Some(Value::Null) => Ok(None),
                Some(v) => Ok(Some(ResourceId(v.as_bytes16()?))),
            }
        };
        Ok(Self {
            bank_id: ResourceId(required(1)?.as_bytes16()?),
            name: required(2)?.as_text()?.to_owned(),
            default_entry: optional_id(3)?,
            exports,
            required_features,
            dependencies,
            build_target: optional_text(7, "unknown")?,
            build_profile: optional_text(8, "unknown")?,
            compiler_id: optional_text(9, "unknown")?,
            project_namespace: required(10)?.as_bytes16()?,
            authoring_sample_rate: u32::try_from(required(11)?.as_u64()?)
                .map_err(|_| AuraliaError::InvalidStructuredData("sample rate overflow".into()))?,
            presentation_table: optional_id(12)?,
            reproducible_bytes: matches!(m.get(&13), Some(Value::Bool(true))),
            encoder_fingerprint: optional_text(14, "")?,
        })
    }
}

#[derive(Debug, Clone)]
pub struct Bank {
    bytes: Arc<[u8]>,
    pub flags: BankFlags,
    pub bank_id: ResourceId,
    pub entries: Vec<TocEntry>,
    pub manifest: Manifest,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct BankReadPlan {
    pub file_size: u64,
    pub toc_offset: u64,
    pub toc_size: u64,
    pub manifest_offset: u64,
    pub manifest_size: u64,
}

impl BankReadPlan {
    pub fn from_header(header: &[u8]) -> AuraliaResult<Self> {
        if header.len() != HEADER_SIZE || &header[..8] != MAGIC {
            return Err(AuraliaError::InvalidBank(
                "invalid/short Bank header".into(),
            ));
        }
        if le_u16(header, 8)? != BANK_FORMAT_MAJOR
            || le_u16(header, 10)? != BANK_FORMAT_MINOR
            || le_u16(header, 12)? as usize != HEADER_SIZE
            || le_u16(header, 14)? as usize != TOC_ENTRY_SIZE
            || le_u32(header, 20)? != RUNTIME_ABI_VERSION
        {
            return Err(AuraliaError::InvalidBank(
                "Bank header version/size/ABI mismatch".into(),
            ));
        }
        let flags = BankFlags(le_u32(header, 16)?);
        if flags.0 & !31 != 0
            || flags.contains(BankFlags::SELF_PLAYABLE) && !flags.contains(BankFlags::STANDALONE)
            || le_u64(header, 64)? != 0
            || le_u64(header, 72)? != 0
        {
            return Err(AuraliaError::InvalidBank(
                "invalid Bank flags/reserved header".into(),
            ));
        }
        let file_size = le_u64(header, 24)?;
        let manifest_offset = le_u64(header, 32)?;
        let manifest_size = le_u64(header, 40)?;
        let toc_offset = le_u64(header, 48)?;
        let toc_size = le_u64(header, 56)?
            .checked_mul(TOC_ENTRY_SIZE as u64)
            .ok_or_else(|| AuraliaError::InvalidBank("TOC size overflow".into()))?;
        for (offset, size, name) in [
            (toc_offset, toc_size, "TOC"),
            (manifest_offset, manifest_size, "Manifest"),
        ] {
            if offset.checked_add(size).is_none_or(|end| end > file_size) {
                return Err(AuraliaError::InvalidBank(format!(
                    "{name} range outside Bank"
                )));
            }
        }
        Ok(Self {
            file_size,
            toc_offset,
            toc_size,
            manifest_offset,
            manifest_size,
        })
    }
}

#[derive(Debug, Clone)]
pub struct BankIndex {
    pub flags: BankFlags,
    pub bank_id: ResourceId,
    pub file_size: u64,
    pub entries: Vec<TocEntry>,
    pub manifest: Manifest,
}

pub fn parse_bank_index(
    header: &[u8],
    toc: &[u8],
    manifest_bytes: &[u8],
    supported_features: &BTreeSet<u32>,
) -> AuraliaResult<BankIndex> {
    let plan = BankReadPlan::from_header(header)?;
    if toc.len() as u64 != plan.toc_size || manifest_bytes.len() as u64 != plan.manifest_size {
        return Err(AuraliaError::InvalidBank(
            "partial Bank index read has wrong size".into(),
        ));
    }
    let mut index_hash = Sha256::new();
    index_hash.update(&header[..96]);
    index_hash.update(toc);
    if index_hash.finalize()[..] != header[96..128] {
        return Err(AuraliaError::InvalidBank("index SHA mismatch".into()));
    }
    let file_size = usize::try_from(plan.file_size)
        .map_err(|_| AuraliaError::InvalidBank("Bank too large for platform".into()))?;
    let mut entries = Vec::with_capacity(toc.len() / TOC_ENTRY_SIZE);
    for chunk in toc.chunks_exact(TOC_ENTRY_SIZE) {
        let entry = TocEntry {
            resource_id: ResourceId(chunk[0..16].try_into().expect("length")),
            resource_type: ResourceType::try_from(u16::from_le_bytes(
                chunk[16..18].try_into().expect("length"),
            ))?,
            encoding: Encoding::try_from(u16::from_le_bytes(
                chunk[18..20].try_into().expect("length"),
            ))?,
            flags: u32::from_le_bytes(chunk[20..24].try_into().expect("length")),
            payload_offset: u64::from_le_bytes(chunk[24..32].try_into().expect("length")),
            stored_size: u64::from_le_bytes(chunk[32..40].try_into().expect("length")),
            decoded_size: u64::from_le_bytes(chunk[40..48].try_into().expect("length")),
            alignment: u32::from_le_bytes(chunk[48..52].try_into().expect("length")),
            sha256: chunk[56..88].try_into().expect("length"),
        };
        if u32::from_le_bytes(chunk[52..56].try_into().expect("length")) != 0
            || u64::from_le_bytes(chunk[88..96].try_into().expect("length")) != 0
        {
            return Err(AuraliaError::InvalidBank(
                "reserved TOC bytes nonzero".into(),
            ));
        }
        validate_entry(&entry, file_size)?;
        entries.push(entry);
    }
    if entries
        .windows(2)
        .any(|pair| pair[0].resource_id >= pair[1].resource_id)
    {
        return Err(AuraliaError::InvalidBank("TOC not strictly sorted".into()));
    }
    validate_overlaps(&entries)?;
    let mut manifests = entries
        .iter()
        .filter(|entry| entry.resource_type == ResourceType::Manifest);
    let manifest_entry = manifests
        .next()
        .filter(|_| manifests.next().is_none())
        .ok_or_else(|| AuraliaError::InvalidBank("exactly one Manifest required".into()))?;
    if manifest_entry.payload_offset != plan.manifest_offset
        || manifest_entry.stored_size != plan.manifest_size
        || manifest_entry.encoding != Encoding::Raw
    {
        return Err(AuraliaError::InvalidBank(
            "Manifest pointer/encoding mismatch".into(),
        ));
    }
    verify_hash(manifest_bytes, &manifest_entry.sha256)?;
    let manifest = Manifest::from_asd1(&Value::decode(manifest_bytes)?)?;
    let bank_id = ResourceId(header[80..96].try_into().expect("length"));
    if manifest.bank_id != bank_id {
        return Err(AuraliaError::InvalidBank("Bank ResourceId mismatch".into()));
    }
    for feature in &manifest.required_features {
        if !supported_features.contains(feature) {
            return Err(AuraliaError::UnsupportedFeature(*feature));
        }
    }
    Ok(BankIndex {
        flags: BankFlags(le_u32(header, 16)?),
        bank_id,
        file_size: plan.file_size,
        entries,
        manifest,
    })
}
impl Bank {
    pub fn parse(bytes: Arc<[u8]>, supported_features: &BTreeSet<u32>) -> AuraliaResult<Self> {
        if bytes.len() < HEADER_SIZE {
            return Err(AuraliaError::InvalidBank("short header".into()));
        }
        if &bytes[..8] != MAGIC {
            return Err(AuraliaError::InvalidBank("bad magic".into()));
        }
        if le_u16(&bytes, 8)? != BANK_FORMAT_MAJOR || le_u16(&bytes, 10)? != BANK_FORMAT_MINOR {
            return Err(AuraliaError::InvalidBank("unsupported format".into()));
        }
        if le_u16(&bytes, 12)? as usize != HEADER_SIZE
            || le_u16(&bytes, 14)? as usize != TOC_ENTRY_SIZE
        {
            return Err(AuraliaError::InvalidBank("header/TOC size mismatch".into()));
        }
        let flags = BankFlags(le_u32(&bytes, 16)?);
        if flags.0 & !31 != 0
            || flags.contains(BankFlags::SELF_PLAYABLE) && !flags.contains(BankFlags::STANDALONE)
        {
            return Err(AuraliaError::InvalidBank("invalid flags".into()));
        }
        if le_u32(&bytes, 20)? != RUNTIME_ABI_VERSION {
            return Err(AuraliaError::InvalidBank("runtime ABI mismatch".into()));
        }
        if le_u64(&bytes, 24)? as usize != bytes.len() {
            return Err(AuraliaError::InvalidBank("file size mismatch".into()));
        }
        if le_u64(&bytes, 64)? != 0 || le_u64(&bytes, 72)? != 0 {
            return Err(AuraliaError::InvalidBank(
                "reserved header bytes nonzero".into(),
            ));
        }
        let bank_id = ResourceId(bytes[80..96].try_into().expect("length"));
        let toc_offset = le_u64(&bytes, 48)? as usize;
        let toc_count = le_u64(&bytes, 56)? as usize;
        let toc_size = toc_count
            .checked_mul(TOC_ENTRY_SIZE)
            .ok_or_else(|| AuraliaError::InvalidBank("TOC overflow".into()))?;
        let toc = bytes
            .get(toc_offset..toc_offset + toc_size)
            .ok_or_else(|| AuraliaError::InvalidBank("TOC out of bounds".into()))?;
        let mut h = Sha256::new();
        h.update(&bytes[..96]);
        h.update(toc);
        if h.finalize()[..] != bytes[96..128] {
            return Err(AuraliaError::InvalidBank("index SHA mismatch".into()));
        }
        let mut entries = Vec::with_capacity(toc_count);
        for chunk in toc.chunks_exact(TOC_ENTRY_SIZE) {
            let e = TocEntry {
                resource_id: ResourceId(chunk[0..16].try_into().expect("length")),
                resource_type: ResourceType::try_from(u16::from_le_bytes(
                    chunk[16..18].try_into().expect("length"),
                ))?,
                encoding: Encoding::try_from(u16::from_le_bytes(
                    chunk[18..20].try_into().expect("length"),
                ))?,
                flags: u32::from_le_bytes(chunk[20..24].try_into().expect("length")),
                payload_offset: u64::from_le_bytes(chunk[24..32].try_into().expect("length")),
                stored_size: u64::from_le_bytes(chunk[32..40].try_into().expect("length")),
                decoded_size: u64::from_le_bytes(chunk[40..48].try_into().expect("length")),
                alignment: u32::from_le_bytes(chunk[48..52].try_into().expect("length")),
                sha256: chunk[56..88].try_into().expect("length"),
            };
            if u32::from_le_bytes(chunk[52..56].try_into().expect("length")) != 0
                || u64::from_le_bytes(chunk[88..96].try_into().expect("length")) != 0
            {
                return Err(AuraliaError::InvalidBank(
                    "reserved TOC bytes nonzero".into(),
                ));
            }
            validate_entry(&e, bytes.len())?;
            entries.push(e)
        }
        if entries
            .windows(2)
            .any(|w| w[0].resource_id >= w[1].resource_id)
        {
            return Err(AuraliaError::InvalidBank("TOC not strictly sorted".into()));
        }
        validate_overlaps(&entries)?;
        let manifests: Vec<_> = entries
            .iter()
            .filter(|e| e.resource_type == ResourceType::Manifest)
            .collect();
        if manifests.len() != 1 {
            return Err(AuraliaError::InvalidBank(
                "exactly one Manifest required".into(),
            ));
        }
        let manifest_offset = le_u64(&bytes, 32)?;
        let manifest_size = le_u64(&bytes, 40)?;
        if manifests[0].payload_offset != manifest_offset
            || manifests[0].stored_size != manifest_size
        {
            return Err(AuraliaError::InvalidBank(
                "manifest header pointer mismatch".into(),
            ));
        }
        let raw = payload_slice(&bytes, manifests[0])?;
        verify_hash(raw, &manifests[0].sha256)?;
        if manifests[0].encoding != Encoding::Raw {
            return Err(AuraliaError::InvalidBank(
                "reference loader supports raw manifest only".into(),
            ));
        }
        let manifest = Manifest::from_asd1(&Value::decode(raw)?)?;
        if manifest.bank_id != bank_id {
            return Err(AuraliaError::InvalidBank("Bank ResourceId mismatch".into()));
        }
        for feature in &manifest.required_features {
            if !supported_features.contains(feature) {
                return Err(AuraliaError::UnsupportedFeature(*feature));
            }
        }
        Ok(Self {
            bytes,
            flags,
            bank_id,
            entries,
            manifest,
        })
    }
    pub fn payload(&self, id: ResourceId) -> AuraliaResult<&[u8]> {
        let e = self
            .entries
            .binary_search_by_key(&id, |e| e.resource_id)
            .map_err(|_| AuraliaError::InvalidBank(format!("missing resource {id}")))?;
        let entry = &self.entries[e];
        let raw = payload_slice(&self.bytes, entry)?;
        verify_hash(raw, &entry.sha256)?;
        Ok(raw)
    }
    pub fn verify_all_payloads(&self) -> AuraliaResult<()> {
        for e in &self.entries {
            verify_hash(payload_slice(&self.bytes, e)?, &e.sha256)?
        }
        Ok(())
    }
}

#[derive(Debug, Clone)]
struct Pending {
    resource_id: ResourceId,
    resource_type: ResourceType,
    encoding: Encoding,
    flags: u32,
    alignment: u32,
    decoded_size: u64,
    payload: Vec<u8>,
}
#[derive(Debug, Default)]
pub struct BankBuilder {
    flags: BankFlags,
    bank_id: ResourceId,
    resources: Vec<Pending>,
}
impl BankBuilder {
    pub fn new(bank_id: ResourceId, flags: BankFlags) -> Self {
        Self {
            flags,
            bank_id,
            resources: Vec::new(),
        }
    }
    pub fn add(
        &mut self,
        id: ResourceId,
        kind: ResourceType,
        encoding: Encoding,
        alignment: u32,
        payload: Vec<u8>,
    ) -> AuraliaResult<()> {
        if !alignment.is_power_of_two() || alignment > 65536 {
            return Err(AuraliaError::InvalidArgument(
                "invalid resource alignment".into(),
            ));
        }
        self.resources.push(Pending {
            resource_id: id,
            resource_type: kind,
            encoding,
            flags: 0,
            alignment,
            decoded_size: payload.len() as u64,
            payload,
        });
        Ok(())
    }
    pub fn add_manifest(&mut self, manifest: &Manifest) -> AuraliaResult<()> {
        self.add(
            manifest.bank_id,
            ResourceType::Manifest,
            Encoding::Raw,
            8,
            manifest.to_asd1().encode()?,
        )
    }
    pub fn build(mut self) -> AuraliaResult<Vec<u8>> {
        self.resources.sort_by_key(|r| r.resource_id);
        if self
            .resources
            .windows(2)
            .any(|w| w[0].resource_id == w[1].resource_id)
        {
            return Err(AuraliaError::InvalidArgument("duplicate ResourceId".into()));
        }
        let toc_offset = HEADER_SIZE;
        let mut offset = HEADER_SIZE + self.resources.len() * TOC_ENTRY_SIZE;
        let mut entries = Vec::with_capacity(self.resources.len());
        for r in &self.resources {
            offset = align_up(offset, r.alignment as usize)?;
            let hash: [u8; 32] = Sha256::digest(&r.payload).into();
            entries.push(TocEntry {
                resource_id: r.resource_id,
                resource_type: r.resource_type,
                encoding: r.encoding,
                flags: r.flags,
                payload_offset: offset as u64,
                stored_size: r.payload.len() as u64,
                decoded_size: r.decoded_size,
                alignment: r.alignment,
                sha256: hash,
            });
            offset = offset
                .checked_add(r.payload.len())
                .ok_or_else(|| AuraliaError::InvalidArgument("bank too large".into()))?
        }
        let manifest = entries
            .iter()
            .find(|e| e.resource_type == ResourceType::Manifest)
            .ok_or_else(|| AuraliaError::InvalidArgument("manifest missing".into()))?;
        let mut out = vec![0u8; offset];
        out[..8].copy_from_slice(MAGIC);
        put_u16(&mut out, 8, BANK_FORMAT_MAJOR);
        put_u16(&mut out, 10, BANK_FORMAT_MINOR);
        put_u16(&mut out, 12, HEADER_SIZE as u16);
        put_u16(&mut out, 14, TOC_ENTRY_SIZE as u16);
        put_u32(&mut out, 16, self.flags.0);
        put_u32(&mut out, 20, RUNTIME_ABI_VERSION);
        put_u64(&mut out, 24, offset as u64);
        put_u64(&mut out, 32, manifest.payload_offset);
        put_u64(&mut out, 40, manifest.stored_size);
        put_u64(&mut out, 48, toc_offset as u64);
        put_u64(&mut out, 56, entries.len() as u64);
        out[80..96].copy_from_slice(&self.bank_id.0);
        for (i, e) in entries.iter().enumerate() {
            let p = toc_offset + i * TOC_ENTRY_SIZE;
            out[p..p + 16].copy_from_slice(&e.resource_id.0);
            put_u16(&mut out, p + 16, e.resource_type as u16);
            put_u16(&mut out, p + 18, e.encoding as u16);
            put_u32(&mut out, p + 20, e.flags);
            put_u64(&mut out, p + 24, e.payload_offset);
            put_u64(&mut out, p + 32, e.stored_size);
            put_u64(&mut out, p + 40, e.decoded_size);
            put_u32(&mut out, p + 48, e.alignment);
            out[p + 56..p + 88].copy_from_slice(&e.sha256)
        }
        for (r, e) in self.resources.iter().zip(&entries) {
            let p = e.payload_offset as usize;
            out[p..p + r.payload.len()].copy_from_slice(&r.payload)
        }
        let mut h = Sha256::new();
        h.update(&out[..96]);
        h.update(&out[toc_offset..toc_offset + entries.len() * TOC_ENTRY_SIZE]);
        out[96..128].copy_from_slice(&h.finalize());
        Ok(out)
    }
}

fn validate_entry(e: &TocEntry, file_size: usize) -> AuraliaResult<()> {
    if e.alignment == 0 || !e.alignment.is_power_of_two() || e.alignment > 65536 {
        return Err(AuraliaError::InvalidBank("bad alignment".into()));
    }
    if e.payload_offset % e.alignment as u64 != 0 {
        return Err(AuraliaError::InvalidBank("misaligned payload".into()));
    }
    let end = e
        .payload_offset
        .checked_add(e.stored_size)
        .ok_or_else(|| AuraliaError::InvalidBank("payload overflow".into()))?;
    if end > file_size as u64 {
        return Err(AuraliaError::InvalidBank("payload out of bounds".into()));
    }
    Ok(())
}
fn validate_overlaps(entries: &[TocEntry]) -> AuraliaResult<()> {
    for (i, a) in entries.iter().enumerate() {
        for b in &entries[i + 1..] {
            let ae = a.payload_offset + a.stored_size;
            let be = b.payload_offset + b.stored_size;
            if a.payload_offset < be && b.payload_offset < ae {
                if a.payload_offset != b.payload_offset
                    || a.stored_size != b.stored_size
                    || a.sha256 != b.sha256
                {
                    return Err(AuraliaError::InvalidBank(
                        "partial/inconsistent payload overlap".into(),
                    ));
                }
            }
        }
    }
    Ok(())
}
fn payload_slice<'a>(bytes: &'a [u8], e: &TocEntry) -> AuraliaResult<&'a [u8]> {
    bytes
        .get(e.payload_offset as usize..(e.payload_offset + e.stored_size) as usize)
        .ok_or_else(|| AuraliaError::InvalidBank("payload out of bounds".into()))
}
fn verify_hash(raw: &[u8], expected: &[u8; 32]) -> AuraliaResult<()> {
    let actual: [u8; 32] = Sha256::digest(raw).into();
    if &actual != expected {
        return Err(AuraliaError::InvalidBank("payload SHA mismatch".into()));
    }
    Ok(())
}
fn align_up(value: usize, alignment: usize) -> AuraliaResult<usize> {
    value
        .checked_add(alignment - 1)
        .map(|v| v & !(alignment - 1))
        .ok_or_else(|| AuraliaError::InvalidArgument("alignment overflow".into()))
}
fn le_u16(b: &[u8], o: usize) -> AuraliaResult<u16> {
    Ok(u16::from_le_bytes(
        b.get(o..o + 2)
            .ok_or_else(|| AuraliaError::InvalidBank("EOF".into()))?
            .try_into()
            .expect("length"),
    ))
}
fn le_u32(b: &[u8], o: usize) -> AuraliaResult<u32> {
    Ok(u32::from_le_bytes(
        b.get(o..o + 4)
            .ok_or_else(|| AuraliaError::InvalidBank("EOF".into()))?
            .try_into()
            .expect("length"),
    ))
}
fn le_u64(b: &[u8], o: usize) -> AuraliaResult<u64> {
    Ok(u64::from_le_bytes(
        b.get(o..o + 8)
            .ok_or_else(|| AuraliaError::InvalidBank("EOF".into()))?
            .try_into()
            .expect("length"),
    ))
}
fn put_u16(b: &mut [u8], o: usize, v: u16) {
    b[o..o + 2].copy_from_slice(&v.to_le_bytes())
}
fn put_u32(b: &mut [u8], o: usize, v: u32) {
    b[o..o + 4].copy_from_slice(&v.to_le_bytes())
}
fn put_u64(b: &mut [u8], o: usize, v: u64) {
    b[o..o + 8].copy_from_slice(&v.to_le_bytes())
}

pub fn core_supported_features() -> BTreeSet<u32> {
    [1, 2, 3, 4, 5, 6, 200, 202].into_iter().collect()
}

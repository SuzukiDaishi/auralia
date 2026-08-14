//! Bounded asynchronous range-I/O request state used by Bank and media streaming providers.

use crate::{
    artifact::{LoadedBankMetadata, decode_media_payload, load_bank_metadata},
    bank::{
        BankIndex, BankReadPlan, HEADER_SIZE, ResourceType, core_supported_features,
        parse_bank_index,
    },
    error::{AuraliaError, AuraliaResult},
    ids::{HandlePool, RuntimeHandle},
};
use sha2::{Digest, Sha256};
use std::collections::{BTreeMap, BTreeSet, VecDeque};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum IoCompletionResult {
    Ok,
    Canceled,
    IoError,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct IoAlignment {
    pub offset: u32,
    pub size: u32,
    pub destination: u32,
}

impl IoAlignment {
    pub fn normalized(self) -> AuraliaResult<Self> {
        fn value(value: u32) -> AuraliaResult<u32> {
            let value = value.max(1);
            if value > 65_536 || !value.is_power_of_two() {
                return Err(AuraliaError::InvalidArgument(
                    "I/O alignment must be a power of two <= 65536".into(),
                ));
            }
            Ok(value)
        }
        Ok(Self {
            offset: value(self.offset)?,
            size: value(self.size)?,
            destination: value(self.destination)?,
        })
    }
}

#[derive(Debug)]
struct Request {
    stream_generation: u64,
    logical_offset: u64,
    logical_size: u32,
    prefix: u32,
    _canceled: bool,
    storage: AlignedBuffer,
}

#[derive(Debug)]
struct AlignedBuffer {
    words: Vec<u64>,
    byte_len: usize,
}

impl AlignedBuffer {
    fn new(byte_len: usize, alignment: u32) -> AuraliaResult<Self> {
        // Vec<u64> guarantees 8-byte alignment. Larger provider alignment is handled by
        // over-allocation and selecting an aligned interior pointer.
        let extra = alignment as usize + 7;
        let words = vec![0_u64; (byte_len + extra).div_ceil(8)];
        let output = Self { words, byte_len };
        if output.aligned_offset(alignment) + byte_len > output.words.len() * 8 {
            return Err(AuraliaError::ResourceExhausted("I/O destination buffer"));
        }
        Ok(output)
    }

    fn aligned_offset(&self, alignment: u32) -> usize {
        let address = self.words.as_ptr() as usize;
        let mask = alignment as usize - 1;
        address.wrapping_neg() & mask
    }

    fn as_mut_ptr(&mut self, alignment: u32) -> *mut u8 {
        unsafe { (self.words.as_mut_ptr() as *mut u8).add(self.aligned_offset(alignment)) }
    }

    fn bytes(&self, alignment: u32) -> &[u8] {
        unsafe {
            std::slice::from_raw_parts(
                (self.words.as_ptr() as *const u8).add(self.aligned_offset(alignment)),
                self.byte_len,
            )
        }
    }
}

#[derive(Debug, Clone, Copy)]
pub struct PhysicalRead {
    pub request: RuntimeHandle,
    pub offset: u64,
    pub size: u32,
    pub destination: *mut u8,
}

// The destination points into an outstanding scheduler-owned buffer. Provider contracts allow
// transfer to another non-render thread; validity ends when complete() returns.
unsafe impl Send for PhysicalRead {}
unsafe impl Sync for PhysicalRead {}

#[derive(Debug, PartialEq, Eq)]
pub enum IoCompletion {
    Data { logical_offset: u64, bytes: Vec<u8> },
    Canceled,
    IoError,
    LateGenerationDiscarded,
}

#[derive(Debug)]
pub struct IoScheduler {
    alignment: IoAlignment,
    requests: HandlePool<Request>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum BankMountReadKind {
    Header,
    Toc,
    Manifest,
    StructuredPayload(crate::ids::ResourceId),
    MediaPayload(crate::ids::ResourceId),
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct BankMountRead {
    pub kind: BankMountReadKind,
    pub offset: u64,
    pub size: u32,
}

#[derive(Debug)]
pub struct IoBankMount {
    supported_features: BTreeSet<u32>,
    header: Option<Vec<u8>>,
    plan: Option<BankReadPlan>,
    toc: Option<Vec<u8>>,
    manifest: Option<Vec<u8>>,
    index: Option<BankIndex>,
    structured_payloads: std::collections::BTreeMap<crate::ids::ResourceId, Vec<u8>>,
    media_payloads: std::collections::BTreeMap<crate::ids::ResourceId, Vec<u8>>,
}

#[derive(Debug, Clone, Copy)]
pub struct IssuedBankRead {
    pub kind: BankMountReadKind,
    pub physical: PhysicalRead,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum IoBankMountStatus {
    Loading,
    Ready,
    Canceled,
    IoError,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[repr(u32)]
pub enum BankLoadingStage {
    FetchingIndex = 1,
    ValidatingIndex = 2,
    FetchingMetadata = 3,
    DecodingMetadata = 4,
    PreparingPlugins = 5,
    Ready = 6,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct BankLoadingProgress {
    pub stage: BankLoadingStage,
    pub bytes_loaded: u64,
    pub bytes_total: Option<u64>,
    pub resources_ready: u32,
    pub resources_total: Option<u32>,
}

/// Drives an I/O-backed Bank mount without ever fetching Media payloads. Logical reads that do
/// not fit in the fixed scheduler pool remain queued until an outstanding request completes.
#[derive(Debug)]
pub struct IoBankMountDriver {
    mount: IoBankMount,
    generation: u64,
    pending: VecDeque<BankMountRead>,
    active: BTreeMap<u64, BankMountRead>,
    status: IoBankMountStatus,
    structured_queued: bool,
    completed_media: VecDeque<crate::ids::ResourceId>,
    stage: BankLoadingStage,
    bytes_loaded: u64,
}

impl IoBankMountDriver {
    pub fn new(supported_features: Option<BTreeSet<u32>>) -> Self {
        let mount = IoBankMount::new(supported_features);
        let mut pending = VecDeque::new();
        pending.push_back(mount.initial_read());
        Self {
            mount,
            generation: 1,
            pending,
            active: BTreeMap::new(),
            status: IoBankMountStatus::Loading,
            structured_queued: false,
            completed_media: VecDeque::new(),
            stage: BankLoadingStage::FetchingIndex,
            bytes_loaded: 0,
        }
    }

    pub fn status(&self) -> IoBankMountStatus {
        self.status
    }

    pub fn generation(&self) -> u64 {
        self.generation
    }

    pub fn progress(&self) -> BankLoadingProgress {
        let resources_total = self
            .mount
            .index()
            .and_then(|_| self.mount.mandatory_structured_reads().ok())
            .and_then(|reads| u32::try_from(reads.len()).ok());
        let resources_ready = u32::try_from(self.mount.structured_payloads().len())
            .unwrap_or(u32::MAX)
            .min(resources_total.unwrap_or(u32::MAX));
        BankLoadingProgress {
            stage: self.stage,
            bytes_loaded: self.bytes_loaded,
            bytes_total: self.mount.plan.as_ref().map(|plan| plan.file_size),
            resources_ready,
            resources_total,
        }
    }

    pub fn pump(&mut self, scheduler: &mut IoScheduler) -> AuraliaResult<Vec<IssuedBankRead>> {
        if !matches!(
            self.status,
            IoBankMountStatus::Loading | IoBankMountStatus::Ready
        ) {
            return Ok(Vec::new());
        }
        let mut issued = Vec::new();
        while scheduler.outstanding() < scheduler.capacity() {
            let Some(read) = self.pending.pop_front() else {
                break;
            };
            let physical = scheduler.begin(self.generation, read.offset, read.size)?;
            self.active.insert(physical.request.0, read);
            issued.push(IssuedBankRead {
                kind: read.kind,
                physical,
            });
        }
        Ok(issued)
    }

    pub fn complete(
        &mut self,
        scheduler: &mut IoScheduler,
        request: RuntimeHandle,
        result: IoCompletionResult,
        bytes_read: u32,
    ) -> AuraliaResult<Vec<IssuedBankRead>> {
        let read = self
            .active
            .remove(&request.0)
            .ok_or(AuraliaError::InvalidHandle)?;
        match scheduler.complete(request, result, bytes_read, self.generation)? {
            IoCompletion::Data {
                logical_offset,
                bytes,
            } => {
                self.bytes_loaded = self.bytes_loaded.saturating_add(bytes.len() as u64);
                if logical_offset != read.offset {
                    return Err(AuraliaError::Internal(
                        "I/O scheduler returned the wrong logical range".into(),
                    ));
                }
                self.pending.extend(self.mount.accept(read.kind, bytes)?);
                self.stage = if self.mount.index().is_some() {
                    BankLoadingStage::FetchingMetadata
                } else if self.mount.plan.is_some() {
                    BankLoadingStage::ValidatingIndex
                } else {
                    BankLoadingStage::FetchingIndex
                };
                if let BankMountReadKind::MediaPayload(resource_id) = read.kind {
                    self.completed_media.push_back(resource_id);
                }
                if self.mount.index().is_some() && !self.structured_queued {
                    self.pending
                        .extend(self.mount.mandatory_structured_reads()?);
                    self.structured_queued = true;
                }
                if self.structured_queued
                    && self.pending.is_empty()
                    && self.active.is_empty()
                    && self.mount.mandatory_structured_ready()?
                {
                    // Parse every structured table before making Ready observable.
                    self.stage = BankLoadingStage::DecodingMetadata;
                    self.mount.load_metadata()?;
                    self.stage = BankLoadingStage::PreparingPlugins;
                    self.status = IoBankMountStatus::Ready;
                    self.stage = BankLoadingStage::Ready;
                }
            }
            IoCompletion::LateGenerationDiscarded => {}
            IoCompletion::Canceled => self.status = IoBankMountStatus::Canceled,
            IoCompletion::IoError => self.status = IoBankMountStatus::IoError,
        }
        self.pump(scheduler)
    }

    pub fn cancel(&mut self, scheduler: &mut IoScheduler) -> AuraliaResult<Vec<RuntimeHandle>> {
        if !matches!(
            self.status,
            IoBankMountStatus::Loading | IoBankMountStatus::Ready
        ) {
            return Ok(Vec::new());
        }
        if self.status == IoBankMountStatus::Loading {
            self.status = IoBankMountStatus::Canceled;
        }
        self.generation = self.generation.wrapping_add(1).max(1);
        self.pending.clear();
        self.completed_media.clear();
        let handles = self
            .active
            .keys()
            .copied()
            .map(RuntimeHandle)
            .collect::<Vec<_>>();
        for handle in &handles {
            scheduler.cancel(*handle)?;
        }
        Ok(handles)
    }

    pub fn metadata(&self) -> AuraliaResult<LoadedBankMetadata> {
        if self.status != IoBankMountStatus::Ready {
            return Err(AuraliaError::InvalidArgument(
                "I/O-backed Bank mount is not ready".into(),
            ));
        }
        self.mount.load_metadata()
    }

    pub fn outstanding(&self) -> usize {
        self.active.len()
    }

    pub fn request_media(&mut self, resource_id: crate::ids::ResourceId) -> AuraliaResult<()> {
        if self.status != IoBankMountStatus::Ready {
            return Err(AuraliaError::InvalidArgument(
                "Bank metadata must be ready before media preparation".into(),
            ));
        }
        let read = self.mount.media_read(resource_id)?;
        if self
            .pending
            .iter()
            .chain(self.active.values())
            .any(|candidate| candidate.kind == read.kind)
        {
            return Ok(());
        }
        self.pending.push_back(read);
        Ok(())
    }

    pub fn take_completed_media(&mut self) -> AuraliaResult<Option<crate::runtime::PcmMedia>> {
        let Some(resource_id) = self.completed_media.pop_front() else {
            return Ok(None);
        };
        let metadata = self.mount.load_metadata()?;
        let descriptor = metadata
            .program
            .media
            .iter()
            .find(|descriptor| descriptor.resource_id == resource_id)
            .cloned()
            .ok_or_else(|| AuraliaError::InvalidBank("MediaDescriptor missing".into()))?;
        let entry = self
            .mount
            .index()
            .and_then(|index| {
                index
                    .entries
                    .iter()
                    .find(|entry| entry.resource_id == resource_id)
            })
            .cloned()
            .ok_or_else(|| AuraliaError::InvalidBank("media TOC entry missing".into()))?;
        let bytes = self
            .mount
            .take_media_payload(resource_id)
            .ok_or_else(|| AuraliaError::Internal("completed media payload missing".into()))?;
        decode_media_payload(&descriptor, &entry, &bytes).map(Some)
    }
}

impl IoBankMount {
    pub fn new(supported_features: Option<BTreeSet<u32>>) -> Self {
        Self {
            supported_features: supported_features.unwrap_or_else(core_supported_features),
            header: None,
            plan: None,
            toc: None,
            manifest: None,
            index: None,
            structured_payloads: std::collections::BTreeMap::new(),
            media_payloads: std::collections::BTreeMap::new(),
        }
    }

    pub fn initial_read(&self) -> BankMountRead {
        BankMountRead {
            kind: BankMountReadKind::Header,
            offset: 0,
            size: HEADER_SIZE as u32,
        }
    }

    pub fn accept(
        &mut self,
        kind: BankMountReadKind,
        bytes: Vec<u8>,
    ) -> AuraliaResult<Vec<BankMountRead>> {
        match kind {
            BankMountReadKind::Header => {
                if self.header.is_some() || bytes.len() != HEADER_SIZE {
                    return Err(AuraliaError::InvalidArgument(
                        "duplicate/wrong-size Bank header completion".into(),
                    ));
                }
                let plan = BankReadPlan::from_header(&bytes)?;
                let toc_size = u32::try_from(plan.toc_size)
                    .map_err(|_| AuraliaError::ResourceExhausted("Bank TOC range"))?;
                let manifest_size = u32::try_from(plan.manifest_size)
                    .map_err(|_| AuraliaError::ResourceExhausted("Bank Manifest range"))?;
                self.header = Some(bytes);
                self.plan = Some(plan);
                return Ok(vec![
                    BankMountRead {
                        kind: BankMountReadKind::Toc,
                        offset: plan.toc_offset,
                        size: toc_size,
                    },
                    BankMountRead {
                        kind: BankMountReadKind::Manifest,
                        offset: plan.manifest_offset,
                        size: manifest_size,
                    },
                ]);
            }
            BankMountReadKind::Toc => {
                let plan = self.plan.ok_or_else(|| {
                    AuraliaError::InvalidArgument("TOC completed before header".into())
                })?;
                if self.toc.is_some() || bytes.len() as u64 != plan.toc_size {
                    return Err(AuraliaError::InvalidArgument(
                        "duplicate/wrong-size Bank TOC completion".into(),
                    ));
                }
                self.toc = Some(bytes);
            }
            BankMountReadKind::Manifest => {
                let plan = self.plan.ok_or_else(|| {
                    AuraliaError::InvalidArgument("Manifest completed before header".into())
                })?;
                if self.manifest.is_some() || bytes.len() as u64 != plan.manifest_size {
                    return Err(AuraliaError::InvalidArgument(
                        "duplicate/wrong-size Bank Manifest completion".into(),
                    ));
                }
                self.manifest = Some(bytes);
            }
            BankMountReadKind::StructuredPayload(resource_id) => {
                let index = self.index.as_ref().ok_or_else(|| {
                    AuraliaError::InvalidArgument(
                        "structured payload completed before index".into(),
                    )
                })?;
                let entry = index
                    .entries
                    .iter()
                    .find(|entry| entry.resource_id == resource_id)
                    .ok_or_else(|| AuraliaError::InvalidBank("payload absent from TOC".into()))?;
                if bytes.len() as u64 != entry.stored_size
                    || Sha256::digest(&bytes)[..] != entry.sha256
                    || self.structured_payloads.contains_key(&resource_id)
                {
                    return Err(AuraliaError::InvalidBank(
                        "structured payload size/hash/identity mismatch".into(),
                    ));
                }
                self.structured_payloads.insert(resource_id, bytes);
                return Ok(Vec::new());
            }
            BankMountReadKind::MediaPayload(resource_id) => {
                let index = self.index.as_ref().ok_or_else(|| {
                    AuraliaError::InvalidArgument("media completed before index".into())
                })?;
                let entry = index
                    .entries
                    .iter()
                    .find(|entry| {
                        entry.resource_id == resource_id
                            && entry.resource_type == ResourceType::Media
                    })
                    .ok_or_else(|| AuraliaError::InvalidBank("media absent from TOC".into()))?;
                if bytes.len() as u64 != entry.stored_size
                    || Sha256::digest(&bytes)[..] != entry.sha256
                    || self.media_payloads.contains_key(&resource_id)
                {
                    return Err(AuraliaError::InvalidBank(
                        "media payload size/hash/identity mismatch".into(),
                    ));
                }
                self.media_payloads.insert(resource_id, bytes);
                return Ok(Vec::new());
            }
        }
        if self.index.is_none() {
            if let (Some(header), Some(toc), Some(manifest)) =
                (&self.header, &self.toc, &self.manifest)
            {
                self.index = Some(parse_bank_index(
                    header,
                    toc,
                    manifest,
                    &self.supported_features,
                )?);
            }
        }
        Ok(Vec::new())
    }

    pub fn index(&self) -> Option<&BankIndex> {
        self.index.as_ref()
    }

    pub fn mandatory_structured_reads(&self) -> AuraliaResult<Vec<BankMountRead>> {
        let index = self
            .index
            .as_ref()
            .ok_or_else(|| AuraliaError::InvalidArgument("Bank index is not ready".into()))?;
        index
            .entries
            .iter()
            .filter(|entry| {
                !matches!(
                    entry.resource_type,
                    ResourceType::Manifest
                        | ResourceType::Media
                        | ResourceType::ImportedEventStream
                        | ResourceType::DebugSymbols
                        | ResourceType::Signature
                )
            })
            .map(|entry| {
                Ok(BankMountRead {
                    kind: BankMountReadKind::StructuredPayload(entry.resource_id),
                    offset: entry.payload_offset,
                    size: u32::try_from(entry.stored_size).map_err(|_| {
                        AuraliaError::ResourceExhausted("structured Bank payload range")
                    })?,
                })
            })
            .collect()
    }

    pub fn structured_payloads(
        &self,
    ) -> &std::collections::BTreeMap<crate::ids::ResourceId, Vec<u8>> {
        &self.structured_payloads
    }

    pub fn mandatory_structured_ready(&self) -> AuraliaResult<bool> {
        Ok(self
            .mandatory_structured_reads()?
            .iter()
            .all(|read| match read.kind {
                BankMountReadKind::StructuredPayload(resource_id) => {
                    self.structured_payloads.contains_key(&resource_id)
                }
                _ => false,
            }))
    }

    pub fn load_metadata(&self) -> AuraliaResult<LoadedBankMetadata> {
        if !self.mandatory_structured_ready()? {
            return Err(AuraliaError::InvalidArgument(
                "mandatory Bank payloads are not ready".into(),
            ));
        }
        load_bank_metadata(
            self.index
                .as_ref()
                .ok_or_else(|| AuraliaError::InvalidArgument("Bank index is not ready".into()))?,
            &self.structured_payloads,
        )
    }

    pub fn media_read(&self, resource_id: crate::ids::ResourceId) -> AuraliaResult<BankMountRead> {
        let entry = self
            .index
            .as_ref()
            .ok_or_else(|| AuraliaError::InvalidArgument("Bank index is not ready".into()))?
            .entries
            .iter()
            .find(|entry| {
                entry.resource_id == resource_id && entry.resource_type == ResourceType::Media
            })
            .ok_or_else(|| AuraliaError::InvalidBank("media absent from TOC".into()))?;
        Ok(BankMountRead {
            kind: BankMountReadKind::MediaPayload(resource_id),
            offset: entry.payload_offset,
            size: u32::try_from(entry.stored_size)
                .map_err(|_| AuraliaError::ResourceExhausted("media Bank payload range"))?,
        })
    }

    pub fn take_media_payload(&mut self, resource_id: crate::ids::ResourceId) -> Option<Vec<u8>> {
        self.media_payloads.remove(&resource_id)
    }
}

impl IoScheduler {
    pub fn new(max_requests: u32, alignment: IoAlignment) -> AuraliaResult<Self> {
        if max_requests == 0 {
            return Err(AuraliaError::InvalidArgument(
                "max_io_requests must be non-zero".into(),
            ));
        }
        Ok(Self {
            alignment: alignment.normalized()?,
            requests: HandlePool::with_capacity(max_requests),
        })
    }

    pub fn begin(
        &mut self,
        stream_generation: u64,
        logical_offset: u64,
        logical_size: u32,
    ) -> AuraliaResult<PhysicalRead> {
        if logical_size == 0 {
            return Err(AuraliaError::InvalidArgument(
                "I/O read size must be non-zero".into(),
            ));
        }
        let offset_mask = self.alignment.offset as u64 - 1;
        let physical_offset = logical_offset & !offset_mask;
        let prefix = u32::try_from(logical_offset - physical_offset)
            .map_err(|_| AuraliaError::ResourceExhausted("I/O prefix"))?;
        let unaligned_size = prefix
            .checked_add(logical_size)
            .ok_or(AuraliaError::ResourceExhausted("I/O read size"))?;
        let size_mask = self.alignment.size - 1;
        let physical_size = unaligned_size
            .checked_add(size_mask)
            .map(|value| value & !size_mask)
            .ok_or(AuraliaError::ResourceExhausted("I/O aligned size"))?;
        let request = Request {
            stream_generation,
            logical_offset,
            logical_size,
            prefix,
            _canceled: false,
            storage: AlignedBuffer::new(physical_size as usize, self.alignment.destination)?,
        };
        let handle = self.requests.insert(request)?;
        let request = self.requests.get_mut(handle)?;
        Ok(PhysicalRead {
            request: handle,
            offset: physical_offset,
            size: physical_size,
            destination: request.storage.as_mut_ptr(self.alignment.destination),
        })
    }

    pub fn cancel(&mut self, request: RuntimeHandle) -> AuraliaResult<()> {
        self.requests.get_mut(request)?._canceled = true;
        Ok(())
    }

    pub fn complete(
        &mut self,
        request: RuntimeHandle,
        result: IoCompletionResult,
        bytes_read: u32,
        current_stream_generation: u64,
    ) -> AuraliaResult<IoCompletion> {
        let request = self.requests.remove(request)?;
        if bytes_read as usize > request.storage.byte_len {
            return Err(AuraliaError::InvalidArgument(
                "provider completed beyond requested size".into(),
            ));
        }
        if request.stream_generation != current_stream_generation {
            return Ok(IoCompletion::LateGenerationDiscarded);
        }
        match result {
            IoCompletionResult::Canceled => Ok(IoCompletion::Canceled),
            IoCompletionResult::IoError => Ok(IoCompletion::IoError),
            IoCompletionResult::Ok => {
                let logical_end = request.prefix as usize + request.logical_size as usize;
                if (bytes_read as usize) < logical_end {
                    return Ok(IoCompletion::IoError);
                }
                let bytes = request.storage.bytes(self.alignment.destination)
                    [request.prefix as usize..logical_end]
                    .to_vec();
                Ok(IoCompletion::Data {
                    logical_offset: request.logical_offset,
                    bytes,
                })
            }
        }
    }

    pub fn outstanding(&self) -> usize {
        self.requests.len()
    }

    pub fn capacity(&self) -> usize {
        self.requests.capacity()
    }
}

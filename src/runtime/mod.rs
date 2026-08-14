use crate::{
    attenuation::{AttenuationRecord, distance_mm},
    error::{AuraliaError, AuraliaResult, Diagnostic, DiagnosticClass, Severity},
    ids::{HandlePool, NodeIndex, ResourceId, RuntimeHandle},
    ir::{
        Action, BindingInterpolation, BindingPoint, BindingTargetKind, BiquadKind, BlendCurve,
        BuiltinDsp, ControlKind, ControlValue, ControlValueType, DspProcessor, EventDefinition,
        LimitPolicy, NodePayload, PluginAbi, PluginModule, Program, RandomMode, SendKind,
        SnapshotDefinition,
    },
    property::{EffectiveBreakdown, PropertyId, PropertySet, PropertyValue, SnapshotModifier},
    random::{RandomSelector, event_seed, node_seed},
    time::TimeTick,
    wasm::{WasmEvent, WasmPluginInstance, WasmPluginKind, WasmTransportState},
    webclap_runtime::{WebClapEvent, WebClapInstance, WebClapKind},
};
use crossbeam_queue::ArrayQueue;
use serde::{Deserialize, Serialize};
use std::{
    collections::{BTreeMap, BTreeSet},
    sync::{
        Arc, Mutex, Weak,
        atomic::{AtomicBool, AtomicU32, AtomicU64, Ordering},
    },
};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum OutputLayout {
    Mono,
    Stereo,
    Surround51,
    Surround71,
    Surround714,
}
impl OutputLayout {
    pub fn channels(self) -> usize {
        match self {
            Self::Mono => 1,
            Self::Stereo => 2,
            Self::Surround51 => 6,
            Self::Surround71 => 8,
            Self::Surround714 => 12,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct SpatialTransform {
    pub position: [f32; 3],
    pub orientation: [f32; 4],
}

impl Default for SpatialTransform {
    fn default() -> Self {
        Self {
            position: [0.0; 3],
            orientation: [0.0, 0.0, 0.0, 1.0],
        }
    }
}

impl SpatialTransform {
    pub fn normalized(self) -> AuraliaResult<Self> {
        if self
            .position
            .iter()
            .chain(self.orientation.iter())
            .any(|value| !value.is_finite())
        {
            return Err(AuraliaError::InvalidArgument(
                "spatial transform contains NaN/Inf".into(),
            ));
        }
        let length = self
            .orientation
            .iter()
            .map(|value| value * value)
            .sum::<f32>()
            .sqrt();
        if length <= 1e-6 {
            return Err(AuraliaError::InvalidArgument(
                "spatial orientation quaternion is zero".into(),
            ));
        }
        Ok(Self {
            position: self.position,
            orientation: self.orientation.map(|value| value / length),
        })
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct RuntimeConfig {
    pub sample_rate: u32,
    pub max_block_frames: u32,
    pub output_layout: OutputLayout,
    pub max_bank_handles: u32,
    pub max_scope_handles: u32,
    pub max_event_instances: u32,
    pub max_logical_voices: u32,
    pub max_physical_voices: u32,
    pub max_snapshot_instances: u32,
    pub max_actions_per_block: u32,
    pub command_queue_capacity: u32,
    pub callback_queue_capacity: u32,
    pub critical_callback_capacity: u32,
    pub diagnostic_queue_capacity: u32,
    pub profiler_queue_capacity: u32,
    pub max_io_requests: u32,
    pub random_seed: u64,
    pub steal_declick_ms: f32,
    pub max_mixer_buses: u32,
}
impl Default for RuntimeConfig {
    fn default() -> Self {
        Self {
            sample_rate: 48_000,
            max_block_frames: 1024,
            output_layout: OutputLayout::Stereo,
            max_bank_handles: 64,
            max_scope_handles: 256,
            max_event_instances: 1024,
            max_logical_voices: 4096,
            max_physical_voices: 256,
            max_snapshot_instances: 256,
            max_actions_per_block: 4096,
            command_queue_capacity: 4096,
            callback_queue_capacity: 4096,
            critical_callback_capacity: 2048,
            diagnostic_queue_capacity: 2048,
            profiler_queue_capacity: 8192,
            max_io_requests: 256,
            random_seed: 0,
            steal_declick_ms: 2.0,
            max_mixer_buses: 512,
        }
    }
}
impl RuntimeConfig {
    pub fn validate(&self) -> AuraliaResult<()> {
        if !(8_000..=384_000).contains(&self.sample_rate) {
            return Err(AuraliaError::InvalidArgument(
                "sample rate outside 8k..384k".into(),
            ));
        }
        if self.max_block_frames == 0
            || self.command_queue_capacity < 1024
            || self.max_actions_per_block == 0
        {
            return Err(AuraliaError::InvalidArgument(
                "invalid block/command capacity".into(),
            ));
        }
        let critical_min = self.max_event_instances as u64
            + self.max_snapshot_instances as u64
            + self.max_bank_handles as u64;
        if (self.critical_callback_capacity as u64) < critical_min {
            return Err(AuraliaError::InvalidArgument(format!(
                "critical callback capacity must be >= {critical_min}"
            )));
        }
        if !(0.0..=10.0).contains(&self.steal_declick_ms) {
            return Err(AuraliaError::InvalidArgument(
                "de-click must be 0..10 ms".into(),
            ));
        }
        Ok(())
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum CallbackType {
    EventStarted,
    EventFinished,
    Marker,
    User,
    Trigger,
    BankFreed,
    SnapshotFinished,
    ExternalReleased,
}
#[derive(Debug, Clone, Copy, Serialize, Deserialize)]
pub struct CallbackRecord {
    pub struct_size: u32,
    pub callback_type: CallbackType,
    pub runtime_sample_time: u64,
    pub handle: RuntimeHandle,
    pub resource_id: ResourceId,
    pub marker_or_user_id: u32,
    pub flags: u32,
    pub user_data: u64,
}
impl CallbackRecord {
    pub const STRUCT_SIZE: u32 = 64;
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[repr(u8)]
pub enum EventState {
    Prepared,
    Scheduled,
    Active,
    Paused,
    Releasing,
    Finished,
    FinishedBeforeAudible,
}
impl EventState {
    fn from_u8(value: u8) -> Option<Self> {
        Some(match value {
            0 => Self::Prepared,
            1 => Self::Scheduled,
            2 => Self::Active,
            3 => Self::Paused,
            4 => Self::Releasing,
            5 => Self::Finished,
            6 => Self::FinishedBeforeAudible,
            _ => return None,
        })
    }
}
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum LogicalVoiceState {
    Physical,
    Virtual,
    Releasing,
    FinishedBeforeAudible,
}
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum VoiceDecisionKind {
    Reject,
    Kill,
    Virtualize,
    Promote,
}
#[derive(Debug, Clone, Copy, Serialize, Deserialize)]
pub struct VoiceDecision {
    pub runtime_sample_time: u64,
    pub kind: VoiceDecisionKind,
    pub reason: u32,
    pub victim: ResourceId,
    pub winner: ResourceId,
    pub victim_handle: RuntimeHandle,
    pub winner_handle: RuntimeHandle,
    pub victim_priority: u8,
    pub winner_priority: u8,
    pub victim_audibility_q8: i32,
    pub winner_audibility_q8: i32,
    pub victim_start: u64,
    pub winner_start: u64,
    pub victim_serial: u64,
    pub winner_serial: u64,
}

#[derive(Debug, Clone)]
pub struct PcmMedia {
    pub resource_id: ResourceId,
    pub sample_rate: u32,
    pub channels: u16,
    pub frames: Arc<[f32]>,
}
impl PcmMedia {
    pub fn validate(&self) -> AuraliaResult<()> {
        if self.sample_rate == 0
            || self.channels == 0
            || self.frames.len() % self.channels as usize != 0
            || self.frames.iter().any(|v| !v.is_finite())
        {
            return Err(AuraliaError::InvalidArgument("invalid PCM media".into()));
        }
        Ok(())
    }
    pub fn frame_count(&self) -> u64 {
        (self.frames.len() / self.channels as usize) as u64
    }
}

#[derive(Debug)]
struct BankGeneration {
    logical_id: ResourceId,
    project_namespace: [u8; 16],
    dependencies: Arc<[ResourceId]>,
    generation: u64,
    mount_priority: i32,
    mount_serial: u64,
    program: Arc<Program>,
    media: Mutex<Vec<Option<PcmMedia>>>,
    plugin_modules: Arc<[PluginModule]>,
}
#[derive(Debug)]
struct BankControl {
    generation: Option<Arc<BankGeneration>>,
    retired: bool,
}
#[derive(Debug)]
struct RetiredPublish {
    handle: RuntimeHandle,
    generation: Arc<BankGeneration>,
}
#[derive(Debug)]
enum PreparedControl {
    Prepared(PreparedData),
    Started(Arc<SealedEvent>),
}
#[derive(Debug, Clone)]
struct PreparedData {
    bank: Arc<BankGeneration>,
    event: ResourceId,
    parameters: BTreeMap<ResourceId, f32>,
    parameter_origins: BTreeMap<ResourceId, ParameterOrigin>,
    parameter_overrides: BTreeSet<ResourceId>,
    switches: BTreeMap<ResourceId, u32>,
    locale: String,
    external: BTreeMap<ResourceId, ExternalBinding>,
    user_data: u64,
    scope: Option<RuntimeHandle>,
    scope_chain: Arc<[RuntimeHandle]>,
    resolver: Arc<[Arc<BankGeneration>]>,
    spatial: SpatialTransform,
}
#[derive(Debug)]
struct SealedEvent {
    handle: RuntimeHandle,
    bank: Arc<BankGeneration>,
    event: EventDefinition,
    voices: Vec<VoicePlan>,
    user_data: u64,
    duration_hint: Option<TimeTick>,
    categories: Arc<[ResourceId]>,
    scheduled_at: u64,
    scope: Option<RuntimeHandle>,
    scope_chain: Arc<[RuntimeHandle]>,
    locale: Arc<str>,
    _resolver: Arc<[Arc<BankGeneration>]>,
    spatial: SpatialTransform,
    cues: Vec<ScheduledCue>,
    seekable: bool,
    serial: u64,
}

#[derive(Debug, Clone)]
struct ScheduledCue {
    sample_offset: u64,
    source_node: u32,
    insertion_serial: u64,
    kind: CueKind,
}

#[derive(Debug, Clone)]
enum CueKind {
    Marker(u32),
    User(u32),
    Trigger(u32),
    Action(Action),
    ApplySnapshot {
        handle: RuntimeHandle,
        definition: SnapshotDefinition,
        target_weight: f32,
        fade: TimeTick,
        activation_serial: u64,
    },
}

#[derive(Debug, Clone)]
struct AuthoredCue {
    tick: TimeTick,
    source_node: u32,
    insertion_serial: u64,
    kind: CueKind,
}
#[derive(Debug, Clone)]
struct VoicePlan {
    resource_id: ResourceId,
    media: PcmMedia,
    gain: f32,
    pitch_semitone: f32,
    bus: ResourceId,
    priority: u8,
    categories: Arc<[ResourceId]>,
    start_delay: TimeTick,
    start_frame: u64,
    end_frame: u64,
    loop_range: Option<(u64, u64)>,
    external_owner: Option<Arc<ExternalGeneration>>,
    external_stream: Option<Arc<ExternalAudioStream>>,
    external_wait: Option<(ResourceId, TimeTick)>,
    spatialized: bool,
    attenuation: Option<AttenuationRecord>,
    blend_bindings: Vec<BlendVoiceBinding>,
    core_bindings: Vec<CorePropertyBindingState>,
    event_resource: Option<ResourceId>,
    plugin: Option<PluginVoicePlan>,
}

#[derive(Debug, Clone)]
struct PluginVoicePlan {
    resource_id: ResourceId,
    module: Arc<[u8]>,
    kind: WasmPluginKind,
    abi: PluginAbi,
    max_tail_samples: u64,
    parameters: Arc<[PluginVoiceParameter]>,
    parameter_bindings: Arc<[PluginParameterBindingState]>,
    event_streams: Arc<[Arc<ExternalEventStream>]>,
    output_event_streams: Arc<[Arc<ExternalEventStream>]>,
    _owners: Arc<[Arc<ExternalGeneration>]>,
}

#[derive(Debug, Clone, Copy)]
struct PluginVoiceParameter {
    parameter_id: u32,
    default_value: f32,
}

#[derive(Debug, Clone, Copy)]
struct PluginParameterState {
    parameter_id: u32,
    default_value: f32,
    last_sent: f32,
    initialized: bool,
}

#[derive(Debug, Clone, Copy)]
struct OrderedWasmEvent {
    event: WasmEvent,
    insertion_serial: u64,
}

#[derive(Debug, Clone)]
struct PluginParameterBindingState {
    source: ResourceId,
    target_parameter: u32,
    points: Arc<[BindingPoint]>,
    interpolation: BindingInterpolation,
    current_source: f32,
    origin: ParameterOrigin,
}

#[derive(Debug, Clone)]
struct CorePropertyBindingState {
    source: ResourceId,
    property: PropertyId,
    points: Arc<[BindingPoint]>,
    interpolation: BindingInterpolation,
    current_source: f32,
    value: f32,
    origin: ParameterOrigin,
}

#[derive(Debug)]
struct PreparedVoicePlan {
    plan: VoicePlan,
    plugin: Option<PluginVoiceRuntime>,
}

#[derive(Debug)]
struct PluginVoiceRuntime {
    resource_id: ResourceId,
    instance: PluginVoiceInstance,
    output_planar: Vec<f32>,
    webclap_output_interleaved: Vec<f32>,
    webclap_events: Vec<WebClapEvent>,
    input_events: Vec<WasmEvent>,
    ordered_input_events: Vec<OrderedWasmEvent>,
    output_events: Vec<WasmEvent>,
    pending_events: Vec<ExternalEventPacket>,
    parameters: Vec<PluginParameterState>,
    parameter_bindings: Vec<PluginParameterBindingState>,
    event_streams: Arc<[Arc<ExternalEventStream>]>,
    output_event_streams: Arc<[Arc<ExternalEventStream>]>,
    _owners: Arc<[Arc<ExternalGeneration>]>,
    local_sample_time: u64,
    max_tail_samples: u64,
    fault_reported: bool,
}

#[derive(Debug)]
enum PluginVoiceInstance {
    Auralia(WasmPluginInstance),
    WebClap(WebClapInstance),
}

impl PluginVoiceInstance {
    fn kind(&self) -> WasmPluginKind {
        match self {
            Self::Auralia(instance) => instance.kind(),
            Self::WebClap(instance) => match instance.kind() {
                WebClapKind::Effect => WasmPluginKind::AudioEffect,
                WebClapKind::Instrument => WasmPluginKind::Instrument,
                WebClapKind::Generator => WasmPluginKind::AudioGenerator,
            },
        }
    }
}

enum SpawnVoiceResult {
    Spawned,
    Rejected(PreparedVoicePlan),
}

#[derive(Debug, Clone)]
struct BlendVoiceBinding {
    parameter: ResourceId,
    points: Arc<[f32]>,
    point_index: usize,
    curve: BlendCurve,
    release: TimeTick,
    factor: f32,
    current_value: f32,
    origin: ParameterOrigin,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum ParameterOrigin {
    Default,
    Scope(RuntimeHandle),
    Instance,
}

#[derive(Debug)]
struct ControlState {
    banks: HandlePool<BankControl>,
    events: HandlePool<PreparedControl>,
    snapshots: HandlePool<SnapshotControl>,
    scopes: HandlePool<ScopeControl>,
    external_sources: HandlePool<ExternalControl>,
    locale: String,
    mount_serial: u64,
    next_generation: u64,
    project_namespace: Option<[u8; 16]>,
    scheduled_scope_parameters: Vec<ScheduledScopeParameter>,
}
#[derive(Debug)]
struct ScopeControl {
    parent: Option<RuntimeHandle>,
    closing: bool,
    parameters: BTreeMap<ResourceId, f32>,
    switches: BTreeMap<ResourceId, u32>,
}
#[derive(Debug)]
struct ExternalGeneration {
    media: Option<PcmMedia>,
    stream: Option<Arc<ExternalAudioStream>>,
    event_stream: Option<Arc<ExternalEventStream>>,
    user_data: u64,
}
#[derive(Debug)]
struct ExternalControl {
    generation: Arc<ExternalGeneration>,
}
#[derive(Debug, Clone)]
struct ExternalBinding {
    media: Option<PcmMedia>,
    stream: Option<Arc<ExternalAudioStream>>,
    event_stream: Option<Arc<ExternalEventStream>>,
    owner: Option<Arc<ExternalGeneration>>,
}

#[derive(Debug, Clone, Copy)]
struct StreamFrame {
    samples: [f32; 12],
}

#[derive(Debug)]
struct ExternalAudioStream {
    channels: u16,
    frames: ArrayQueue<StreamFrame>,
    closed: AtomicBool,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[repr(u32)]
pub enum ExternalEventTimeDomain {
    RuntimeSampleTime = 1,
    EventLocal = 2,
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct ExternalEventPacket {
    pub time_domain: ExternalEventTimeDomain,
    pub block_start: u64,
    pub block_frames: u32,
    pub event: crate::wasm::WasmEvent,
    pub insertion_serial: u64,
}

#[derive(Debug)]
struct ExternalEventStream {
    events: ArrayQueue<ExternalEventPacket>,
    closed: AtomicBool,
    next_serial: AtomicU64,
}
#[derive(Debug)]
struct SnapshotControl {
    bank: Arc<BankGeneration>,
    resource_id: ResourceId,
    terminal_pending: bool,
}
#[derive(Debug)]
struct Shared {
    config: RuntimeConfig,
    commands: ArrayQueue<Command>,
    callbacks: ArrayQueue<CallbackRecord>,
    critical_callbacks: ArrayQueue<CallbackRecord>,
    diagnostics: ArrayQueue<Diagnostic>,
    decisions: ArrayQueue<VoiceDecision>,
    retired_event_storage: ArrayQueue<RetiredEventStorage>,
    retired_mixers: ArrayQueue<MixerGraph>,
    retired_publish_storage: ArrayQueue<Arc<[RetiredPublish]>>,
    control: Mutex<ControlState>,
    next_event_serial: AtomicU64,
    next_snapshot_serial: AtomicU64,
    next_action_serial: AtomicU64,
    scheduled_action_slots: AtomicU32,
    runtime_sample_time: AtomicU64,
    event_states: Box<[std::sync::atomic::AtomicU8]>,
    event_positions: Box<[AtomicU64]>,
    event_durations: Box<[AtomicU64]>,
}

#[derive(Debug)]
enum Command {
    PublishBank {
        bank: Arc<BankGeneration>,
        mixer: MixerGraph,
        retired: Arc<[RetiredPublish]>,
    },
    RetireBank {
        handle: RuntimeHandle,
        generation: Arc<BankGeneration>,
        mixer: MixerGraph,
    },
    ResetPluginMixer {
        mixer: MixerGraph,
    },
    Start {
        sealed: Arc<SealedEvent>,
        voices: Vec<PreparedVoicePlan>,
        retired_voices: Vec<Voice>,
    },
    Stop {
        handle: RuntimeHandle,
        fade_samples: u64,
    },
    Pause {
        handle: RuntimeHandle,
        pause: bool,
    },
    Seek {
        handle: RuntimeHandle,
        position_samples: u64,
    },
    SetEventParameter {
        handle: RuntimeHandle,
        parameter: ResourceId,
        value: f32,
    },
    SetEventParameterAt {
        handle: RuntimeHandle,
        parameter: ResourceId,
        value: f32,
        runtime_sample_time: u64,
        insertion_serial: u64,
    },
    SetScopeParameter {
        scope: RuntimeHandle,
        parameter: ResourceId,
        value: f32,
    },
    SetScopeParameterAt {
        scope: RuntimeHandle,
        parameter: ResourceId,
        value: f32,
        runtime_sample_time: u64,
        insertion_serial: u64,
    },
    RampEventParameter {
        handle: RuntimeHandle,
        parameter: ResourceId,
        target: f32,
        duration_samples: u64,
        insertion_serial: u64,
    },
    SetTuning {
        resource: ResourceId,
        property: PropertyId,
        value: f32,
    },
    RemoveTuning {
        resource: ResourceId,
        property: PropertyId,
    },
    ClearTuning,
    SetCategoryGain {
        category: ResourceId,
        gain_db: f32,
    },
    SetCategoryPause {
        category: ResourceId,
        paused: bool,
    },
    StopCategory {
        category: ResourceId,
        fade_samples: u64,
    },
    StopScopes {
        scopes: Arc<[RuntimeHandle]>,
    },
    RetireExternal {
        handle: RuntimeHandle,
        generation: Weak<ExternalGeneration>,
        user_data: u64,
    },
    BindExternal {
        event: RuntimeHandle,
        slot: ResourceId,
        binding: ExternalBinding,
    },
    ApplySnapshot {
        handle: RuntimeHandle,
        definition: SnapshotDefinition,
        target_weight: f32,
        fade_samples: u64,
        activation_serial: u64,
    },
    SetSnapshotWeight {
        handle: RuntimeHandle,
        target_weight: f32,
        fade_samples: u64,
        releasing: bool,
    },
    SetListenerSpatial(SpatialTransform),
    SetEventSpatial {
        handle: RuntimeHandle,
        transform: SpatialTransform,
    },
}

#[derive(Clone, Debug)]
pub struct RuntimeControl {
    shared: Arc<Shared>,
}
impl RuntimeControl {
    pub fn mount_program(
        &self,
        logical_id: ResourceId,
        mount_priority: i32,
        program: Program,
        media: Vec<PcmMedia>,
    ) -> AuraliaResult<RuntimeHandle> {
        self.mount_program_with_metadata_and_plugins(
            logical_id,
            [0; 16],
            Vec::new(),
            mount_priority,
            program,
            media,
            Vec::new(),
        )
    }
    pub fn mount_program_with_plugins(
        &self,
        logical_id: ResourceId,
        mount_priority: i32,
        program: Program,
        media: Vec<PcmMedia>,
        plugin_modules: Vec<PluginModule>,
    ) -> AuraliaResult<RuntimeHandle> {
        self.mount_program_with_metadata_and_plugins(
            logical_id,
            [0; 16],
            Vec::new(),
            mount_priority,
            program,
            media,
            plugin_modules,
        )
    }
    pub fn mount_program_with_metadata(
        &self,
        logical_id: ResourceId,
        project_namespace: [u8; 16],
        dependencies: Vec<ResourceId>,
        mount_priority: i32,
        program: Program,
        media: Vec<PcmMedia>,
    ) -> AuraliaResult<RuntimeHandle> {
        self.mount_program_with_metadata_and_plugins(
            logical_id,
            project_namespace,
            dependencies,
            mount_priority,
            program,
            media,
            Vec::new(),
        )
    }
    pub fn mount_program_with_metadata_and_plugins(
        &self,
        logical_id: ResourceId,
        project_namespace: [u8; 16],
        dependencies: Vec<ResourceId>,
        mount_priority: i32,
        program: Program,
        media: Vec<PcmMedia>,
        plugin_modules: Vec<PluginModule>,
    ) -> AuraliaResult<RuntimeHandle> {
        self.mount_program_internal(
            logical_id,
            project_namespace,
            dependencies,
            mount_priority,
            program,
            media,
            plugin_modules,
            true,
        )
    }

    /// Publishes structured Bank metadata without forcing Stream media payloads to be resident.
    /// Playback remains unprepared until the required media backing is supplied by the I/O layer.
    pub fn mount_program_metadata_only(
        &self,
        logical_id: ResourceId,
        project_namespace: [u8; 16],
        dependencies: Vec<ResourceId>,
        mount_priority: i32,
        program: Program,
    ) -> AuraliaResult<RuntimeHandle> {
        self.mount_program_internal(
            logical_id,
            project_namespace,
            dependencies,
            mount_priority,
            program,
            Vec::new(),
            Vec::new(),
            false,
        )
    }

    pub fn mount_program_metadata_only_with_plugins(
        &self,
        logical_id: ResourceId,
        project_namespace: [u8; 16],
        dependencies: Vec<ResourceId>,
        mount_priority: i32,
        program: Program,
        plugin_modules: Vec<PluginModule>,
    ) -> AuraliaResult<RuntimeHandle> {
        self.mount_program_internal(
            logical_id,
            project_namespace,
            dependencies,
            mount_priority,
            program,
            Vec::new(),
            plugin_modules,
            false,
        )
    }

    fn mount_program_internal(
        &self,
        logical_id: ResourceId,
        project_namespace: [u8; 16],
        dependencies: Vec<ResourceId>,
        mount_priority: i32,
        program: Program,
        media: Vec<PcmMedia>,
        plugin_modules: Vec<PluginModule>,
        require_all_media: bool,
    ) -> AuraliaResult<RuntimeHandle> {
        program.validate()?;
        validate_plugin_module_closure(&program, &plugin_modules)?;
        let mut media_slots = vec![None; program.media.len()];
        for item in media {
            item.validate()?;
            let index = program
                .media
                .iter()
                .position(|descriptor| descriptor.resource_id == item.resource_id)
                .ok_or_else(|| {
                    AuraliaError::InvalidArgument("media has no matching descriptor".into())
                })?;
            let descriptor = &program.media[index];
            if descriptor.sample_rate != item.sample_rate
                || descriptor.channels != item.channels
                || descriptor.decoded_frames != item.frame_count()
                || media_slots[index].is_some()
            {
                return Err(AuraliaError::InvalidArgument(
                    "media payload/descriptor mismatch".into(),
                ));
            }
            media_slots[index] = Some(item);
        }
        if require_all_media && media_slots.iter().any(Option::is_none) {
            return Err(AuraliaError::InvalidArgument(
                "media payload/descriptor count mismatch".into(),
            ));
        }
        let mut state = self
            .shared
            .control
            .lock()
            .map_err(|_| AuraliaError::Internal("control mutex poisoned".into()))?;
        match state.project_namespace {
            Some(existing) if existing != project_namespace => {
                return Err(AuraliaError::InvalidArgument(
                    "mounted Banks belong to different project namespaces".into(),
                ));
            }
            None => state.project_namespace = Some(project_namespace),
            _ => {}
        }
        state.mount_serial += 1;
        state.next_generation += 1;
        let generation = Arc::new(BankGeneration {
            logical_id,
            project_namespace,
            dependencies: dependencies.into(),
            generation: state.next_generation,
            mount_priority,
            mount_serial: state.mount_serial,
            program: Arc::new(program),
            media: Mutex::new(media_slots),
            plugin_modules: plugin_modules.into(),
        });
        let handle = state.banks.insert(BankControl {
            generation: Some(generation.clone()),
            retired: false,
        })?;
        let retired: Vec<_> = state
            .banks_iter()
            .filter_map(|(old_handle, bank)| {
                bank.generation
                    .as_ref()
                    .filter(|old| old_handle != handle && old.logical_id == logical_id)
                    .map(|old| RetiredPublish {
                        handle: old_handle,
                        generation: old.clone(),
                    })
            })
            .collect();
        let banks: Vec<_> = state
            .banks_iter()
            .filter_map(|(_, bank)| bank.generation.clone())
            .filter(|bank| bank.logical_id != logical_id || Arc::ptr_eq(bank, &generation))
            .collect();
        let mixer = build_mixer(&banks, &self.shared.config)?;
        if self
            .shared
            .commands
            .push(Command::PublishBank {
                bank: generation,
                mixer,
                retired: retired
                    .iter()
                    .map(|old| RetiredPublish {
                        handle: old.handle,
                        generation: old.generation.clone(),
                    })
                    .collect(),
            })
            .is_err()
        {
            let _ = state.banks.remove(handle);
            return Err(AuraliaError::QueueFull);
        }
        for old in retired {
            let control = state.banks.get_mut(old.handle)?;
            control.retired = true;
            control.generation = None;
        }
        Ok(handle)
    }
    pub fn bank_supply_media(&self, handle: RuntimeHandle, media: PcmMedia) -> AuraliaResult<()> {
        media.validate()?;
        let state = self
            .shared
            .control
            .lock()
            .map_err(|_| AuraliaError::Internal("control mutex poisoned".into()))?;
        let bank = state.banks.get(handle)?;
        let generation = bank
            .generation
            .as_ref()
            .filter(|_| !bank.retired)
            .ok_or(AuraliaError::InvalidHandle)?;
        let index = generation
            .program
            .media
            .iter()
            .position(|descriptor| descriptor.resource_id == media.resource_id)
            .ok_or_else(|| AuraliaError::InvalidArgument("media is absent from Bank".into()))?;
        let descriptor = &generation.program.media[index];
        if descriptor.sample_rate != media.sample_rate
            || descriptor.channels != media.channels
            || descriptor.decoded_frames != media.frame_count()
        {
            return Err(AuraliaError::InvalidArgument(
                "media payload/descriptor mismatch".into(),
            ));
        }
        generation
            .media
            .lock()
            .map_err(|_| AuraliaError::Internal("Bank media mutex poisoned".into()))?[index] =
            Some(media);
        Ok(())
    }
    pub fn bank_media_ready(&self, handle: RuntimeHandle) -> AuraliaResult<bool> {
        let state = self
            .shared
            .control
            .lock()
            .map_err(|_| AuraliaError::Internal("control mutex poisoned".into()))?;
        let bank = state.banks.get(handle)?;
        let generation = bank
            .generation
            .as_ref()
            .filter(|_| !bank.retired)
            .ok_or(AuraliaError::InvalidHandle)?;
        Ok(generation
            .media
            .lock()
            .map_err(|_| AuraliaError::Internal("Bank media mutex poisoned".into()))?
            .iter()
            .all(Option::is_some))
    }
    pub fn bank_unload(&self, handle: RuntimeHandle) -> AuraliaResult<()> {
        let mut state = self
            .shared
            .control
            .lock()
            .map_err(|_| AuraliaError::Internal("control mutex poisoned".into()))?;
        let generation = state
            .banks
            .get(handle)?
            .generation
            .clone()
            .ok_or(AuraliaError::InvalidHandle)?;
        let banks: Vec<_> = state
            .banks_iter()
            .filter(|(candidate, _)| *candidate != handle)
            .filter_map(|(_, bank)| bank.generation.clone())
            .collect();
        let mixer = build_mixer(&banks, &self.shared.config)?;
        self.shared
            .commands
            .push(Command::RetireBank {
                handle,
                generation,
                mixer,
            })
            .map_err(|_| AuraliaError::QueueFull)?;
        let control = state.banks.get_mut(handle)?;
        control.retired = true;
        control.generation = None;
        Ok(())
    }
    pub fn event_create(
        &self,
        bank_handle: RuntimeHandle,
        event: ResourceId,
    ) -> AuraliaResult<RuntimeHandle> {
        self.event_create_in_scope(bank_handle, event, None)
    }
    pub fn event_create_in_scope(
        &self,
        bank_handle: RuntimeHandle,
        event: ResourceId,
        scope: Option<RuntimeHandle>,
    ) -> AuraliaResult<RuntimeHandle> {
        let mut state = self
            .shared
            .control
            .lock()
            .map_err(|_| AuraliaError::Internal("control mutex poisoned".into()))?;
        let bank = state.banks.get(bank_handle)?;
        let generation = bank
            .generation
            .clone()
            .filter(|_| !bank.retired)
            .ok_or(AuraliaError::InvalidHandle)?;
        if generation.program.event(event).is_none() {
            return Err(AuraliaError::InvalidArgument(
                "event not exported by bank".into(),
            ));
        }
        let resolver = build_resolver_snapshot(&state, &generation)?;
        state.sync_due_scope_parameters(self.shared.runtime_sample_time.load(Ordering::Acquire));
        let (parameters, parameter_origins, switches, scope_chain) =
            if let Some(scope_handle) = scope {
                let mut chain = Vec::new();
                let mut current = Some(scope_handle);
                while let Some(handle) = current {
                    let scope = state.scopes.get(handle)?;
                    if scope.closing {
                        return Err(AuraliaError::InvalidHandle);
                    }
                    chain.push(handle);
                    current = scope.parent;
                    if chain.len() > state.scopes.capacity() {
                        return Err(AuraliaError::Internal("scope parent cycle".into()));
                    }
                }
                let mut parameters = BTreeMap::new();
                let mut parameter_origins = BTreeMap::new();
                let mut switches = BTreeMap::new();
                chain.reverse();
                for handle in &chain {
                    let scope = state.scopes.get(*handle)?;
                    for (parameter, value) in &scope.parameters {
                        parameters.insert(*parameter, *value);
                        parameter_origins.insert(*parameter, ParameterOrigin::Scope(*handle));
                    }
                    switches.extend(scope.switches.iter().map(|(k, v)| (*k, *v)));
                }
                (parameters, parameter_origins, switches, Arc::from(chain))
            } else {
                (
                    BTreeMap::new(),
                    BTreeMap::new(),
                    BTreeMap::new(),
                    Arc::from([]),
                )
            };
        let data = PreparedData {
            bank: generation,
            event,
            parameters,
            parameter_origins,
            parameter_overrides: BTreeSet::new(),
            switches,
            locale: state.locale.clone(),
            external: BTreeMap::new(),
            user_data: 0,
            scope,
            scope_chain,
            resolver,
            spatial: SpatialTransform::default(),
        };
        state
            .events
            .insert(PreparedControl::Prepared(data))
            .inspect(|handle| {
                self.shared.event_states[handle.slot() as usize]
                    .store(EventState::Prepared as u8, Ordering::Release);
                self.shared.event_positions[handle.slot() as usize].store(0, Ordering::Release);
                self.shared.event_durations[handle.slot() as usize]
                    .store(u64::MAX, Ordering::Release);
            })
    }
    pub fn event_create_resolved(
        &self,
        logical_bank: ResourceId,
        event: ResourceId,
    ) -> AuraliaResult<RuntimeHandle> {
        let state = self
            .shared
            .control
            .lock()
            .map_err(|_| AuraliaError::Internal("control mutex poisoned".into()))?;
        let selected = state
            .banks_iter()
            .filter_map(|(handle, bank)| bank.generation.as_ref().map(|bank| (handle, bank)))
            .filter(|(_, bank)| bank.logical_id == logical_bank)
            .max_by_key(|(_, bank)| (bank.mount_priority, bank.mount_serial))
            .map(|(h, _)| h)
            .ok_or_else(|| AuraliaError::InvalidArgument("logical bank not mounted".into()))?;
        drop(state);
        self.event_create(selected, event)
    }
    pub fn event_set_parameter(
        &self,
        handle: RuntimeHandle,
        parameter: ResourceId,
        value: f32,
    ) -> AuraliaResult<()> {
        if !value.is_finite() {
            return Err(AuraliaError::InvalidArgument("parameter is NaN/Inf".into()));
        }
        let mut state = self
            .shared
            .control
            .lock()
            .map_err(|_| AuraliaError::Internal("control mutex poisoned".into()))?;
        match state.events.get_mut(handle)? {
            PreparedControl::Prepared(prepared) => {
                let value = validate_parameter(&prepared.bank, parameter, value)?;
                prepared.parameters.insert(parameter, value);
                prepared
                    .parameter_origins
                    .insert(parameter, ParameterOrigin::Instance);
                prepared.parameter_overrides.insert(parameter);
                Ok(())
            }
            PreparedControl::Started(sealed) => {
                let value = validate_parameter(&sealed.bank, parameter, value)?;
                self.shared
                    .commands
                    .push(Command::SetEventParameter {
                        handle,
                        parameter,
                        value,
                    })
                    .map_err(|_| AuraliaError::QueueFull)
            }
        }
    }
    pub fn event_set_parameter_at(
        &self,
        handle: RuntimeHandle,
        parameter: ResourceId,
        value: f32,
        runtime_sample_time: u64,
    ) -> AuraliaResult<()> {
        if !value.is_finite() {
            return Err(AuraliaError::InvalidArgument("parameter is NaN/Inf".into()));
        }
        let now = self.shared.runtime_sample_time.load(Ordering::Acquire);
        let mut state = self
            .shared
            .control
            .lock()
            .map_err(|_| AuraliaError::Internal("control mutex poisoned".into()))?;
        let (bank, prepared_now) = match state.events.get_mut(handle)? {
            PreparedControl::Prepared(prepared) => {
                let value = validate_parameter(&prepared.bank, parameter, value)?;
                if runtime_sample_time <= now {
                    prepared.parameters.insert(parameter, value);
                    prepared
                        .parameter_origins
                        .insert(parameter, ParameterOrigin::Instance);
                    prepared.parameter_overrides.insert(parameter);
                    return Ok(());
                }
                return Err(AuraliaError::InvalidArgument(
                    "future parameter scheduling requires a Started event".into(),
                ));
            }
            PreparedControl::Started(sealed) => (sealed.bank.clone(), runtime_sample_time <= now),
        };
        let value = validate_parameter(&bank, parameter, value)?;
        if prepared_now {
            return self
                .shared
                .commands
                .push(Command::SetEventParameter {
                    handle,
                    parameter,
                    value,
                })
                .map_err(|_| AuraliaError::QueueFull);
        }
        let insertion_serial = self
            .shared
            .next_action_serial
            .load(Ordering::Relaxed)
            .saturating_add(1);
        self.shared
            .scheduled_action_slots
            .fetch_update(Ordering::AcqRel, Ordering::Acquire, |current| {
                (current < self.shared.config.command_queue_capacity).then_some(current + 1)
            })
            .map_err(|_| AuraliaError::QueueFull)?;
        if self
            .shared
            .commands
            .push(Command::SetEventParameterAt {
                handle,
                parameter,
                value,
                runtime_sample_time,
                insertion_serial,
            })
            .is_err()
        {
            self.shared
                .scheduled_action_slots
                .fetch_sub(1, Ordering::AcqRel);
            return Err(AuraliaError::QueueFull);
        }
        self.shared
            .next_action_serial
            .store(insertion_serial, Ordering::Relaxed);
        Ok(())
    }
    pub fn event_ramp_parameter(
        &self,
        handle: RuntimeHandle,
        parameter: ResourceId,
        target: f32,
        duration: TimeTick,
    ) -> AuraliaResult<()> {
        if duration.0 == 0 {
            return self.event_set_parameter(handle, parameter, target);
        }
        if !target.is_finite() {
            return Err(AuraliaError::InvalidArgument("parameter is NaN/Inf".into()));
        }
        let duration_samples = duration.to_runtime_samples(self.shared.config.sample_rate)?;
        if duration_samples == 0 {
            return self.event_set_parameter(handle, parameter, target);
        }
        let state = self
            .shared
            .control
            .lock()
            .map_err(|_| AuraliaError::Internal("control mutex poisoned".into()))?;
        let sealed = match state.events.get(handle)? {
            PreparedControl::Started(sealed) => sealed,
            PreparedControl::Prepared(_) => {
                return Err(AuraliaError::InvalidArgument(
                    "parameter ramp requires a Started event".into(),
                ));
            }
        };
        let target = validate_parameter(&sealed.bank, parameter, target)?;
        let insertion_serial = self
            .shared
            .next_action_serial
            .load(Ordering::Relaxed)
            .saturating_add(1);
        self.shared
            .scheduled_action_slots
            .fetch_update(Ordering::AcqRel, Ordering::Acquire, |current| {
                (current < self.shared.config.command_queue_capacity).then_some(current + 1)
            })
            .map_err(|_| AuraliaError::QueueFull)?;
        if self
            .shared
            .commands
            .push(Command::RampEventParameter {
                handle,
                parameter,
                target,
                duration_samples,
                insertion_serial,
            })
            .is_err()
        {
            self.shared
                .scheduled_action_slots
                .fetch_sub(1, Ordering::AcqRel);
            return Err(AuraliaError::QueueFull);
        }
        self.shared
            .next_action_serial
            .store(insertion_serial, Ordering::Relaxed);
        Ok(())
    }
    pub fn event_set_switch(
        &self,
        handle: RuntimeHandle,
        switch: ResourceId,
        value: u32,
    ) -> AuraliaResult<()> {
        self.with_prepared(handle, |p| {
            validate_discrete_control(&p.bank, switch, value, false)?;
            p.switches.insert(switch, value);
            Ok(())
        })
    }
    pub fn event_set_state(
        &self,
        handle: RuntimeHandle,
        state_id: ResourceId,
        value: u32,
    ) -> AuraliaResult<()> {
        self.with_prepared(handle, |p| {
            validate_discrete_control(&p.bank, state_id, value, true)?;
            p.switches.insert(state_id, value);
            Ok(())
        })
    }
    pub fn event_bind_external_pcm(
        &self,
        handle: RuntimeHandle,
        slot: ResourceId,
        media: PcmMedia,
    ) -> AuraliaResult<()> {
        media.validate()?;
        self.with_prepared(handle, |p| {
            p.external.insert(
                slot,
                ExternalBinding {
                    media: Some(media),
                    stream: None,
                    event_stream: None,
                    owner: None,
                },
            );
            Ok(())
        })
    }
    pub fn external_source_create_pcm(
        &self,
        media: PcmMedia,
        user_data: u64,
    ) -> AuraliaResult<RuntimeHandle> {
        media.validate()?;
        self.shared
            .control
            .lock()
            .map_err(|_| AuraliaError::Internal("control mutex poisoned".into()))?
            .external_sources
            .insert(ExternalControl {
                generation: Arc::new(ExternalGeneration {
                    media: Some(media),
                    stream: None,
                    event_stream: None,
                    user_data,
                }),
            })
    }
    pub fn external_source_create_audio_stream(
        &self,
        sample_rate: u32,
        channels: u16,
        capacity_frames: u32,
        user_data: u64,
    ) -> AuraliaResult<RuntimeHandle> {
        if sample_rate != self.shared.config.sample_rate
            || channels == 0
            || channels > 12
            || capacity_frames == 0
        {
            return Err(AuraliaError::InvalidArgument(
                "AudioStream requires Runtime sample rate, 1..12 channels and non-zero capacity"
                    .into(),
            ));
        }
        let stream = Arc::new(ExternalAudioStream {
            channels,
            frames: ArrayQueue::new(capacity_frames as usize),
            closed: AtomicBool::new(false),
        });
        let placeholder = PcmMedia {
            resource_id: ResourceId::ZERO,
            sample_rate,
            channels,
            frames: Arc::from(vec![0.0; channels as usize]),
        };
        self.shared
            .control
            .lock()
            .map_err(|_| AuraliaError::Internal("control mutex poisoned".into()))?
            .external_sources
            .insert(ExternalControl {
                generation: Arc::new(ExternalGeneration {
                    media: Some(placeholder),
                    stream: Some(stream),
                    event_stream: None,
                    user_data,
                }),
            })
    }
    pub fn external_audio_stream_write(
        &self,
        handle: RuntimeHandle,
        interleaved: &[f32],
    ) -> AuraliaResult<u32> {
        let stream = {
            let state = self
                .shared
                .control
                .lock()
                .map_err(|_| AuraliaError::Internal("control mutex poisoned".into()))?;
            state
                .external_sources
                .get(handle)?
                .generation
                .stream
                .clone()
                .ok_or_else(|| AuraliaError::InvalidArgument("source is not AudioStream".into()))?
        };
        if stream.closed.load(Ordering::Acquire) {
            return Err(AuraliaError::InvalidArgument(
                "AudioStream is closed".into(),
            ));
        }
        let channels = stream.channels as usize;
        if interleaved.len() % channels != 0 || interleaved.iter().any(|sample| !sample.is_finite())
        {
            return Err(AuraliaError::InvalidArgument(
                "invalid interleaved AudioStream frames".into(),
            ));
        }
        let mut written = 0_u32;
        for source in interleaved.chunks_exact(channels) {
            let mut frame = StreamFrame { samples: [0.0; 12] };
            frame.samples[..channels].copy_from_slice(source);
            if stream.frames.push(frame).is_err() {
                break;
            }
            written += 1;
        }
        Ok(written)
    }
    pub fn external_audio_stream_close(&self, handle: RuntimeHandle) -> AuraliaResult<()> {
        let state = self
            .shared
            .control
            .lock()
            .map_err(|_| AuraliaError::Internal("control mutex poisoned".into()))?;
        let stream = state
            .external_sources
            .get(handle)?
            .generation
            .stream
            .as_ref()
            .ok_or_else(|| AuraliaError::InvalidArgument("source is not AudioStream".into()))?;
        stream.closed.store(true, Ordering::Release);
        Ok(())
    }
    pub fn external_source_create_event_stream(
        &self,
        capacity_events: u32,
        user_data: u64,
    ) -> AuraliaResult<RuntimeHandle> {
        if capacity_events == 0 {
            return Err(AuraliaError::InvalidArgument(
                "EventStream requires non-zero capacity".into(),
            ));
        }
        let stream = Arc::new(ExternalEventStream {
            events: ArrayQueue::new(capacity_events as usize),
            closed: AtomicBool::new(false),
            next_serial: AtomicU64::new(0),
        });
        self.shared
            .control
            .lock()
            .map_err(|_| AuraliaError::Internal("control mutex poisoned".into()))?
            .external_sources
            .insert(ExternalControl {
                generation: Arc::new(ExternalGeneration {
                    media: None,
                    stream: None,
                    event_stream: Some(stream),
                    user_data,
                }),
            })
    }
    pub fn external_event_stream_enqueue(
        &self,
        handle: RuntimeHandle,
        time_domain: ExternalEventTimeDomain,
        block_start: u64,
        block_frames: u32,
        events: &[crate::wasm::WasmEvent],
    ) -> AuraliaResult<u32> {
        if block_frames == 0 || block_frames > self.shared.config.max_block_frames {
            return Err(AuraliaError::InvalidArgument(
                "EventStream block size is outside Runtime limits".into(),
            ));
        }
        let stream = {
            let state = self
                .shared
                .control
                .lock()
                .map_err(|_| AuraliaError::Internal("control mutex poisoned".into()))?;
            state
                .external_sources
                .get(handle)?
                .generation
                .event_stream
                .clone()
                .ok_or_else(|| AuraliaError::InvalidArgument("source is not EventStream".into()))?
        };
        if stream.closed.load(Ordering::Acquire) {
            return Err(AuraliaError::InvalidArgument(
                "EventStream is closed".into(),
            ));
        }
        let mut written = 0_u32;
        for event in events {
            event.validate(block_frames)?;
            if block_start
                .checked_add(u64::from(event.sample_offset))
                .is_none()
            {
                return Err(AuraliaError::InvalidArgument(
                    "EventStream timestamp overflows".into(),
                ));
            }
            let insertion_serial = stream
                .next_serial
                .fetch_add(1, Ordering::Relaxed)
                .saturating_add(1);
            if stream
                .events
                .push(ExternalEventPacket {
                    time_domain,
                    block_start,
                    block_frames,
                    event: *event,
                    insertion_serial,
                })
                .is_err()
            {
                break;
            }
            written = written.saturating_add(1);
        }
        Ok(written)
    }
    pub fn external_event_stream_pop(
        &self,
        handle: RuntimeHandle,
    ) -> AuraliaResult<Option<ExternalEventPacket>> {
        let state = self
            .shared
            .control
            .lock()
            .map_err(|_| AuraliaError::Internal("control mutex poisoned".into()))?;
        let stream = state
            .external_sources
            .get(handle)?
            .generation
            .event_stream
            .as_ref()
            .ok_or_else(|| AuraliaError::InvalidArgument("source is not EventStream".into()))?;
        Ok(stream.events.pop())
    }
    pub fn external_event_stream_close(&self, handle: RuntimeHandle) -> AuraliaResult<()> {
        let state = self
            .shared
            .control
            .lock()
            .map_err(|_| AuraliaError::Internal("control mutex poisoned".into()))?;
        let stream = state
            .external_sources
            .get(handle)?
            .generation
            .event_stream
            .as_ref()
            .ok_or_else(|| AuraliaError::InvalidArgument("source is not EventStream".into()))?;
        stream.closed.store(true, Ordering::Release);
        Ok(())
    }
    pub fn event_bind_external(
        &self,
        event: RuntimeHandle,
        slot: ResourceId,
        source: RuntimeHandle,
    ) -> AuraliaResult<()> {
        let mut state = self
            .shared
            .control
            .lock()
            .map_err(|_| AuraliaError::Internal("control mutex poisoned".into()))?;
        let generation = state.external_sources.get(source)?.generation.clone();
        match state.events.get_mut(event)? {
            PreparedControl::Prepared(prepared) => {
                prepared.external.insert(
                    slot,
                    ExternalBinding {
                        media: generation.media.clone(),
                        stream: generation.stream.clone(),
                        event_stream: generation.event_stream.clone(),
                        owner: Some(generation),
                    },
                );
                Ok(())
            }
            PreparedControl::Started(_) => {
                if generation.event_stream.is_some() {
                    return Err(AuraliaError::UnsupportedFeature(4));
                }
                self.shared
                    .commands
                    .push(Command::BindExternal {
                        event,
                        slot,
                        binding: ExternalBinding {
                            media: generation.media.clone(),
                            stream: generation.stream.clone(),
                            event_stream: None,
                            owner: Some(generation),
                        },
                    })
                    .map_err(|_| AuraliaError::QueueFull)
            }
        }
    }
    pub fn external_source_release(&self, handle: RuntimeHandle) -> AuraliaResult<()> {
        let mut state = self
            .shared
            .control
            .lock()
            .map_err(|_| AuraliaError::Internal("control mutex poisoned".into()))?;
        let source = state.external_sources.get(handle)?;
        let generation = Arc::downgrade(&source.generation);
        let user_data = source.generation.user_data;
        self.shared
            .commands
            .push(Command::RetireExternal {
                handle,
                generation,
                user_data,
            })
            .map_err(|_| AuraliaError::QueueFull)?;
        let _ = state.external_sources.remove(handle)?;
        Ok(())
    }
    pub fn event_set_user_data(&self, handle: RuntimeHandle, user_data: u64) -> AuraliaResult<()> {
        self.with_prepared(handle, |p| {
            p.user_data = user_data;
            Ok(())
        })
    }
    pub fn set_listener_spatial(&self, transform: SpatialTransform) -> AuraliaResult<()> {
        self.shared
            .commands
            .push(Command::SetListenerSpatial(transform.normalized()?))
            .map_err(|_| AuraliaError::QueueFull)
    }
    pub fn event_set_spatial(
        &self,
        handle: RuntimeHandle,
        transform: SpatialTransform,
    ) -> AuraliaResult<()> {
        let transform = transform.normalized()?;
        let mut state = self
            .shared
            .control
            .lock()
            .map_err(|_| AuraliaError::Internal("control mutex poisoned".into()))?;
        match state.events.get_mut(handle)? {
            PreparedControl::Prepared(prepared) => {
                prepared.spatial = transform;
                Ok(())
            }
            PreparedControl::Started(_) => self
                .shared
                .commands
                .push(Command::SetEventSpatial { handle, transform })
                .map_err(|_| AuraliaError::QueueFull),
        }
    }
    pub fn scope_create(&self, parent: Option<RuntimeHandle>) -> AuraliaResult<RuntimeHandle> {
        let mut state = self
            .shared
            .control
            .lock()
            .map_err(|_| AuraliaError::Internal("control mutex poisoned".into()))?;
        if let Some(parent) = parent {
            if state.scopes.get(parent)?.closing {
                return Err(AuraliaError::InvalidHandle);
            }
        }
        state.scopes.insert(ScopeControl {
            parent,
            closing: false,
            parameters: BTreeMap::new(),
            switches: BTreeMap::new(),
        })
    }
    pub fn scope_set_parameter(
        &self,
        handle: RuntimeHandle,
        parameter: ResourceId,
        value: f32,
    ) -> AuraliaResult<()> {
        if !value.is_finite() {
            return Err(AuraliaError::InvalidArgument("parameter is NaN/Inf".into()));
        }
        let mut state = self
            .shared
            .control
            .lock()
            .map_err(|_| AuraliaError::Internal("control mutex poisoned".into()))?;
        state.sync_due_scope_parameters(self.shared.runtime_sample_time.load(Ordering::Acquire));
        if state.scopes.get(handle)?.closing {
            return Err(AuraliaError::InvalidHandle);
        }
        self.shared
            .commands
            .push(Command::SetScopeParameter {
                scope: handle,
                parameter,
                value,
            })
            .map_err(|_| AuraliaError::QueueFull)?;
        state.apply_scope_parameter(handle, parameter, value);
        Ok(())
    }
    pub fn scope_set_parameter_at(
        &self,
        handle: RuntimeHandle,
        parameter: ResourceId,
        value: f32,
        runtime_sample_time: u64,
    ) -> AuraliaResult<()> {
        if !value.is_finite() {
            return Err(AuraliaError::InvalidArgument("parameter is NaN/Inf".into()));
        }
        let now = self.shared.runtime_sample_time.load(Ordering::Acquire);
        if runtime_sample_time <= now {
            return self.scope_set_parameter(handle, parameter, value);
        }
        let mut state = self
            .shared
            .control
            .lock()
            .map_err(|_| AuraliaError::Internal("control mutex poisoned".into()))?;
        state.sync_due_scope_parameters(now);
        if state.scopes.get(handle)?.closing {
            return Err(AuraliaError::InvalidHandle);
        }
        let insertion_serial = self
            .shared
            .next_action_serial
            .load(Ordering::Relaxed)
            .saturating_add(1);
        self.shared
            .scheduled_action_slots
            .fetch_update(Ordering::AcqRel, Ordering::Acquire, |current| {
                (current < self.shared.config.command_queue_capacity).then_some(current + 1)
            })
            .map_err(|_| AuraliaError::QueueFull)?;
        let scheduled = ScheduledScopeParameter {
            scope: handle,
            parameter,
            value,
            runtime_sample_time,
            insertion_serial,
        };
        if self
            .shared
            .commands
            .push(Command::SetScopeParameterAt {
                scope: handle,
                parameter,
                value,
                runtime_sample_time,
                insertion_serial,
            })
            .is_err()
        {
            self.shared
                .scheduled_action_slots
                .fetch_sub(1, Ordering::AcqRel);
            return Err(AuraliaError::QueueFull);
        }
        state.scheduled_scope_parameters.push(scheduled);
        self.shared
            .next_action_serial
            .store(insertion_serial, Ordering::Relaxed);
        Ok(())
    }
    pub fn scope_set_switch(
        &self,
        handle: RuntimeHandle,
        switch: ResourceId,
        value: u32,
    ) -> AuraliaResult<()> {
        let mut state = self
            .shared
            .control
            .lock()
            .map_err(|_| AuraliaError::Internal("control mutex poisoned".into()))?;
        let scope = state.scopes.get_mut(handle)?;
        if scope.closing {
            return Err(AuraliaError::InvalidHandle);
        }
        scope.switches.insert(switch, value);
        Ok(())
    }
    pub fn scope_destroy(&self, handle: RuntimeHandle) -> AuraliaResult<()> {
        let mut state = self
            .shared
            .control
            .lock()
            .map_err(|_| AuraliaError::Internal("control mutex poisoned".into()))?;
        if state.scopes.get(handle)?.closing {
            return Err(AuraliaError::InvalidHandle);
        }
        let mut descendants = vec![handle];
        loop {
            let before = descendants.len();
            for (candidate, scope) in state.scopes.iter_handles() {
                if scope
                    .parent
                    .is_some_and(|parent| descendants.contains(&parent))
                    && !descendants.contains(&candidate)
                {
                    descendants.push(candidate);
                }
            }
            if descendants.len() == before {
                break;
            }
        }
        let scopes: Arc<[RuntimeHandle]> = descendants.clone().into();
        self.shared
            .commands
            .push(Command::StopScopes { scopes })
            .map_err(|_| AuraliaError::QueueFull)?;
        for scope in &descendants {
            state.scopes.get_mut(*scope)?.closing = true;
        }
        let prepared: Vec<_> = state
            .events
            .iter_handles()
            .filter_map(|(event, control)| match control {
                PreparedControl::Prepared(data)
                    if data.scope.is_some_and(|scope| descendants.contains(&scope)) =>
                {
                    Some(event)
                }
                _ => None,
            })
            .collect();
        for event in prepared {
            let _ = state.events.remove(event);
            self.shared.event_states[event.slot() as usize].store(u8::MAX, Ordering::Release);
        }
        state.reap_closing_scopes();
        Ok(())
    }
    fn with_prepared<T>(
        &self,
        handle: RuntimeHandle,
        f: impl FnOnce(&mut PreparedData) -> AuraliaResult<T>,
    ) -> AuraliaResult<T> {
        let mut state = self
            .shared
            .control
            .lock()
            .map_err(|_| AuraliaError::Internal("control mutex poisoned".into()))?;
        match state.events.get_mut(handle)? {
            PreparedControl::Prepared(p) => f(p),
            _ => Err(AuraliaError::InvalidArgument(
                "event is no longer Prepared".into(),
            )),
        }
    }
    pub fn event_start(&self, handle: RuntimeHandle) -> AuraliaResult<()> {
        let now = self.shared.runtime_sample_time.load(Ordering::Acquire);
        self.event_start_at(handle, now)
    }
    pub fn event_start_at(
        &self,
        handle: RuntimeHandle,
        runtime_sample_time: u64,
    ) -> AuraliaResult<()> {
        let now = self.shared.runtime_sample_time.load(Ordering::Acquire);
        let mut state = self
            .shared
            .control
            .lock()
            .map_err(|_| AuraliaError::Internal("control mutex poisoned".into()))?;
        state.sync_due_scope_parameters(now);
        // The control mutex serializes starts. Do not consume an observable RNG
        // instance serial until the Start command has actually been accepted:
        // QUEUE_FULL must leave the Prepared instance fully retryable.
        let serial = self
            .shared
            .next_event_serial
            .load(Ordering::Relaxed)
            .saturating_add(1);
        let mut sealed = match state.events.get(handle)? {
            PreparedControl::Prepared(p) => {
                seal_event(handle, serial, p, &self.shared.config, runtime_sample_time)?
            }
            _ => {
                return Err(AuraliaError::InvalidArgument(
                    "event already started".into(),
                ));
            }
        };
        let snapshot_serial = self.shared.next_snapshot_serial.load(Ordering::Relaxed);
        let (reserved_snapshots, next_snapshot_serial) =
            reserve_snapshot_action_handles(&mut state, &mut sealed, snapshot_serial)?;
        let mut voices = sealed
            .voices
            .iter()
            .cloned()
            .map(|plan| prepare_voice_plan(plan, &self.shared.config))
            .collect::<AuraliaResult<Vec<_>>>()?;
        let retired_voices = Vec::with_capacity(voices.len());
        // Render pops from the end so reversing here preserves authored order
        // without allocating or shifting on the real-time thread.
        voices.reverse();
        if self
            .shared
            .commands
            .push(Command::Start {
                sealed: sealed.clone(),
                voices,
                retired_voices,
            })
            .is_err()
        {
            for snapshot in reserved_snapshots {
                let _ = state.snapshots.remove(snapshot);
            }
            return Err(AuraliaError::QueueFull);
        }
        self.shared
            .next_event_serial
            .store(serial, Ordering::Relaxed);
        self.shared
            .next_snapshot_serial
            .store(next_snapshot_serial, Ordering::Relaxed);
        self.shared.event_states[handle.slot() as usize]
            .store(EventState::Scheduled as u8, Ordering::Release);
        self.shared.event_durations[handle.slot() as usize].store(
            sealed.duration_hint.map_or(u64::MAX, |duration| duration.0),
            Ordering::Release,
        );
        *state.events.get_mut(handle)? = PreparedControl::Started(sealed);
        Ok(())
    }
    pub fn event_play(
        &self,
        bank: RuntimeHandle,
        event: ResourceId,
    ) -> AuraliaResult<RuntimeHandle> {
        let handle = self.event_create(bank, event)?;
        self.event_start(handle)?;
        Ok(handle)
    }
    pub fn event_play_resolved(
        &self,
        logical_bank: ResourceId,
        event: ResourceId,
    ) -> AuraliaResult<RuntimeHandle> {
        let handle = self.event_create_resolved(logical_bank, event)?;
        self.event_start(handle)?;
        Ok(handle)
    }
    pub fn event_stop(&self, handle: RuntimeHandle, fade: TimeTick) -> AuraliaResult<()> {
        self.shared
            .commands
            .push(Command::Stop {
                handle,
                fade_samples: fade.to_runtime_samples(self.shared.config.sample_rate)?,
            })
            .map_err(|_| AuraliaError::QueueFull)
    }
    pub fn event_pause(&self, handle: RuntimeHandle, pause: bool) -> AuraliaResult<()> {
        self.shared
            .commands
            .push(Command::Pause { handle, pause })
            .map_err(|_| AuraliaError::QueueFull)
    }
    pub fn event_seek(&self, handle: RuntimeHandle, position: TimeTick) -> AuraliaResult<()> {
        {
            let state = self
                .shared
                .control
                .lock()
                .map_err(|_| AuraliaError::Internal("control mutex poisoned".into()))?;
            match state.events.get(handle)? {
                PreparedControl::Started(sealed) if sealed.seekable => {}
                PreparedControl::Started(_) => return Err(AuraliaError::UnsupportedFeature(0)),
                PreparedControl::Prepared(_) => {
                    return Err(AuraliaError::InvalidArgument(
                        "event must be started before seek".into(),
                    ));
                }
            }
        }
        let position_samples = position.to_runtime_samples(self.shared.config.sample_rate)?;
        self.shared
            .commands
            .push(Command::Seek {
                handle,
                position_samples,
            })
            .map_err(|_| AuraliaError::QueueFull)
    }
    pub fn event_get_state(&self, handle: RuntimeHandle) -> AuraliaResult<EventState> {
        {
            let state = self
                .shared
                .control
                .lock()
                .map_err(|_| AuraliaError::Internal("control mutex poisoned".into()))?;
            let _ = state.events.get(handle)?;
        }
        EventState::from_u8(
            self.shared.event_states[handle.slot() as usize].load(Ordering::Acquire),
        )
        .ok_or(AuraliaError::InvalidHandle)
    }
    pub fn event_get_position(&self, handle: RuntimeHandle) -> AuraliaResult<TimeTick> {
        {
            let state = self
                .shared
                .control
                .lock()
                .map_err(|_| AuraliaError::Internal("control mutex poisoned".into()))?;
            let _ = state.events.get(handle)?;
        }
        TimeTick::from_authoring_samples(
            self.shared.event_positions[handle.slot() as usize].load(Ordering::Acquire),
            self.shared.config.sample_rate,
        )
    }
    pub fn event_get_duration_hint(
        &self,
        handle: RuntimeHandle,
    ) -> AuraliaResult<Option<TimeTick>> {
        {
            let state = self
                .shared
                .control
                .lock()
                .map_err(|_| AuraliaError::Internal("control mutex poisoned".into()))?;
            let _ = state.events.get(handle)?;
        }
        let value = self.shared.event_durations[handle.slot() as usize].load(Ordering::Acquire);
        Ok((value != u64::MAX).then_some(TimeTick(value)))
    }
    pub fn event_get_locale(&self, handle: RuntimeHandle) -> AuraliaResult<Arc<str>> {
        let state = self
            .shared
            .control
            .lock()
            .map_err(|_| AuraliaError::Internal("control mutex poisoned".into()))?;
        Ok(match state.events.get(handle)? {
            PreparedControl::Prepared(data) => Arc::from(data.locale.as_str()),
            PreparedControl::Started(sealed) => sealed.locale.clone(),
        })
    }
    pub fn set_locale(&self, locale: impl Into<String>) -> AuraliaResult<()> {
        let locale = locale.into();
        if locale.is_empty() {
            return Err(AuraliaError::InvalidArgument("locale is empty".into()));
        }
        self.shared
            .control
            .lock()
            .map_err(|_| AuraliaError::Internal("control mutex poisoned".into()))?
            .locale = locale;
        Ok(())
    }
    pub fn set_live_tuning(
        &self,
        resource: ResourceId,
        property: PropertyId,
        value: f32,
    ) -> AuraliaResult<()> {
        let d = crate::property::PropertyRegistry::core()
            .get(property)
            .ok_or_else(|| AuraliaError::InvalidArgument("unknown property".into()))?;
        if !d.live_tunable {
            return Err(AuraliaError::InvalidArgument(format!(
                "{} is not live tunable",
                d.name
            )));
        }
        if d.value_type != "f32" {
            return Err(AuraliaError::InvalidArgument(format!(
                "{} is not an f32 property",
                d.name
            )));
        }
        let value = match crate::property::PropertyRegistry::core()
            .validate_value(property, &PropertyValue::F32(value))?
        {
            PropertyValue::F32(value) => value,
            _ => unreachable!("f32 property validation"),
        };
        self.shared
            .commands
            .push(Command::SetTuning {
                resource,
                property,
                value,
            })
            .map_err(|_| AuraliaError::QueueFull)
    }
    pub fn remove_live_tuning(
        &self,
        resource: ResourceId,
        property: PropertyId,
    ) -> AuraliaResult<()> {
        self.shared
            .commands
            .push(Command::RemoveTuning { resource, property })
            .map_err(|_| AuraliaError::QueueFull)
    }
    pub fn clear_live_tuning(&self) -> AuraliaResult<()> {
        self.shared
            .commands
            .push(Command::ClearTuning)
            .map_err(|_| AuraliaError::QueueFull)
    }
    pub fn set_category_gain(&self, category: ResourceId, gain_db: f32) -> AuraliaResult<()> {
        if !gain_db.is_finite() {
            return Err(AuraliaError::InvalidArgument(
                "category gain is NaN/Inf".into(),
            ));
        }
        self.shared
            .commands
            .push(Command::SetCategoryGain { category, gain_db })
            .map_err(|_| AuraliaError::QueueFull)
    }
    pub fn set_category_paused(&self, category: ResourceId, paused: bool) -> AuraliaResult<()> {
        self.shared
            .commands
            .push(Command::SetCategoryPause { category, paused })
            .map_err(|_| AuraliaError::QueueFull)
    }
    pub fn stop_category(&self, category: ResourceId, fade: TimeTick) -> AuraliaResult<()> {
        self.shared
            .commands
            .push(Command::StopCategory {
                category,
                fade_samples: fade.to_runtime_samples(self.shared.config.sample_rate)?,
            })
            .map_err(|_| AuraliaError::QueueFull)
    }
    pub fn snapshot_apply(
        &self,
        bank_handle: RuntimeHandle,
        resource_id: ResourceId,
        target_weight: f32,
        fade: TimeTick,
    ) -> AuraliaResult<RuntimeHandle> {
        if !target_weight.is_finite() {
            return Err(AuraliaError::InvalidArgument(
                "snapshot weight is NaN/Inf".into(),
            ));
        }
        let mut state = self
            .shared
            .control
            .lock()
            .map_err(|_| AuraliaError::Internal("control mutex poisoned".into()))?;
        let bank = state.banks.get(bank_handle)?;
        let generation = bank
            .generation
            .clone()
            .filter(|_| !bank.retired)
            .ok_or(AuraliaError::InvalidHandle)?;
        let definition = generation
            .program
            .snapshots
            .iter()
            .find(|snapshot| snapshot.resource_id == resource_id)
            .cloned()
            .ok_or_else(|| AuraliaError::InvalidArgument("snapshot not found".into()))?;
        if definition.singleton {
            let existing = state
                .snapshots
                .iter_handles()
                .find(|(_, snapshot)| {
                    !snapshot.terminal_pending && snapshot.resource_id == resource_id
                })
                .map(|(handle, _)| handle);
            if let Some(handle) = existing {
                drop(state);
                self.snapshot_set_weight(handle, target_weight, fade)?;
                return Ok(handle);
            }
        }
        let handle = state.snapshots.insert(SnapshotControl {
            bank: generation,
            resource_id,
            terminal_pending: false,
        })?;
        let activation_serial = self
            .shared
            .next_snapshot_serial
            .fetch_add(1, Ordering::Relaxed)
            + 1;
        let fade_samples = fade.to_runtime_samples(self.shared.config.sample_rate)?;
        if self
            .shared
            .commands
            .push(Command::ApplySnapshot {
                handle,
                definition,
                target_weight: target_weight.clamp(0.0, 1.0),
                fade_samples,
                activation_serial,
            })
            .is_err()
        {
            let _ = state.snapshots.remove(handle);
            return Err(AuraliaError::QueueFull);
        }
        Ok(handle)
    }
    pub fn snapshot_set_weight(
        &self,
        handle: RuntimeHandle,
        target_weight: f32,
        fade: TimeTick,
    ) -> AuraliaResult<()> {
        if !target_weight.is_finite() {
            return Err(AuraliaError::InvalidArgument(
                "snapshot weight is NaN/Inf".into(),
            ));
        }
        {
            let state = self
                .shared
                .control
                .lock()
                .map_err(|_| AuraliaError::Internal("control mutex poisoned".into()))?;
            let snapshot = state.snapshots.get(handle)?;
            if snapshot.terminal_pending {
                return Err(AuraliaError::InvalidHandle);
            }
            let _ = &snapshot.bank;
        }
        self.shared
            .commands
            .push(Command::SetSnapshotWeight {
                handle,
                target_weight: target_weight.clamp(0.0, 1.0),
                fade_samples: fade.to_runtime_samples(self.shared.config.sample_rate)?,
                releasing: false,
            })
            .map_err(|_| AuraliaError::QueueFull)
    }
    pub fn snapshot_release(&self, handle: RuntimeHandle, fade: TimeTick) -> AuraliaResult<()> {
        {
            let mut state = self
                .shared
                .control
                .lock()
                .map_err(|_| AuraliaError::Internal("control mutex poisoned".into()))?;
            let snapshot = state.snapshots.get_mut(handle)?;
            if snapshot.terminal_pending {
                return Err(AuraliaError::InvalidHandle);
            }
            snapshot.terminal_pending = true;
        }
        let command = self.shared.commands.push(Command::SetSnapshotWeight {
            handle,
            target_weight: 0.0,
            fade_samples: fade.to_runtime_samples(self.shared.config.sample_rate)?,
            releasing: true,
        });
        if command.is_err() {
            if let Ok(mut state) = self.shared.control.lock() {
                if let Ok(snapshot) = state.snapshots.get_mut(handle) {
                    snapshot.terminal_pending = false
                }
            }
            return Err(AuraliaError::QueueFull);
        }
        Ok(())
    }
    pub fn dispatch_callbacks(&self, mut f: impl FnMut(CallbackRecord)) -> usize {
        while self.shared.retired_event_storage.pop().is_some() {}
        while self.shared.retired_mixers.pop().is_some() {}
        while self.shared.retired_publish_storage.pop().is_some() {}
        let mut count = 0;
        while let Some(r) = self.shared.critical_callbacks.pop() {
            if r.callback_type == CallbackType::EventFinished {
                if let Ok(mut s) = self.shared.control.lock() {
                    let _ = s.events.remove(r.handle);
                    s.reap_closing_scopes();
                }
            }
            if r.callback_type == CallbackType::SnapshotFinished {
                if let Ok(mut state) = self.shared.control.lock() {
                    let _ = state.snapshots.remove(r.handle);
                }
            }
            if r.callback_type == CallbackType::BankFreed {
                if let Ok(mut state) = self.shared.control.lock() {
                    let _ = state.banks.remove(r.handle);
                }
            }
            f(r);
            count += 1
        }
        while let Some(r) = self.shared.callbacks.pop() {
            f(r);
            count += 1
        }
        while self.shared.retired_event_storage.pop().is_some() {}
        while self.shared.retired_mixers.pop().is_some() {}
        while self.shared.retired_publish_storage.pop().is_some() {}
        count
    }
    pub fn pop_diagnostic(&self) -> Option<Diagnostic> {
        self.shared.diagnostics.pop()
    }
    pub fn diagnostic_count(&self) -> usize {
        self.shared.diagnostics.len()
    }
    pub fn runtime_sample_time(&self) -> u64 {
        self.shared.runtime_sample_time.load(Ordering::Acquire)
    }
    pub fn voice_decision_count(&self) -> usize {
        self.shared.decisions.len()
    }
    pub fn pop_voice_decision(&self) -> Option<VoiceDecision> {
        self.shared.decisions.pop()
    }

    /// Recreates faulted plug-in state at the next render block boundary.
    /// Voice plug-ins are instance-owned and future starts are already fresh; an
    /// AudioEffect requires replacing the runtime-owned mixer contribution.
    pub fn debug_reset_faulted_plugin(&self, plugin: ResourceId) -> AuraliaResult<()> {
        let state = self
            .shared
            .control
            .lock()
            .map_err(|_| AuraliaError::Internal("control mutex poisoned".into()))?;
        let banks: Vec<_> = state
            .banks_iter()
            .filter_map(|(_, bank)| bank.generation.clone().filter(|_| !bank.retired))
            .collect();
        let manifests: Vec<_> = banks
            .iter()
            .flat_map(|bank| bank.program.plugins.iter())
            .filter(|manifest| manifest.resource_id == plugin)
            .collect();
        if manifests.is_empty() {
            return Err(AuraliaError::InvalidArgument("plugin not found".into()));
        }
        if !manifests
            .iter()
            .any(|manifest| manifest.kind == crate::ir::PluginKind::AudioEffect)
        {
            // Instrument/generator instances are retired on fault and a future
            // EventInstance creates a new instance with manifest defaults.
            return Ok(());
        }
        let mixer = build_mixer(&banks, &self.shared.config)?;
        self.shared
            .commands
            .push(Command::ResetPluginMixer { mixer })
            .map_err(|_| AuraliaError::QueueFull)
    }
}

fn validate_parameter(
    bank: &BankGeneration,
    resource_id: ResourceId,
    value: f32,
) -> AuraliaResult<f32> {
    let control = bank
        .program
        .controls
        .iter()
        .find(|control| control.resource_id == resource_id)
        .ok_or_else(|| AuraliaError::InvalidArgument("parameter not found".into()))?;
    if control.kind != ControlKind::Parameter || control.value_type != ControlValueType::F32 {
        return Err(AuraliaError::InvalidArgument(
            "control is not an f32 Parameter".into(),
        ));
    }
    Ok(value.clamp(
        control.min.unwrap_or(f32::NEG_INFINITY),
        control.max.unwrap_or(f32::INFINITY),
    ))
}

fn validate_plugin_module_closure(
    program: &Program,
    modules: &[PluginModule],
) -> AuraliaResult<()> {
    let mut ids = BTreeSet::new();
    for module in modules {
        if module.resource_id == ResourceId::ZERO
            || module.bytes.is_empty()
            || !ids.insert(module.resource_id)
        {
            return Err(AuraliaError::InvalidArgument(
                "invalid/duplicate WASM module payload".into(),
            ));
        }
    }
    if program
        .plugins
        .iter()
        .any(|plugin| !ids.contains(&plugin.module))
        || modules.iter().any(|module| {
            !program
                .plugins
                .iter()
                .any(|plugin| plugin.module == module.resource_id)
        })
    {
        return Err(AuraliaError::InvalidArgument(
            "PluginManifest/WasmModule closure mismatch".into(),
        ));
    }
    Ok(())
}

fn prepare_voice_plan(plan: VoicePlan, config: &RuntimeConfig) -> AuraliaResult<PreparedVoicePlan> {
    let plugin = if let Some(plugin) = &plan.plugin {
        let channels = u32::try_from(config.output_layout.channels())
            .map_err(|_| AuraliaError::UnsupportedFeature(4))?;
        let output_channels = if matches!(
            plugin.kind,
            WasmPluginKind::EventProcessor | WasmPluginKind::EventGenerator
        ) {
            0
        } else {
            channels
        };
        let (instance, input_event_capacity, output_event_capacity) = match plugin.abi {
            PluginAbi::AuraliaV1 => {
                let instance = WasmPluginInstance::new(
                    &plugin.module,
                    config.sample_rate,
                    config.max_block_frames,
                    0,
                    output_channels,
                    10_000_000,
                )?;
                if instance.kind() != plugin.kind {
                    return Err(AuraliaError::InvalidBank(
                        "PluginManifest kind disagrees with WASM export".into(),
                    ));
                }
                let input_capacity = instance.input_event_capacity() as usize;
                let output_capacity = instance.output_event_capacity() as usize;
                (
                    PluginVoiceInstance::Auralia(instance),
                    input_capacity,
                    output_capacity,
                )
            }
            PluginAbi::WebClap1 | PluginAbi::WebClapLegacy0 => {
                if channels != 2 {
                    return Err(AuraliaError::UnsupportedFeature(4));
                }
                let kind = match plugin.kind {
                    WasmPluginKind::Instrument => WebClapKind::Instrument,
                    WasmPluginKind::AudioGenerator => WebClapKind::Generator,
                    _ => {
                        return Err(AuraliaError::InvalidBank(
                            "WebCLAP playable must be an instrument or generator".into(),
                        ));
                    }
                };
                (
                    PluginVoiceInstance::WebClap(WebClapInstance::new(
                        &plugin.module,
                        kind,
                        config.sample_rate,
                        config.max_block_frames,
                        50_000_000,
                    )?),
                    256,
                    0,
                )
            }
        };
        let output_capacity = config.max_block_frames as usize * output_channels as usize;
        let pending_capacity = plugin
            .event_streams
            .iter()
            .map(|stream| stream.events.capacity())
            .sum();
        if plugin.parameters.len() > input_event_capacity {
            return Err(AuraliaError::InvalidBank(
                "WASM input event capacity cannot hold PluginManifest defaults".into(),
            ));
        }
        Some(PluginVoiceRuntime {
            resource_id: plugin.resource_id,
            instance,
            output_planar: vec![0.0; output_capacity],
            webclap_output_interleaved: vec![0.0; output_capacity],
            webclap_events: Vec::with_capacity(input_event_capacity),
            input_events: Vec::with_capacity(input_event_capacity),
            ordered_input_events: Vec::with_capacity(input_event_capacity),
            output_events: vec![WasmEvent::default(); output_event_capacity],
            pending_events: Vec::with_capacity(pending_capacity),
            parameters: plugin
                .parameters
                .iter()
                .map(|parameter| PluginParameterState {
                    parameter_id: parameter.parameter_id,
                    default_value: parameter.default_value,
                    last_sent: parameter.default_value,
                    initialized: false,
                })
                .collect(),
            parameter_bindings: plugin.parameter_bindings.to_vec(),
            event_streams: plugin.event_streams.clone(),
            output_event_streams: plugin.output_event_streams.clone(),
            _owners: plugin._owners.clone(),
            local_sample_time: 0,
            max_tail_samples: plugin.max_tail_samples,
            fault_reported: false,
        })
    } else {
        None
    };
    Ok(PreparedVoicePlan { plan, plugin })
}

fn validate_discrete_control(
    bank: &BankGeneration,
    resource_id: ResourceId,
    value: u32,
    state: bool,
) -> AuraliaResult<()> {
    let control = bank
        .program
        .controls
        .iter()
        .find(|control| control.resource_id == resource_id)
        .ok_or_else(|| AuraliaError::InvalidArgument("control not found".into()))?;
    let expected = if state {
        ControlKind::State
    } else {
        ControlKind::Switch
    };
    if control.kind != expected {
        return Err(AuraliaError::InvalidArgument(
            "control semantic kind mismatch".into(),
        ));
    }
    if control.value_type == ControlValueType::Enum && value as usize >= control.enum_values.len() {
        return Err(AuraliaError::InvalidArgument(
            "control enum ordinal out of range".into(),
        ));
    }
    Ok(())
}

fn control_value_as_scalar(value: &ControlValue) -> AuraliaResult<f32> {
    let scalar = match value {
        ControlValue::F32(value) => *value,
        ControlValue::I32(value) => *value as f32,
        ControlValue::Bool(value) => u8::from(*value) as f32,
        ControlValue::Enum(value) => *value as f32,
    };
    if scalar.is_finite() {
        Ok(scalar)
    } else {
        Err(AuraliaError::InvalidArgument(
            "plugin parameter value is NaN/Inf".into(),
        ))
    }
}

fn evaluate_binding_curve(
    points: &[BindingPoint],
    interpolation: BindingInterpolation,
    input: f32,
) -> f32 {
    if input <= points[0].input {
        return points[0].output;
    }
    if input >= points[points.len() - 1].input {
        return points[points.len() - 1].output;
    }
    let upper = points
        .partition_point(|point| point.input <= input)
        .min(points.len() - 1);
    let lower = upper - 1;
    match interpolation {
        BindingInterpolation::Step => points[lower].output,
        BindingInterpolation::Linear => {
            let amount =
                (input - points[lower].input) / (points[upper].input - points[lower].input);
            points[lower].output + (points[upper].output - points[lower].output) * amount
        }
    }
}

impl ControlState {
    fn banks_iter(&self) -> impl Iterator<Item = (RuntimeHandle, &BankControl)> {
        self.banks.iter_handles()
    }
    fn sync_due_scope_parameters(&mut self, now: u64) {
        loop {
            let Some((index, _)) = self
                .scheduled_scope_parameters
                .iter()
                .enumerate()
                .filter(|(_, scheduled)| scheduled.runtime_sample_time <= now)
                .min_by_key(|(_, scheduled)| {
                    (scheduled.runtime_sample_time, scheduled.insertion_serial)
                })
            else {
                break;
            };
            let scheduled = self.scheduled_scope_parameters.swap_remove(index);
            if self.scopes.get(scheduled.scope).is_ok() {
                self.apply_scope_parameter(scheduled.scope, scheduled.parameter, scheduled.value);
            }
        }
    }
    fn apply_scope_parameter(
        &mut self,
        scope_handle: RuntimeHandle,
        parameter: ResourceId,
        value: f32,
    ) {
        let Ok(scope) = self.scopes.get_mut(scope_handle) else {
            return;
        };
        scope.parameters.insert(parameter, value);

        let updates: Vec<_> = self
            .events
            .iter_handles()
            .filter_map(|(event_handle, event)| {
                let PreparedControl::Prepared(prepared) = event else {
                    return None;
                };
                if prepared.parameter_overrides.contains(&parameter)
                    || !prepared.scope_chain.contains(&scope_handle)
                {
                    return None;
                }
                let resolved = prepared.scope_chain.iter().rev().find_map(|candidate| {
                    self.scopes
                        .get(*candidate)
                        .ok()
                        .and_then(|scope| scope.parameters.get(&parameter).copied())
                        .map(|value| (*candidate, value))
                });
                Some((event_handle, resolved))
            })
            .collect();
        for (event_handle, resolved) in updates {
            let Ok(PreparedControl::Prepared(prepared)) = self.events.get_mut(event_handle) else {
                continue;
            };
            if let Some((origin, value)) = resolved {
                prepared.parameters.insert(parameter, value);
                prepared
                    .parameter_origins
                    .insert(parameter, ParameterOrigin::Scope(origin));
            } else {
                prepared.parameters.remove(&parameter);
                prepared.parameter_origins.remove(&parameter);
            }
        }
    }
    fn reap_closing_scopes(&mut self) {
        loop {
            let removable: Vec<_> = self
                .scopes
                .iter_handles()
                .filter(|(handle, scope)| {
                    scope.closing
                        && !self
                            .scopes
                            .iter_handles()
                            .any(|(_, child)| child.parent == Some(*handle))
                        && !self.events.iter_handles().any(|(_, event)| match event {
                            PreparedControl::Prepared(data) => data.scope == Some(*handle),
                            PreparedControl::Started(sealed) => sealed.scope == Some(*handle),
                        })
                })
                .map(|(handle, _)| handle)
                .collect();
            if removable.is_empty() {
                break;
            }
            for handle in removable {
                let _ = self.scopes.remove(handle);
            }
        }
    }
}

fn build_resolver_snapshot(
    state: &ControlState,
    primary: &Arc<BankGeneration>,
) -> AuraliaResult<Arc<[Arc<BankGeneration>]>> {
    let mut generations: Vec<_> = state
        .banks_iter()
        .filter_map(|(_, bank)| bank.generation.clone())
        .filter(|bank| bank.project_namespace == primary.project_namespace)
        .collect();
    generations.sort_by(|left, right| {
        (right.mount_priority, right.mount_serial).cmp(&(left.mount_priority, left.mount_serial))
    });
    let mut pending: Vec<ResourceId> = primary.dependencies.iter().copied().collect();
    let mut visited = std::collections::BTreeSet::new();
    while let Some(logical_id) = pending.pop() {
        if !visited.insert(logical_id) {
            continue;
        }
        let provider = generations
            .iter()
            .find(|bank| bank.logical_id == logical_id)
            .ok_or_else(|| {
                AuraliaError::InvalidArgument(format!(
                    "required Bank dependency {logical_id} is not mounted"
                ))
            })?;
        pending.extend(provider.dependencies.iter().copied());
    }
    Ok(generations.into())
}

#[derive(Debug)]
struct ActiveEvent {
    sealed: Arc<SealedEvent>,
    state: EventState,
    remaining_voices: u32,
    position_samples: u64,
    scheduled_at: u64,
    next_cue: usize,
    completion_sample_time: u64,
    start_storage: Vec<PreparedVoicePlan>,
    retired_voices: Vec<Voice>,
}

#[derive(Debug)]
struct RetiredEventStorage {
    _start_storage: Vec<PreparedVoicePlan>,
    _voices: Vec<Voice>,
}

#[derive(Debug, Clone)]
struct DueCue {
    handle: RuntimeHandle,
    event_resource: ResourceId,
    user_data: u64,
    event_serial: u64,
    source_node: u32,
    insertion_serial: u64,
    kind: CueKind,
}
#[derive(Debug, Clone, Copy)]
struct VictimKey {
    priority: u8,
    audibility_q8: i32,
    start: u64,
    serial: u64,
}
#[derive(Debug)]
struct Voice {
    event: RuntimeHandle,
    resource: ResourceId,
    media: PcmMedia,
    cursor: f64,
    step: f64,
    pitch_semitone: f32,
    gain: f32,
    bus: ResourceId,
    priority: u8,
    audibility_q8: i32,
    start: u64,
    serial: u64,
    state: LogicalVoiceState,
    release_remaining: u64,
    last_samples: [f32; 12],
    delay_remaining: u64,
    schedule_offset: u64,
    base_gain: f32,
    categories: Arc<[ResourceId]>,
    event_resource: ResourceId,
    category_default_db: f32,
    start_frame: u64,
    end_frame: u64,
    loop_range: Option<(u64, u64)>,
    external_owner: Option<Arc<ExternalGeneration>>,
    external_stream: Option<Arc<ExternalAudioStream>>,
    external_wait_slot: Option<ResourceId>,
    external_wait_remaining: u64,
    external_wait_timed_out: bool,
    spatialized: bool,
    attenuation: Option<AttenuationRecord>,
    spatial: SpatialTransform,
    blend_bindings: Vec<BlendVoiceBinding>,
    core_bindings: Vec<CorePropertyBindingState>,
    blend_gain: f32,
    blend_target: f32,
    blend_step: f32,
    blend_remaining: u64,
    blend_dormant: bool,
    action_paused: bool,
    plugin: Option<PluginVoiceRuntime>,
}
#[derive(Debug)]
struct MixerGraph {
    buses: Vec<RuntimeBus>,
    by_id: BTreeMap<ResourceId, usize>,
    master: usize,
    process_order: Vec<usize>,
}
#[derive(Debug)]
struct RuntimeBus {
    parent: Option<usize>,
    gain_db: f32,
    sends: Vec<RuntimeSend>,
    processors: Vec<RuntimeDsp>,
}
#[derive(Debug, Clone, Copy)]
struct RuntimeSend {
    target: usize,
    kind: SendKind,
    gain: f32,
}
#[derive(Debug)]
enum RuntimeDsp {
    Gain(f32),
    Biquad {
        b0: f32,
        b1: f32,
        b2: f32,
        a1: f32,
        a2: f32,
        z1: Vec<f32>,
        z2: Vec<f32>,
    },
    Delay {
        buffer: Vec<f32>,
        write_frame: usize,
        delay_frames: usize,
        feedback: f32,
        mix: f32,
    },
    Compressor {
        threshold_db: f32,
        ratio: f32,
        attack_coefficient: f32,
        release_coefficient: f32,
        gain: f32,
    },
    Limiter {
        ceiling_db: f32,
        release_coefficient: f32,
        gain: f32,
    },
    WasmEffect {
        resource_id: ResourceId,
        instance: WasmPluginInstance,
        input_planar: Vec<f32>,
        output_planar: Vec<f32>,
        input_events: Vec<WasmEvent>,
        output_events: Vec<WasmEvent>,
        parameters: Vec<PluginParameterState>,
        fault_reported: bool,
    },
    WebClapEffect {
        resource_id: ResourceId,
        instance: WebClapInstance,
        output_interleaved: Vec<f32>,
        input_events: Vec<WebClapEvent>,
        parameters: Vec<PluginParameterState>,
        fault_reported: bool,
    },
}
#[derive(Debug)]
struct RenderState {
    sample_time: u64,
    faulted: bool,
    banks: Vec<Arc<BankGeneration>>,
    events: Vec<Option<ActiveEvent>>,
    voices: Vec<Option<Voice>>,
    free_voices: Vec<usize>,
    mixer: MixerGraph,
    bus_scratch: Vec<f32>,
    tuning: BTreeMap<(ResourceId, PropertyId), f32>,
    category_gain: BTreeMap<ResourceId, f32>,
    category_paused: BTreeMap<ResourceId, bool>,
    voice_serial: u64,
    physical_count: u32,
    retired_banks: Vec<RetiredBank>,
    retired_external: Vec<RetiredExternal>,
    snapshots: Vec<Option<ActiveSnapshot>>,
    listener: SpatialTransform,
    scheduled_parameters: Vec<ScheduledEventParameter>,
    scheduled_scope_parameters: Vec<ScheduledScopeParameter>,
    parameter_ramps: Vec<ActiveParameterRamp>,
    due_cues: Vec<DueCue>,
}
#[derive(Debug, Clone, Copy)]
struct ScheduledEventParameter {
    handle: RuntimeHandle,
    parameter: ResourceId,
    value: f32,
    runtime_sample_time: u64,
    insertion_serial: u64,
}
#[derive(Debug, Clone, Copy)]
struct ScheduledScopeParameter {
    scope: RuntimeHandle,
    parameter: ResourceId,
    value: f32,
    runtime_sample_time: u64,
    insertion_serial: u64,
}
#[derive(Debug, Clone, Copy)]
struct ActiveParameterRamp {
    handle: RuntimeHandle,
    parameter: ResourceId,
    start: f32,
    target: f32,
    duration_samples: u64,
    elapsed_samples: u64,
    insertion_serial: u64,
    reserved_slot: bool,
}
#[derive(Debug)]
struct RetiredBank {
    handle: RuntimeHandle,
    generation: Weak<BankGeneration>,
    logical_id: ResourceId,
}
#[derive(Debug)]
struct RetiredExternal {
    handle: RuntimeHandle,
    generation: Weak<ExternalGeneration>,
    user_data: u64,
}
#[derive(Debug, Clone)]
struct ActiveSnapshot {
    handle: RuntimeHandle,
    definition: SnapshotDefinition,
    activation_serial: u64,
    start_weight: f32,
    target_weight: f32,
    fade_total: u64,
    fade_elapsed: u64,
    releasing: bool,
}
impl ActiveSnapshot {
    fn weight_at(&self, frame: u64) -> f32 {
        if self.fade_total == 0 {
            return self.target_weight;
        }
        let elapsed = self.fade_elapsed.saturating_add(frame).min(self.fade_total);
        self.start_weight
            + (self.target_weight - self.start_weight) * (elapsed as f32 / self.fade_total as f32)
    }
}

#[derive(Debug)]
pub struct Runtime {
    config: RuntimeConfig,
    control: RuntimeControl,
    render: RenderState,
}
impl Runtime {
    pub fn new(config: RuntimeConfig) -> AuraliaResult<Self> {
        config.validate()?;
        let shared = Arc::new(Shared {
            commands: ArrayQueue::new(config.command_queue_capacity as usize),
            callbacks: ArrayQueue::new(config.callback_queue_capacity as usize),
            critical_callbacks: ArrayQueue::new(config.critical_callback_capacity as usize),
            diagnostics: ArrayQueue::new(config.diagnostic_queue_capacity as usize),
            decisions: ArrayQueue::new(config.profiler_queue_capacity as usize),
            retired_event_storage: ArrayQueue::new(config.max_event_instances as usize),
            retired_mixers: ArrayQueue::new(
                config.command_queue_capacity.saturating_add(1) as usize
            ),
            retired_publish_storage: ArrayQueue::new(config.command_queue_capacity as usize),
            control: Mutex::new(ControlState {
                banks: HandlePool::with_capacity(config.max_bank_handles),
                events: HandlePool::with_capacity(config.max_event_instances),
                snapshots: HandlePool::with_capacity(config.max_snapshot_instances),
                scopes: HandlePool::with_capacity(config.max_scope_handles),
                external_sources: HandlePool::with_capacity(config.max_event_instances),
                locale: "en".into(),
                mount_serial: 0,
                next_generation: 0,
                project_namespace: None,
                scheduled_scope_parameters: Vec::with_capacity(
                    config.command_queue_capacity as usize,
                ),
            }),
            next_event_serial: AtomicU64::new(0),
            next_snapshot_serial: AtomicU64::new(0),
            next_action_serial: AtomicU64::new(0),
            scheduled_action_slots: AtomicU32::new(0),
            runtime_sample_time: AtomicU64::new(0),
            event_states: (0..config.max_event_instances)
                .map(|_| std::sync::atomic::AtomicU8::new(u8::MAX))
                .collect(),
            event_positions: (0..config.max_event_instances)
                .map(|_| AtomicU64::new(0))
                .collect(),
            event_durations: (0..config.max_event_instances)
                .map(|_| AtomicU64::new(u64::MAX))
                .collect(),
            config: config.clone(),
        });
        let channels = config.output_layout.channels();
        let free_voices = (0..config.max_logical_voices as usize).rev().collect();
        let render = RenderState {
            sample_time: 0,
            faulted: false,
            banks: Vec::with_capacity(config.max_bank_handles as usize),
            events: (0..config.max_event_instances).map(|_| None).collect(),
            voices: (0..config.max_logical_voices).map(|_| None).collect(),
            free_voices,
            mixer: MixerGraph {
                buses: vec![RuntimeBus {
                    parent: None,
                    gain_db: 0.0,
                    sends: Vec::new(),
                    processors: Vec::new(),
                }],
                by_id: BTreeMap::from([(ResourceId::ZERO, 0)]),
                master: 0,
                process_order: vec![0],
            },
            bus_scratch: vec![
                0.0;
                config.max_mixer_buses as usize
                    * channels
                    * config.max_block_frames as usize
            ],
            tuning: BTreeMap::new(),
            category_gain: BTreeMap::new(),
            category_paused: BTreeMap::new(),
            voice_serial: 0,
            physical_count: 0,
            retired_banks: Vec::with_capacity(config.max_bank_handles as usize),
            retired_external: Vec::with_capacity(config.max_event_instances as usize),
            snapshots: (0..config.max_snapshot_instances).map(|_| None).collect(),
            listener: SpatialTransform::default(),
            scheduled_parameters: Vec::with_capacity(config.command_queue_capacity as usize),
            scheduled_scope_parameters: Vec::with_capacity(config.command_queue_capacity as usize),
            parameter_ramps: Vec::with_capacity(config.command_queue_capacity as usize),
            due_cues: Vec::with_capacity(config.max_actions_per_block as usize),
        };
        Ok(Self {
            config,
            control: RuntimeControl { shared },
            render,
        })
    }
    pub fn control(&self) -> RuntimeControl {
        self.control.clone()
    }
    pub fn sample_time(&self) -> u64 {
        self.render.sample_time
    }
    pub fn logical_voice_count(&self) -> u32 {
        self.render
            .voices
            .iter()
            .filter(|voice| voice.is_some())
            .count() as u32
    }
    pub fn physical_voice_count(&self) -> u32 {
        self.render.physical_count
    }
    pub fn render(&mut self, frames: u32, output: &mut [f32]) -> AuraliaResult<()> {
        let channels = self.config.output_layout.channels();
        if frames > self.config.max_block_frames || output.len() != frames as usize * channels {
            return Err(AuraliaError::InvalidArgument(
                "render buffer shape mismatch".into(),
            ));
        }
        output.fill(0.0);
        if self.render.faulted {
            return Err(AuraliaError::Internal("runtime is Faulted".into()));
        }
        self.consume_commands()?;
        let block_end = self.render.sample_time.saturating_add(frames as u64);
        let mut output_frame = 0_usize;
        loop {
            self.apply_due_scheduled_parameters()?;
            self.apply_active_parameter_ramps()?;
            self.process_due_cues()?;
            if self.render.sample_time >= block_end {
                self.finish_events();
                break;
            }
            // Activate events scheduled exactly at the current sample before processing
            // sample-zero actions. Future scheduled events are still activated by the
            // segment renderer so their audio delay remains sample accurate.
            self.activate_scheduled_events(1);
            self.process_due_cues()?;
            self.finish_events();
            let scheduled_end = self
                .render
                .scheduled_parameters
                .iter()
                .map(|scheduled| scheduled.runtime_sample_time)
                .chain(
                    self.render
                        .scheduled_scope_parameters
                        .iter()
                        .map(|scheduled| scheduled.runtime_sample_time),
                )
                .filter_map(|scheduled| {
                    (scheduled > self.render.sample_time && scheduled < block_end)
                        .then_some(scheduled)
                })
                .min()
                .unwrap_or(block_end);
            let cue_end = self.next_cue_boundary(block_end);
            let segment_end = if self.render.parameter_ramps.is_empty() {
                scheduled_end.min(cue_end)
            } else {
                scheduled_end
                    .min(cue_end)
                    .min(self.render.sample_time.saturating_add(1))
            };
            let segment_frames = u32::try_from(segment_end - self.render.sample_time)
                .map_err(|_| AuraliaError::Internal("render segment overflow".into()))?;
            let segment_samples = segment_frames as usize * channels;
            self.render_segment(
                segment_frames,
                &mut output[output_frame * channels..output_frame * channels + segment_samples],
            )?;
            self.advance_parameter_ramps(segment_frames as u64);
            output_frame += segment_frames as usize;
        }
        self.apply_due_scheduled_parameters()
    }
    fn next_cue_boundary(&self, block_end: u64) -> u64 {
        self.render
            .events
            .iter()
            .flatten()
            .filter_map(|event| {
                let cue = event.sealed.cues.get(event.next_cue)?;
                let paused = event.state == EventState::Paused
                    || event.sealed.categories.iter().any(|category| {
                        self.render
                            .category_paused
                            .get(category)
                            .copied()
                            .unwrap_or(false)
                    });
                if paused {
                    return None;
                }
                let time = if event.state == EventState::Scheduled {
                    event.scheduled_at.saturating_add(cue.sample_offset)
                } else if matches!(event.state, EventState::Active | EventState::Releasing) {
                    self.render
                        .sample_time
                        .saturating_add(cue.sample_offset.saturating_sub(event.position_samples))
                } else {
                    return None;
                };
                (time > self.render.sample_time && time < block_end).then_some(time)
            })
            .min()
            .unwrap_or(block_end)
    }
    fn process_due_cues(&mut self) -> AuraliaResult<()> {
        self.render.due_cues.clear();
        for event in self.render.events.iter_mut().flatten() {
            let category_paused = event.sealed.categories.iter().any(|category| {
                self.render
                    .category_paused
                    .get(category)
                    .copied()
                    .unwrap_or(false)
            });
            if !matches!(event.state, EventState::Active | EventState::Releasing) || category_paused
            {
                continue;
            }
            while let Some(cue) = event.sealed.cues.get(event.next_cue) {
                if cue.sample_offset > event.position_samples {
                    break;
                }
                if self.render.due_cues.len() < self.config.max_actions_per_block as usize {
                    self.render.due_cues.push(DueCue {
                        handle: event.sealed.handle,
                        event_resource: event.sealed.event.resource_id,
                        user_data: event.sealed.user_data,
                        event_serial: event.sealed.serial,
                        source_node: cue.source_node,
                        insertion_serial: cue.insertion_serial,
                        kind: cue.kind.clone(),
                    });
                } else {
                    if let CueKind::ApplySnapshot {
                        handle,
                        ref definition,
                        ..
                    } = cue.kind
                    {
                        let _ = self.control.shared.critical_callbacks.push(CallbackRecord {
                            struct_size: CallbackRecord::STRUCT_SIZE,
                            callback_type: CallbackType::SnapshotFinished,
                            runtime_sample_time: self.render.sample_time,
                            handle,
                            resource_id: definition.resource_id,
                            marker_or_user_id: 0,
                            flags: 1,
                            user_data: 0,
                        });
                    }
                    let _ = self.control.shared.diagnostics.push(Diagnostic {
                        severity: Severity::Warning,
                        code: 0x5301,
                        classification: DiagnosticClass::Recoverable,
                        runtime_sample_time: self.render.sample_time,
                        resource_id: Some(event.sealed.event.resource_id),
                        runtime_handle: Some(event.sealed.handle),
                        authoring_id: None,
                        message_template_id: 0x5301,
                        numeric_context: [self.config.max_actions_per_block as i64, 0, 0, 0],
                    });
                }
                event.completion_sample_time =
                    event.completion_sample_time.max(self.render.sample_time);
                event.next_cue += 1;
            }
        }
        self.render.due_cues.sort_unstable_by_key(|cue| {
            (
                cue_order(&cue.kind),
                cue.source_node,
                cue.insertion_serial,
                cue.event_serial,
            )
        });
        for index in 0..self.render.due_cues.len() {
            let cue = self.render.due_cues[index].clone();
            self.execute_due_cue(cue)?;
        }
        Ok(())
    }
    fn execute_due_cue(&mut self, cue: DueCue) -> AuraliaResult<()> {
        let callback = |callback_type, id| CallbackRecord {
            struct_size: CallbackRecord::STRUCT_SIZE,
            callback_type,
            runtime_sample_time: self.render.sample_time,
            handle: cue.handle,
            resource_id: cue.event_resource,
            marker_or_user_id: id,
            flags: 0,
            user_data: cue.user_data,
        };
        match cue.kind {
            CueKind::Marker(id) => {
                self.push_noncritical_callback(callback(CallbackType::Marker, id))
            }
            CueKind::User(id) => self.push_noncritical_callback(callback(CallbackType::User, id)),
            CueKind::Trigger(id) => {
                self.push_noncritical_callback(callback(CallbackType::Trigger, id))
            }
            CueKind::Action(Action::EmitCallback(id)) => {
                self.push_noncritical_callback(callback(CallbackType::User, id))
            }
            CueKind::Action(Action::Trigger(id)) => {
                self.push_noncritical_callback(callback(CallbackType::Trigger, id))
            }
            CueKind::ApplySnapshot {
                handle,
                definition,
                target_weight,
                fade,
                activation_serial,
            } => {
                let slot = handle.slot() as usize;
                if slot >= self.render.snapshots.len() || self.render.snapshots[slot].is_some() {
                    return self.runtime_fatal(0x5303);
                }
                self.render.snapshots[slot] = Some(ActiveSnapshot {
                    handle,
                    definition,
                    activation_serial,
                    start_weight: 0.0,
                    target_weight,
                    fade_total: fade.to_runtime_samples(self.config.sample_rate)?,
                    fade_elapsed: 0,
                    releasing: false,
                });
            }
            CueKind::Action(Action::Stop { target, fade }) => {
                let fade_samples = fade.to_runtime_samples(self.config.sample_rate)?;
                for voice in self
                    .render
                    .voices
                    .iter_mut()
                    .flatten()
                    .filter(|voice| voice.event_resource == target)
                {
                    voice.state = LogicalVoiceState::Releasing;
                    voice.release_remaining = fade_samples;
                }
                self.apply_action_to_targets(cue.handle, target, |runtime, handle| {
                    runtime.stop_event_now(handle, fade_samples)
                });
            }
            CueKind::Action(Action::Pause(target)) => {
                for voice in self
                    .render
                    .voices
                    .iter_mut()
                    .flatten()
                    .filter(|voice| voice.event_resource == target)
                {
                    voice.action_paused = true;
                }
                self.apply_action_to_targets(cue.handle, target, |runtime, handle| {
                    runtime.pause_event_now(handle, true)
                });
            }
            CueKind::Action(Action::Resume(target)) => {
                for voice in self
                    .render
                    .voices
                    .iter_mut()
                    .flatten()
                    .filter(|voice| voice.event_resource == target)
                {
                    voice.action_paused = false;
                }
                self.apply_action_to_targets(cue.handle, target, |runtime, handle| {
                    runtime.pause_event_now(handle, false)
                });
            }
            CueKind::Action(Action::SetParameter { target, value }) => {
                self.cancel_parameter_ramp(cue.handle, target);
                self.apply_event_parameter(cue.handle, target, value)?;
            }
            CueKind::Action(Action::RampParameter {
                target,
                value,
                duration,
            }) => {
                let duration_samples = duration.to_runtime_samples(self.config.sample_rate)?;
                if duration_samples == 0 {
                    self.cancel_parameter_ramp(cue.handle, target);
                    self.apply_event_parameter(cue.handle, target, value)?;
                } else {
                    self.cancel_parameter_ramp(cue.handle, target);
                    if self.render.parameter_ramps.len()
                        >= self.config.command_queue_capacity as usize
                    {
                        let _ = self.control.shared.diagnostics.push(Diagnostic {
                            severity: Severity::Warning,
                            code: 0x5301,
                            classification: DiagnosticClass::Recoverable,
                            runtime_sample_time: self.render.sample_time,
                            resource_id: Some(target),
                            runtime_handle: Some(cue.handle),
                            authoring_id: None,
                            message_template_id: 0x5301,
                            numeric_context: [self.config.command_queue_capacity as i64, 0, 0, 0],
                        });
                    } else {
                        let start = self
                            .current_event_parameter(cue.handle, target)
                            .unwrap_or(value);
                        self.render.parameter_ramps.push(ActiveParameterRamp {
                            handle: cue.handle,
                            parameter: target,
                            start,
                            target: value,
                            duration_samples,
                            elapsed_samples: 0,
                            insertion_serial: cue.insertion_serial,
                            reserved_slot: false,
                        });
                    }
                }
            }
            // Timeline state/switch values were folded into all later/same-sample
            // preplanned Play items during sealing. The due record establishes the
            // exact ordering point but needs no render-thread mutation.
            CueKind::Action(Action::SetState { .. } | Action::SetSwitch { .. }) => {}
            CueKind::Action(Action::Play(target)) => {
                let _ = self.control.shared.diagnostics.push(Diagnostic {
                    severity: Severity::Warning,
                    code: 0x5302,
                    classification: DiagnosticClass::Recoverable,
                    runtime_sample_time: self.render.sample_time,
                    resource_id: Some(target),
                    runtime_handle: Some(cue.handle),
                    authoring_id: None,
                    message_template_id: 0x5302,
                    numeric_context: [0; 4],
                });
            }
            CueKind::Action(Action::ReleaseSnapshot { target, fade }) => {
                let fade_samples = fade.to_runtime_samples(self.config.sample_rate)?;
                for snapshot in self
                    .render
                    .snapshots
                    .iter_mut()
                    .flatten()
                    .filter(|snapshot| {
                        snapshot.definition.resource_id == target && !snapshot.releasing
                    })
                {
                    let current = snapshot.weight_at(0);
                    snapshot.start_weight = current;
                    snapshot.target_weight = 0.0;
                    snapshot.fade_total = fade_samples;
                    snapshot.fade_elapsed = 0;
                    snapshot.releasing = true;
                }
            }
            CueKind::Action(Action::ApplySnapshot { .. }) => {
                return self.runtime_fatal(0x5304);
            }
        }
        Ok(())
    }
    fn push_noncritical_callback(&self, record: CallbackRecord) {
        if self.control.shared.callbacks.push(record).is_err() {
            let _ = self.control.shared.diagnostics.push(Diagnostic {
                severity: Severity::Warning,
                code: 0x4002,
                classification: DiagnosticClass::Recoverable,
                runtime_sample_time: record.runtime_sample_time,
                resource_id: Some(record.resource_id),
                runtime_handle: Some(record.handle),
                authoring_id: None,
                message_template_id: 0x4002,
                numeric_context: [
                    record.marker_or_user_id as i64,
                    record.callback_type as i64,
                    0,
                    0,
                ],
            });
        }
    }
    fn apply_action_to_targets(
        &mut self,
        source: RuntimeHandle,
        target: ResourceId,
        mut apply: impl FnMut(&mut Self, RuntimeHandle),
    ) {
        let mut last_serial = 0;
        loop {
            let next = self
                .render
                .events
                .iter()
                .flatten()
                .filter(|event| {
                    event.sealed.serial > last_serial
                        && if target == ResourceId::ZERO {
                            event.sealed.handle == source
                        } else {
                            event.sealed.event.resource_id == target
                        }
                })
                .min_by_key(|event| event.sealed.serial)
                .map(|event| (event.sealed.serial, event.sealed.handle));
            let Some((serial, handle)) = next else { break };
            last_serial = serial;
            apply(self, handle);
        }
    }
    fn stop_event_now(&mut self, handle: RuntimeHandle, fade_samples: u64) {
        for voice in self
            .render
            .voices
            .iter_mut()
            .flatten()
            .filter(|voice| voice.event == handle)
        {
            voice.state = LogicalVoiceState::Releasing;
            voice.release_remaining = fade_samples;
        }
        if let Some(event) = self
            .render
            .events
            .get_mut(handle.slot() as usize)
            .and_then(Option::as_mut)
        {
            event.state = EventState::Releasing;
            self.control.shared.event_states[handle.slot() as usize]
                .store(EventState::Releasing as u8, Ordering::Release);
        }
    }
    fn pause_event_now(&mut self, handle: RuntimeHandle, pause: bool) {
        if let Some(event) = self
            .render
            .events
            .get_mut(handle.slot() as usize)
            .and_then(Option::as_mut)
        {
            event.state = if pause {
                EventState::Paused
            } else {
                EventState::Active
            };
            self.control.shared.event_states[handle.slot() as usize]
                .store(event.state as u8, Ordering::Release);
        }
    }
    fn apply_due_scheduled_parameters(&mut self) -> AuraliaResult<()> {
        loop {
            let event = self
                .render
                .scheduled_parameters
                .iter()
                .enumerate()
                .filter(|(_, scheduled)| scheduled.runtime_sample_time <= self.render.sample_time)
                .min_by_key(|(_, scheduled)| {
                    (scheduled.runtime_sample_time, scheduled.insertion_serial)
                })
                .map(|(index, scheduled)| {
                    (
                        index,
                        scheduled.runtime_sample_time,
                        scheduled.insertion_serial,
                    )
                });
            let scope = self
                .render
                .scheduled_scope_parameters
                .iter()
                .enumerate()
                .filter(|(_, scheduled)| scheduled.runtime_sample_time <= self.render.sample_time)
                .min_by_key(|(_, scheduled)| {
                    (scheduled.runtime_sample_time, scheduled.insertion_serial)
                })
                .map(|(index, scheduled)| {
                    (
                        index,
                        scheduled.runtime_sample_time,
                        scheduled.insertion_serial,
                    )
                });
            let take_scope = match (event, scope) {
                (None, None) => return Ok(()),
                (None, Some(_)) => true,
                (Some(_), None) => false,
                (Some((_, event_time, event_serial)), Some((_, scope_time, scope_serial))) => {
                    (scope_time, scope_serial) < (event_time, event_serial)
                }
            };
            if take_scope {
                let (index, _, _) = scope.expect("scope schedule present");
                let scheduled = self.render.scheduled_scope_parameters.swap_remove(index);
                self.control
                    .shared
                    .scheduled_action_slots
                    .fetch_sub(1, Ordering::AcqRel);
                self.apply_scope_parameter(scheduled.scope, scheduled.parameter, scheduled.value)?;
                continue;
            }
            let Some((index, _, _)) = event else {
                return Ok(());
            };
            let scheduled = self.render.scheduled_parameters.swap_remove(index);
            self.control
                .shared
                .scheduled_action_slots
                .fetch_sub(1, Ordering::AcqRel);
            self.cancel_parameter_ramp(scheduled.handle, scheduled.parameter);
            self.apply_event_parameter(scheduled.handle, scheduled.parameter, scheduled.value)?;
        }
    }
    fn apply_active_parameter_ramps(&mut self) -> AuraliaResult<()> {
        self.render
            .parameter_ramps
            .sort_unstable_by_key(|ramp| ramp.insertion_serial);
        let mut index = 0;
        while index < self.render.parameter_ramps.len() {
            let ramp = self.render.parameter_ramps[index];
            let amount =
                (ramp.elapsed_samples as f64 / ramp.duration_samples as f64).clamp(0.0, 1.0) as f32;
            let value = ramp.start + (ramp.target - ramp.start) * amount;
            self.apply_event_parameter(ramp.handle, ramp.parameter, value)?;
            if ramp.elapsed_samples >= ramp.duration_samples {
                self.render.parameter_ramps.remove(index);
                if ramp.reserved_slot {
                    self.control
                        .shared
                        .scheduled_action_slots
                        .fetch_sub(1, Ordering::AcqRel);
                }
            } else {
                index += 1;
            }
        }
        Ok(())
    }
    fn advance_parameter_ramps(&mut self, frames: u64) {
        for ramp in &mut self.render.parameter_ramps {
            ramp.elapsed_samples = ramp
                .elapsed_samples
                .saturating_add(frames)
                .min(ramp.duration_samples);
        }
    }
    fn render_segment(&mut self, frames: u32, output: &mut [f32]) -> AuraliaResult<()> {
        let channels = self.config.output_layout.channels();
        self.activate_scheduled_events(frames);
        let bus_count = self.render.mixer.buses.len();
        let needed = bus_count * frames as usize * channels;
        if needed > self.render.bus_scratch.len() {
            return self.runtime_fatal(0x5001);
        }
        self.render.bus_scratch[..needed].fill(0.0);
        for slot in 0..self.render.voices.len() {
            if let Some(mut voice) = self.render.voices[slot].take() {
                if voice.state == LogicalVoiceState::Virtual
                    && !voice.blend_dormant
                    && voice.external_wait_slot.is_none()
                    && voice.blend_target > f32::EPSILON
                    && self.render.physical_count < self.config.max_physical_voices
                {
                    voice.state = LogicalVoiceState::Physical;
                    self.render.physical_count += 1;
                }
                let paused = self
                    .render
                    .events
                    .get(voice.event.slot() as usize)
                    .and_then(Option::as_ref)
                    .is_some_and(|event| {
                        event.state == EventState::Paused
                            || event.sealed.categories.iter().any(|category| {
                                self.render
                                    .category_paused
                                    .get(category)
                                    .copied()
                                    .unwrap_or(false)
                            })
                    })
                    || voice.action_paused;
                if paused {
                    self.render.voices[slot] = Some(voice);
                    continue;
                }
                let was_physical = voice.state == LogicalVoiceState::Physical;
                let completion_sample_time = if voice.plugin.is_some() {
                    render_plugin_voice(
                        &self.config,
                        &self.render.mixer,
                        &mut self.render.bus_scratch,
                        frames,
                        &mut voice,
                        self.render.sample_time,
                        &self.render.snapshots,
                        &self.render.tuning,
                        &self.control.shared.diagnostics,
                    )
                } else {
                    render_voice(
                        &self.config,
                        &self.render.mixer,
                        &mut self.render.bus_scratch,
                        frames,
                        &mut voice,
                        self.render.sample_time,
                        &self.render.snapshots,
                        &self.render.tuning,
                        self.render.listener,
                    )
                };
                if was_physical && voice.state != LogicalVoiceState::Physical {
                    self.render.physical_count = self.render.physical_count.saturating_sub(1);
                }
                if let Some(completion_sample_time) = completion_sample_time {
                    if voice.external_wait_timed_out {
                        let _ = self.control.shared.diagnostics.push(Diagnostic {
                            severity: Severity::Error,
                            code: 0x5201,
                            classification: DiagnosticClass::InstanceFatal,
                            runtime_sample_time: completion_sample_time,
                            resource_id: voice.external_wait_slot,
                            runtime_handle: Some(voice.event),
                            authoring_id: None,
                            message_template_id: 0x5201,
                            numeric_context: [0; 4],
                        });
                    }
                    if voice.state == LogicalVoiceState::Physical {
                        self.render.physical_count = self.render.physical_count.saturating_sub(1)
                    }
                    self.render.free_voices.push(slot);
                    if let Some(event) = self
                        .render
                        .events
                        .get_mut(voice.event.slot() as usize)
                        .and_then(Option::as_mut)
                    {
                        event.remaining_voices = event.remaining_voices.saturating_sub(1);
                        event.completion_sample_time =
                            event.completion_sample_time.max(completion_sample_time);
                        event.retired_voices.push(voice);
                    } else {
                        std::mem::forget(voice);
                        return self.runtime_fatal(0x5005);
                    }
                } else {
                    self.render.voices[slot] = Some(voice)
                }
            }
        }
        for (slot, event) in self.render.events.iter_mut().enumerate() {
            if let Some(event) = event {
                let category_paused = event.sealed.categories.iter().any(|category| {
                    self.render
                        .category_paused
                        .get(category)
                        .copied()
                        .unwrap_or(false)
                });
                if matches!(event.state, EventState::Active | EventState::Releasing)
                    && !category_paused
                {
                    let active_frames = if event.scheduled_at > self.render.sample_time {
                        self.render
                            .sample_time
                            .saturating_add(frames as u64)
                            .saturating_sub(event.scheduled_at)
                    } else {
                        frames as u64
                    };
                    event.position_samples = event.position_samples.saturating_add(active_frames);
                    self.control.shared.event_positions[slot]
                        .store(event.position_samples, Ordering::Release);
                }
            }
        }
        mix_buses(
            &self.config,
            &mut self.render.mixer,
            &mut self.render.bus_scratch,
            &self.render.snapshots,
            frames,
            output,
            self.render.sample_time,
            &self.control.shared.diagnostics,
        );
        self.advance_snapshots(frames as u64);
        self.finish_events();
        self.finish_retired_banks();
        self.finish_retired_external();
        self.render.sample_time = self.render.sample_time.saturating_add(frames as u64);
        self.control
            .shared
            .runtime_sample_time
            .store(self.render.sample_time, Ordering::Release);
        Ok(())
    }
    fn consume_commands(&mut self) -> AuraliaResult<()> {
        while let Some(command) = self.control.shared.commands.pop() {
            match command {
                Command::PublishBank {
                    bank,
                    mixer,
                    retired,
                } => {
                    self.render.banks.retain(|b| {
                        !(b.logical_id == bank.logical_id && b.generation < bank.generation)
                    });
                    self.render.banks.push(bank);
                    let old_mixer = std::mem::replace(&mut self.render.mixer, mixer);
                    self.retire_mixer(old_mixer);
                    for old in retired.iter() {
                        self.render.retired_banks.push(RetiredBank {
                            handle: old.handle,
                            generation: Arc::downgrade(&old.generation),
                            logical_id: old.generation.logical_id,
                        });
                    }
                    if let Err(retired) = self.control.shared.retired_publish_storage.push(retired)
                    {
                        std::mem::forget(retired);
                        return self.runtime_fatal(0x5004);
                    }
                }
                Command::RetireBank {
                    handle,
                    generation,
                    mixer,
                } => {
                    self.render
                        .banks
                        .retain(|bank| !Arc::ptr_eq(bank, &generation));
                    let old_mixer = std::mem::replace(&mut self.render.mixer, mixer);
                    self.retire_mixer(old_mixer);
                    self.render.retired_banks.push(RetiredBank {
                        handle,
                        generation: Arc::downgrade(&generation),
                        logical_id: generation.logical_id,
                    });
                }
                Command::ResetPluginMixer { mixer } => {
                    let old_mixer = std::mem::replace(&mut self.render.mixer, mixer);
                    self.retire_mixer(old_mixer);
                }
                Command::Start {
                    sealed,
                    voices,
                    retired_voices,
                } => self.start_event(sealed, voices, retired_voices)?,
                Command::Stop {
                    handle,
                    fade_samples,
                } => {
                    for v in self
                        .render
                        .voices
                        .iter_mut()
                        .flatten()
                        .filter(|v| v.event == handle)
                    {
                        v.state = LogicalVoiceState::Releasing;
                        v.release_remaining = fade_samples
                    }
                    if let Some(e) = self
                        .render
                        .events
                        .get_mut(handle.slot() as usize)
                        .and_then(Option::as_mut)
                    {
                        e.state = EventState::Releasing;
                        self.control.shared.event_states[handle.slot() as usize]
                            .store(EventState::Releasing as u8, Ordering::Release)
                    }
                }
                Command::Pause { handle, pause } => {
                    if let Some(e) = self
                        .render
                        .events
                        .get_mut(handle.slot() as usize)
                        .and_then(Option::as_mut)
                    {
                        e.state = if pause {
                            EventState::Paused
                        } else {
                            EventState::Active
                        };
                        self.control.shared.event_states[handle.slot() as usize]
                            .store(e.state as u8, Ordering::Release)
                    }
                }
                Command::Seek {
                    handle,
                    position_samples,
                } => {
                    for voice in self
                        .render
                        .voices
                        .iter_mut()
                        .flatten()
                        .filter(|voice| voice.event == handle)
                    {
                        if position_samples < voice.schedule_offset {
                            voice.delay_remaining = voice.schedule_offset - position_samples;
                            voice.cursor = voice.start_frame as f64;
                        } else {
                            voice.delay_remaining = 0;
                            voice.cursor = voice.start_frame as f64
                                + (position_samples - voice.schedule_offset) as f64 * voice.step;
                            normalize_voice_cursor(voice);
                        }
                    }
                    if let Some(event) = self
                        .render
                        .events
                        .get_mut(handle.slot() as usize)
                        .and_then(Option::as_mut)
                    {
                        event.position_samples = position_samples;
                        event.next_cue = event
                            .sealed
                            .cues
                            .partition_point(|cue| cue.sample_offset < position_samples);
                        self.control.shared.event_positions[handle.slot() as usize]
                            .store(position_samples, Ordering::Release);
                    }
                }
                Command::SetEventParameter {
                    handle,
                    parameter,
                    value,
                } => {
                    self.cancel_parameter_ramp(handle, parameter);
                    self.apply_event_parameter(handle, parameter, value)?
                }
                Command::SetEventParameterAt {
                    handle,
                    parameter,
                    value,
                    runtime_sample_time,
                    insertion_serial,
                } => self
                    .render
                    .scheduled_parameters
                    .push(ScheduledEventParameter {
                        handle,
                        parameter,
                        value,
                        runtime_sample_time,
                        insertion_serial,
                    }),
                Command::SetScopeParameter {
                    scope,
                    parameter,
                    value,
                } => self.apply_scope_parameter(scope, parameter, value)?,
                Command::SetScopeParameterAt {
                    scope,
                    parameter,
                    value,
                    runtime_sample_time,
                    insertion_serial,
                } => self
                    .render
                    .scheduled_scope_parameters
                    .push(ScheduledScopeParameter {
                        scope,
                        parameter,
                        value,
                        runtime_sample_time,
                        insertion_serial,
                    }),
                Command::RampEventParameter {
                    handle,
                    parameter,
                    target,
                    duration_samples,
                    insertion_serial,
                } => {
                    if let Some(index) = self
                        .render
                        .parameter_ramps
                        .iter()
                        .position(|ramp| ramp.handle == handle && ramp.parameter == parameter)
                    {
                        let replaced = self.render.parameter_ramps.swap_remove(index);
                        if replaced.reserved_slot {
                            self.control
                                .shared
                                .scheduled_action_slots
                                .fetch_sub(1, Ordering::AcqRel);
                        }
                    }
                    let start = self
                        .current_event_parameter(handle, parameter)
                        .unwrap_or(target);
                    self.render.parameter_ramps.push(ActiveParameterRamp {
                        handle,
                        parameter,
                        start,
                        target,
                        duration_samples,
                        elapsed_samples: 0,
                        insertion_serial,
                        reserved_slot: true,
                    });
                }
                Command::SetTuning {
                    resource,
                    property,
                    value,
                } => {
                    self.render.tuning.insert((resource, property), value);
                }
                Command::RemoveTuning { resource, property } => {
                    self.render.tuning.remove(&(resource, property));
                }
                Command::ClearTuning => self.render.tuning.clear(),
                Command::SetCategoryGain { category, gain_db } => {
                    self.render.category_gain.insert(category, gain_db);
                    for voice in self
                        .render
                        .voices
                        .iter_mut()
                        .flatten()
                        .filter(|voice| voice.categories.contains(&category))
                    {
                        let category_db = voice.category_default_db
                            + voice
                                .categories
                                .iter()
                                .filter_map(|id| self.render.category_gain.get(id))
                                .sum::<f32>();
                        voice.gain = voice.base_gain * db_to_gain(category_db);
                        voice.audibility_q8 =
                            round_q8(20.0 * voice.base_gain.max(1e-9).log10() + category_db);
                    }
                }
                Command::SetCategoryPause { category, paused } => {
                    self.render.category_paused.insert(category, paused);
                }
                Command::StopCategory {
                    category,
                    fade_samples,
                } => {
                    for voice in self
                        .render
                        .voices
                        .iter_mut()
                        .flatten()
                        .filter(|voice| voice.categories.contains(&category))
                    {
                        voice.state = LogicalVoiceState::Releasing;
                        voice.release_remaining = fade_samples
                    }
                    for (slot, event) in self.render.events.iter_mut().enumerate() {
                        if let Some(event) = event {
                            if event.sealed.categories.contains(&category) {
                                event.state = EventState::Releasing;
                                self.control.shared.event_states[slot]
                                    .store(EventState::Releasing as u8, Ordering::Release)
                            }
                        }
                    }
                }
                Command::StopScopes { scopes } => {
                    for voice in self.render.voices.iter_mut().flatten().filter(|voice| {
                        self.render.events[voice.event.slot() as usize]
                            .as_ref()
                            .and_then(|event| event.sealed.scope)
                            .is_some_and(|scope| scopes.contains(&scope))
                    }) {
                        voice.state = LogicalVoiceState::Releasing;
                        voice.release_remaining = 0;
                    }
                    for (slot, event) in self.render.events.iter_mut().enumerate() {
                        if let Some(event) = event {
                            if event
                                .sealed
                                .scope
                                .is_some_and(|scope| scopes.contains(&scope))
                            {
                                event.state = EventState::Releasing;
                                self.control.shared.event_states[slot]
                                    .store(EventState::Releasing as u8, Ordering::Release);
                            }
                        }
                    }
                }
                Command::RetireExternal {
                    handle,
                    generation,
                    user_data,
                } => self.render.retired_external.push(RetiredExternal {
                    handle,
                    generation,
                    user_data,
                }),
                Command::BindExternal {
                    event,
                    slot,
                    binding,
                } => {
                    for voice in self.render.voices.iter_mut().flatten().filter(|voice| {
                        voice.event == event && voice.external_wait_slot == Some(slot)
                    }) {
                        if let Some(stream) = &binding.stream {
                            let media = binding.media.as_ref().expect("AudioStream placeholder");
                            voice.media = media.clone();
                            voice.cursor = 0.0;
                            voice.start_frame = 0;
                            voice.end_frame = 1;
                            voice.loop_range = Some((0, 1));
                            voice.step = 1.0;
                            voice.external_stream = Some(stream.clone());
                        } else if let Some(media) = &binding.media {
                            voice.media = media.clone();
                            voice.cursor = 0.0;
                            voice.start_frame = 0;
                            voice.end_frame = media.frame_count();
                            voice.loop_range = None;
                            voice.step = media.sample_rate as f64 / self.config.sample_rate as f64;
                            voice.external_stream = None;
                        }
                        voice.external_owner = binding.owner.clone();
                        voice.external_wait_slot = None;
                        voice.external_wait_remaining = 0;
                        voice.external_wait_timed_out = false;
                    }
                }
                Command::ApplySnapshot {
                    handle,
                    definition,
                    target_weight,
                    fade_samples,
                    activation_serial,
                } => {
                    let slot = handle.slot() as usize;
                    if slot >= self.render.snapshots.len() || self.render.snapshots[slot].is_some()
                    {
                        return Err(AuraliaError::InvalidHandle);
                    }
                    self.render.snapshots[slot] = Some(ActiveSnapshot {
                        handle,
                        definition,
                        activation_serial,
                        start_weight: 0.0,
                        target_weight,
                        fade_total: fade_samples,
                        fade_elapsed: 0,
                        releasing: false,
                    });
                }
                Command::SetSnapshotWeight {
                    handle,
                    target_weight,
                    fade_samples,
                    releasing,
                } => {
                    let snapshot = self
                        .render
                        .snapshots
                        .get_mut(handle.slot() as usize)
                        .and_then(Option::as_mut)
                        .ok_or(AuraliaError::InvalidHandle)?;
                    let current = snapshot.weight_at(0);
                    snapshot.start_weight = current;
                    snapshot.target_weight = target_weight;
                    snapshot.fade_total = fade_samples;
                    snapshot.fade_elapsed = 0;
                    snapshot.releasing = releasing;
                }
                Command::SetListenerSpatial(transform) => self.render.listener = transform,
                Command::SetEventSpatial { handle, transform } => {
                    if self
                        .render
                        .events
                        .get(handle.slot() as usize)
                        .and_then(Option::as_ref)
                        .is_none()
                    {
                        return Err(AuraliaError::InvalidHandle);
                    }
                    for voice in self
                        .render
                        .voices
                        .iter_mut()
                        .flatten()
                        .filter(|voice| voice.event == handle)
                    {
                        voice.spatial = transform;
                    }
                }
            }
        }
        Ok(())
    }
    fn apply_event_parameter(
        &mut self,
        handle: RuntimeHandle,
        parameter: ResourceId,
        value: f32,
    ) -> AuraliaResult<()> {
        for index in 0..self.render.voices.len() {
            if self.render.voices[index]
                .as_ref()
                .is_some_and(|voice| voice.event == handle)
            {
                self.apply_parameter_to_voice(
                    index,
                    parameter,
                    value,
                    ParameterOrigin::Instance,
                    |_| true,
                )?;
            }
        }
        Ok(())
    }
    fn apply_scope_parameter(
        &mut self,
        scope: RuntimeHandle,
        parameter: ResourceId,
        value: f32,
    ) -> AuraliaResult<()> {
        for index in 0..self.render.voices.len() {
            let Some(event_handle) = self.render.voices[index].as_ref().map(|voice| voice.event)
            else {
                continue;
            };
            let Some(event) = self
                .render
                .events
                .get(event_handle.slot() as usize)
                .and_then(Option::as_ref)
            else {
                continue;
            };
            let Some(target_depth) = event
                .sealed
                .scope_chain
                .iter()
                .position(|candidate| *candidate == scope)
            else {
                continue;
            };
            let Some(control) = event.sealed.bank.program.controls.iter().find(|control| {
                control.resource_id == parameter
                    && control.kind == ControlKind::Parameter
                    && control.value_type == ControlValueType::F32
            }) else {
                continue;
            };
            let value = value.clamp(
                control.min.unwrap_or(f32::NEG_INFINITY),
                control.max.unwrap_or(f32::INFINITY),
            );
            let chain = event.sealed.scope_chain.clone();
            self.apply_parameter_to_voice(
                index,
                parameter,
                value,
                ParameterOrigin::Scope(scope),
                |origin| match origin {
                    ParameterOrigin::Instance => false,
                    ParameterOrigin::Default => true,
                    ParameterOrigin::Scope(current) => chain
                        .iter()
                        .position(|candidate| *candidate == current)
                        .is_none_or(|current_depth| current_depth <= target_depth),
                },
            )?;
        }
        Ok(())
    }
    fn apply_parameter_to_voice(
        &mut self,
        voice_index: usize,
        parameter: ResourceId,
        value: f32,
        origin: ParameterOrigin,
        mut applies: impl FnMut(ParameterOrigin) -> bool,
    ) -> AuraliaResult<()> {
        let Some(voice) = self.render.voices[voice_index].as_mut() else {
            return Ok(());
        };
        let mut release_samples = 0_u64;
        let mut blend_changed = false;
        for binding in &mut voice.blend_bindings {
            if binding.parameter == parameter && applies(binding.origin) {
                binding.current_value = value;
                binding.origin = origin;
                binding.factor =
                    blend_point_factor(&binding.points, binding.point_index, value, binding.curve);
                release_samples = release_samples.max(
                    binding
                        .release
                        .to_runtime_samples(self.config.sample_rate)?,
                );
                blend_changed = true;
            }
        }
        let mut bound_priority = None;
        let mut bound_spatial = None;
        for binding in &mut voice.core_bindings {
            if binding.source != parameter || !applies(binding.origin) {
                continue;
            }
            binding.current_source = value;
            binding.origin = origin;
            binding.value = evaluate_binding_curve(
                &binding.points,
                binding.interpolation,
                binding.current_source,
            );
            match binding.property {
                PropertyId::PRIORITY => {
                    bound_priority = Some(binding.value.round().clamp(0.0, 255.0) as u8)
                }
                PropertyId::SPATIAL_MODE => bound_spatial = Some(binding.value >= 0.5),
                _ => {}
            }
        }
        if let Some(priority) = bound_priority {
            voice.priority = priority;
        }
        if let Some(spatialized) = bound_spatial {
            voice.spatialized = spatialized;
        }
        if let Some(plugin) = &mut voice.plugin {
            for binding in &mut plugin.parameter_bindings {
                if binding.source != parameter || !applies(binding.origin) {
                    continue;
                }
                binding.current_source = value;
                binding.origin = origin;
                let target_value = evaluate_binding_curve(
                    &binding.points,
                    binding.interpolation,
                    binding.current_source,
                );
                if let Some(target) = plugin
                    .parameters
                    .iter_mut()
                    .find(|target| target.parameter_id == binding.target_parameter)
                {
                    target.default_value = target_value;
                    target.initialized = false;
                }
            }
        }
        if !blend_changed {
            return Ok(());
        }
        let target = voice
            .blend_bindings
            .iter()
            .map(|binding| binding.factor)
            .product::<f32>();
        if target > f32::EPSILON && voice.blend_dormant {
            voice.cursor = voice.start_frame as f64;
            voice.delay_remaining = 0;
            voice.blend_dormant = false;
            if self.render.physical_count < self.config.max_physical_voices {
                voice.state = LogicalVoiceState::Physical;
                self.render.physical_count += 1;
            } else {
                voice.state = LogicalVoiceState::Virtual;
            }
        }
        voice.blend_target = target;
        voice.blend_remaining = release_samples;
        if release_samples == 0 {
            voice.blend_gain = target;
            voice.blend_step = 0.0;
            if target <= f32::EPSILON {
                if voice.state == LogicalVoiceState::Physical {
                    self.render.physical_count = self.render.physical_count.saturating_sub(1);
                }
                voice.state = LogicalVoiceState::Virtual;
                voice.blend_dormant = true;
            }
        } else {
            voice.blend_step = (target - voice.blend_gain) / release_samples as f32;
        }
        Ok(())
    }
    fn current_event_parameter(&self, handle: RuntimeHandle, parameter: ResourceId) -> Option<f32> {
        self.render
            .voices
            .iter()
            .flatten()
            .filter(|voice| voice.event == handle)
            .flat_map(|voice| voice.blend_bindings.iter())
            .find(|binding| binding.parameter == parameter)
            .map(|binding| binding.current_value)
    }
    fn cancel_parameter_ramp(&mut self, handle: RuntimeHandle, parameter: ResourceId) {
        if let Some(index) = self
            .render
            .parameter_ramps
            .iter()
            .position(|ramp| ramp.handle == handle && ramp.parameter == parameter)
        {
            let ramp = self.render.parameter_ramps.swap_remove(index);
            if ramp.reserved_slot {
                self.control
                    .shared
                    .scheduled_action_slots
                    .fetch_sub(1, Ordering::AcqRel);
            }
        }
    }
    fn start_event(
        &mut self,
        sealed: Arc<SealedEvent>,
        mut voices: Vec<PreparedVoicePlan>,
        retired_voices: Vec<Voice>,
    ) -> AuraliaResult<()> {
        let event_slot = sealed.handle.slot() as usize;
        if event_slot >= self.render.events.len() || self.render.events[event_slot].is_some() {
            return Err(AuraliaError::InvalidHandle);
        }
        let mut count = 0;
        let plan_count = voices.len();
        if plan_count <= self.render.free_voices.len() {
            for _ in 0..plan_count {
                let plan = voices.pop().expect("bounded plan count");
                match self.spawn_voice(&sealed, plan)? {
                    SpawnVoiceResult::Spawned => count += 1,
                    SpawnVoiceResult::Rejected(plan) => voices.insert(0, plan),
                }
            }
        } else {
            let _ = self.control.shared.diagnostics.push(Diagnostic {
                severity: Severity::Error,
                code: 0x5202,
                classification: DiagnosticClass::InstanceFatal,
                runtime_sample_time: self.render.sample_time,
                resource_id: Some(sealed.event.resource_id),
                runtime_handle: Some(sealed.handle),
                authoring_id: None,
                message_template_id: 0x5202,
                numeric_context: [
                    plan_count as i64,
                    self.render.free_voices.len() as i64,
                    0,
                    0,
                ],
            });
        }
        let state = EventState::Scheduled;
        self.render.events[event_slot] = Some(ActiveEvent {
            sealed: sealed.clone(),
            state,
            remaining_voices: count,
            position_samples: 0,
            scheduled_at: sealed.scheduled_at,
            next_cue: 0,
            completion_sample_time: sealed.scheduled_at,
            start_storage: voices,
            retired_voices,
        });
        self.control.shared.event_states[event_slot].store(state as u8, Ordering::Release);
        Ok(())
    }
    fn activate_scheduled_events(&mut self, frames: u32) {
        let block_end = self.render.sample_time.saturating_add(frames as u64);
        for (slot, event) in self.render.events.iter_mut().enumerate() {
            let Some(event) = event else { continue };
            if event.state != EventState::Scheduled || event.scheduled_at >= block_end {
                continue;
            }
            event.state = if event.remaining_voices == 0 && event.sealed.cues.is_empty() {
                EventState::FinishedBeforeAudible
            } else {
                EventState::Active
            };
            self.control.shared.event_states[slot].store(event.state as u8, Ordering::Release);
            let _ = self.control.shared.critical_callbacks.push(CallbackRecord {
                struct_size: CallbackRecord::STRUCT_SIZE,
                callback_type: CallbackType::EventStarted,
                runtime_sample_time: event.scheduled_at.max(self.render.sample_time),
                handle: event.sealed.handle,
                resource_id: event.sealed.event.resource_id,
                marker_or_user_id: 0,
                flags: 0,
                user_data: event.sealed.user_data,
            });
        }
    }
    fn spawn_voice(
        &mut self,
        sealed: &SealedEvent,
        prepared: PreparedVoicePlan,
    ) -> AuraliaResult<SpawnVoiceResult> {
        let plan = &prepared.plan;
        let slot = self
            .render
            .free_voices
            .pop()
            .ok_or(AuraliaError::ResourceExhausted("logical voices"))?;
        self.render.voice_serial += 1;
        let serial = self.render.voice_serial;
        let category_default_db = sealed
            .bank
            .program
            .categories
            .iter()
            .filter(|definition| plan.categories.contains(&definition.resource_id))
            .map(|definition| definition.default_gain_db)
            .sum::<f32>();
        let bound_priority = plan
            .core_bindings
            .iter()
            .find(|binding| binding.property == PropertyId::PRIORITY)
            .map_or(i32::from(plan.priority), |binding| {
                binding.value.round().clamp(0.0, 255.0) as i32
            });
        let effective_priority = (bound_priority
            + sealed
                .bank
                .program
                .categories
                .iter()
                .filter(|definition| plan.categories.contains(&definition.resource_id))
                .map(|definition| i32::from(definition.priority_offset))
                .sum::<i32>())
        .clamp(0, 255) as u8;
        let blend_gain = plan
            .blend_bindings
            .iter()
            .map(|binding| binding.factor)
            .product::<f32>();
        let blend_dormant = !plan.blend_bindings.is_empty() && blend_gain <= f32::EPSILON;
        let waits_for_external = plan.external_wait.is_some();
        let gain_db = 20.0 * (plan.gain * blend_gain).max(1e-9).log10()
            + category_default_db
            + plan
                .categories
                .iter()
                .filter_map(|id| self.render.category_gain.get(id))
                .sum::<f32>();
        let category_db = category_default_db
            + plan
                .categories
                .iter()
                .filter_map(|id| self.render.category_gain.get(id))
                .sum::<f32>();
        let audibility_q8 = round_q8(gain_db);
        let mut state = if blend_dormant || waits_for_external {
            LogicalVoiceState::Virtual
        } else {
            LogicalVoiceState::Physical
        };
        if !blend_dormant && !waits_for_external {
            for definition in sealed
                .bank
                .program
                .categories
                .iter()
                .filter(|definition| plan.categories.contains(&definition.resource_id))
            {
                let Some(limit) = definition.limit.filter(|limit| *limit > 0) else {
                    continue;
                };
                let active = self
                    .render
                    .voices
                    .iter()
                    .flatten()
                    .filter(|voice| {
                        voice.categories.contains(&definition.resource_id)
                            && voice.state == LogicalVoiceState::Physical
                    })
                    .count() as u32;
                if active < limit {
                    continue;
                }
                match definition.policy {
                    LimitPolicy::RejectNew => {
                        self.render.free_voices.push(slot);
                        let _ = self.control.shared.decisions.push(VoiceDecision {
                            runtime_sample_time: self.render.sample_time,
                            kind: VoiceDecisionKind::Reject,
                            reason: 2,
                            victim: ResourceId::ZERO,
                            winner: plan.resource_id,
                            victim_handle: RuntimeHandle::INVALID,
                            winner_handle: sealed.handle,
                            victim_priority: 0,
                            winner_priority: effective_priority,
                            victim_audibility_q8: 0,
                            winner_audibility_q8: audibility_q8,
                            victim_start: 0,
                            winner_start: self.render.sample_time,
                            victim_serial: 0,
                            winner_serial: serial,
                        });
                        return Ok(SpawnVoiceResult::Rejected(prepared));
                    }
                    LimitPolicy::VirtualizeNew => {
                        state = LogicalVoiceState::Virtual;
                    }
                    policy => {
                        let candidate = self
                            .render
                            .voices
                            .iter()
                            .enumerate()
                            .filter_map(|(index, voice)| {
                                voice
                                    .as_ref()
                                    .filter(|voice| {
                                        voice.categories.contains(&definition.resource_id)
                                            && voice.state == LogicalVoiceState::Physical
                                    })
                                    .map(|voice| (index, voice))
                            })
                            .min_by_key(|(_, voice)| match policy {
                                LimitPolicy::StopOldest => {
                                    (0, 0, voice.start as i128, voice.serial as i128)
                                }
                                LimitPolicy::StopQuietest => (
                                    voice.audibility_q8 as i128,
                                    voice.priority as i128,
                                    voice.start as i128,
                                    voice.serial as i128,
                                ),
                                _ => (
                                    voice.priority as i128,
                                    voice.audibility_q8 as i128,
                                    voice.start as i128,
                                    voice.serial as i128,
                                ),
                            })
                            .map(|(index, _)| index);
                        if let Some(index) = candidate {
                            let victim = self.render.voices[index].as_mut().expect("selected");
                            let kind = if policy == LimitPolicy::VirtualizeVictim {
                                victim.state = LogicalVoiceState::Virtual;
                                VoiceDecisionKind::Virtualize
                            } else {
                                victim.state = LogicalVoiceState::Releasing;
                                victim.release_remaining = 0;
                                VoiceDecisionKind::Kill
                            };
                            self.render.physical_count =
                                self.render.physical_count.saturating_sub(1);
                            let _ = self.control.shared.decisions.push(VoiceDecision {
                                runtime_sample_time: self.render.sample_time,
                                kind,
                                reason: 2,
                                victim: victim.resource,
                                winner: plan.resource_id,
                                victim_handle: victim.event,
                                winner_handle: sealed.handle,
                                victim_priority: victim.priority,
                                winner_priority: effective_priority,
                                victim_audibility_q8: victim.audibility_q8,
                                winner_audibility_q8: audibility_q8,
                                victim_start: victim.start,
                                winner_start: self.render.sample_time,
                                victim_serial: victim.serial,
                                winner_serial: serial,
                            });
                        }
                    }
                }
            }
        }
        if !blend_dormant
            && !waits_for_external
            && self.render.physical_count >= self.config.max_physical_voices
        {
            if let Some((victim_slot, _)) = self
                .render
                .voices
                .iter()
                .enumerate()
                .filter_map(|(i, v)| {
                    v.as_ref()
                        .filter(|v| v.state == LogicalVoiceState::Physical)
                        .map(|v| {
                            (
                                i,
                                VictimKey {
                                    priority: v.priority,
                                    audibility_q8: v.audibility_q8,
                                    start: v.start,
                                    serial: v.serial,
                                },
                            )
                        })
                })
                .min_by_key(|(_, k)| (k.priority, k.audibility_q8, k.start, k.serial))
            {
                let victim = self.render.voices[victim_slot].as_mut().expect("selected");
                let new_key = VictimKey {
                    priority: effective_priority,
                    audibility_q8,
                    start: self.render.sample_time,
                    serial,
                };
                if (
                    new_key.priority,
                    new_key.audibility_q8,
                    new_key.start,
                    new_key.serial,
                ) > (
                    victim.priority,
                    victim.audibility_q8,
                    victim.start,
                    victim.serial,
                ) {
                    victim.state = LogicalVoiceState::Virtual;
                    self.render.physical_count = self.render.physical_count.saturating_sub(1);
                    let _ = self.control.shared.decisions.push(VoiceDecision {
                        runtime_sample_time: self.render.sample_time,
                        kind: VoiceDecisionKind::Virtualize,
                        reason: 1,
                        victim: victim.resource,
                        winner: plan.resource_id,
                        victim_handle: victim.event,
                        winner_handle: sealed.handle,
                        victim_priority: victim.priority,
                        winner_priority: effective_priority,
                        victim_audibility_q8: victim.audibility_q8,
                        winner_audibility_q8: audibility_q8,
                        victim_start: victim.start,
                        winner_start: self.render.sample_time,
                        victim_serial: victim.serial,
                        winner_serial: serial,
                    });
                } else {
                    state = LogicalVoiceState::Virtual;
                }
            } else {
                state = LogicalVoiceState::FinishedBeforeAudible;
            }
        }
        if state == LogicalVoiceState::FinishedBeforeAudible {
            self.render.free_voices.push(slot);
            return Ok(SpawnVoiceResult::Rejected(prepared));
        }
        if state == LogicalVoiceState::Physical {
            self.render.physical_count += 1
        }
        let step = plan.media.sample_rate as f64 / self.config.sample_rate as f64
            * 2.0_f64.powf(plan.pitch_semitone as f64 / 12.0);
        let authored_offset = plan
            .start_delay
            .to_runtime_samples(self.config.sample_rate)?;
        let start_delay = sealed
            .scheduled_at
            .saturating_sub(self.render.sample_time)
            .saturating_add(authored_offset);
        let (external_wait_slot, external_wait_remaining) = match plan.external_wait {
            Some((slot, timeout)) => (
                Some(slot),
                timeout.to_runtime_samples(self.config.sample_rate)?,
            ),
            None => (None, 0),
        };
        let PreparedVoicePlan { plan, plugin } = prepared;
        self.render.voices[slot] = Some(Voice {
            event: sealed.handle,
            resource: plan.resource_id,
            media: plan.media,
            cursor: plan.start_frame as f64,
            step,
            pitch_semitone: plan.pitch_semitone,
            gain: plan.gain * db_to_gain(category_db),
            bus: plan.bus,
            priority: effective_priority,
            audibility_q8,
            start: sealed.scheduled_at.saturating_add(authored_offset),
            serial,
            state,
            release_remaining: 0,
            last_samples: [0.0; 12],
            delay_remaining: start_delay,
            schedule_offset: authored_offset,
            base_gain: plan.gain,
            categories: plan.categories,
            event_resource: plan.event_resource.unwrap_or(sealed.event.resource_id),
            category_default_db,
            start_frame: plan.start_frame,
            end_frame: plan.end_frame,
            loop_range: plan.loop_range,
            external_owner: plan.external_owner,
            external_stream: plan.external_stream,
            external_wait_slot,
            external_wait_remaining,
            external_wait_timed_out: false,
            spatialized: plan.spatialized,
            attenuation: plan.attenuation,
            spatial: sealed.spatial,
            blend_bindings: plan.blend_bindings,
            core_bindings: plan.core_bindings,
            blend_gain,
            blend_target: blend_gain,
            blend_step: 0.0,
            blend_remaining: 0,
            blend_dormant,
            action_paused: false,
            plugin,
        });
        Ok(SpawnVoiceResult::Spawned)
    }
    fn finish_events(&mut self) {
        for slot in 0..self.render.events.len() {
            let finish = self.render.events[slot].as_ref().is_some_and(|e| {
                e.remaining_voices == 0
                    && e.next_cue >= e.sealed.cues.len()
                    && e.state != EventState::Scheduled
            });
            if finish {
                let mut event = self.render.events[slot].take().expect("present");
                let state = if event.state == EventState::FinishedBeforeAudible {
                    EventState::FinishedBeforeAudible
                } else {
                    EventState::Finished
                };
                self.control.shared.event_states[slot].store(state as u8, Ordering::Release);
                let storage = RetiredEventStorage {
                    _start_storage: std::mem::take(&mut event.start_storage),
                    _voices: std::mem::take(&mut event.retired_voices),
                };
                if let Err(storage) = self.control.shared.retired_event_storage.push(storage) {
                    // Capacity equals the Event handle pool, so this is an internal invariant
                    // failure. Do not free the backing allocation on the render thread.
                    std::mem::forget(storage);
                    self.render.faulted = true;
                    let _ = self.control.shared.diagnostics.push(Diagnostic {
                        severity: Severity::Error,
                        code: 0x5002,
                        classification: DiagnosticClass::RuntimeFatal,
                        runtime_sample_time: self.render.sample_time,
                        resource_id: Some(event.sealed.event.resource_id),
                        runtime_handle: Some(event.sealed.handle),
                        authoring_id: None,
                        message_template_id: 0x5002,
                        numeric_context: [0; 4],
                    });
                }
                let _ = self.control.shared.critical_callbacks.push(CallbackRecord {
                    struct_size: CallbackRecord::STRUCT_SIZE,
                    callback_type: CallbackType::EventFinished,
                    runtime_sample_time: event.completion_sample_time,
                    handle: event.sealed.handle,
                    resource_id: event.sealed.event.resource_id,
                    marker_or_user_id: 0,
                    flags: 0,
                    user_data: event.sealed.user_data,
                });
            }
        }
    }
    fn finish_retired_banks(&mut self) {
        let mut index = 0;
        while index < self.render.retired_banks.len() {
            if self.render.retired_banks[index]
                .generation
                .upgrade()
                .is_none()
            {
                let retired = self.render.retired_banks.swap_remove(index);
                let _ = self.control.shared.critical_callbacks.push(CallbackRecord {
                    struct_size: CallbackRecord::STRUCT_SIZE,
                    callback_type: CallbackType::BankFreed,
                    runtime_sample_time: self.render.sample_time,
                    handle: retired.handle,
                    resource_id: retired.logical_id,
                    marker_or_user_id: 0,
                    flags: 0,
                    user_data: 0,
                });
            } else {
                index += 1;
            }
        }
    }
    fn finish_retired_external(&mut self) {
        let mut index = 0;
        while index < self.render.retired_external.len() {
            if self.render.retired_external[index]
                .generation
                .upgrade()
                .is_none()
            {
                let retired = &self.render.retired_external[index];
                let record = CallbackRecord {
                    struct_size: CallbackRecord::STRUCT_SIZE,
                    callback_type: CallbackType::ExternalReleased,
                    runtime_sample_time: self.render.sample_time,
                    handle: retired.handle,
                    resource_id: ResourceId::ZERO,
                    marker_or_user_id: 0,
                    flags: 0,
                    user_data: retired.user_data,
                };
                if self.control.shared.callbacks.push(record).is_ok() {
                    self.render.retired_external.swap_remove(index);
                } else {
                    index += 1;
                }
            } else {
                index += 1;
            }
        }
    }
    fn advance_snapshots(&mut self, frames: u64) {
        for slot in 0..self.render.snapshots.len() {
            let finished = if let Some(snapshot) = self.render.snapshots[slot].as_mut() {
                snapshot.fade_elapsed = snapshot
                    .fade_elapsed
                    .saturating_add(frames)
                    .min(snapshot.fade_total);
                snapshot.releasing && snapshot.fade_elapsed >= snapshot.fade_total
            } else {
                false
            };
            if finished {
                let snapshot = self.render.snapshots[slot].take().expect("present");
                let _ = self.control.shared.critical_callbacks.push(CallbackRecord {
                    struct_size: CallbackRecord::STRUCT_SIZE,
                    callback_type: CallbackType::SnapshotFinished,
                    runtime_sample_time: self.render.sample_time,
                    handle: snapshot.handle,
                    resource_id: snapshot.definition.resource_id,
                    marker_or_user_id: 0,
                    flags: 0,
                    user_data: 0,
                });
            }
        }
    }
    fn retire_mixer(&mut self, mixer: MixerGraph) {
        if let Err(mixer) = self.control.shared.retired_mixers.push(mixer) {
            std::mem::forget(mixer);
            self.render.faulted = true;
            let _ = self.control.shared.diagnostics.push(Diagnostic {
                severity: Severity::Error,
                code: 0x5003,
                classification: DiagnosticClass::RuntimeFatal,
                runtime_sample_time: self.render.sample_time,
                resource_id: None,
                runtime_handle: None,
                authoring_id: None,
                message_template_id: 0x5003,
                numeric_context: [0; 4],
            });
        }
    }
    fn runtime_fatal<T>(&mut self, code: u32) -> AuraliaResult<T> {
        self.render.faulted = true;
        let _ = self.control.shared.diagnostics.push(Diagnostic {
            severity: Severity::Error,
            code,
            classification: DiagnosticClass::RuntimeFatal,
            runtime_sample_time: self.render.sample_time,
            resource_id: None,
            runtime_handle: None,
            authoring_id: None,
            message_template_id: code,
            numeric_context: [0; 4],
        });
        Err(AuraliaError::Internal(format!("runtime fatal {code}")))
    }
    pub fn effective_gain_breakdown(
        &self,
        resource: ResourceId,
        static_base: f32,
        binding: f32,
        instance: f32,
        category: f32,
        snapshot: f32,
        spatial: f32,
        bus: f32,
    ) -> EffectiveBreakdown {
        EffectiveBreakdown::additive_db(
            static_base,
            self.render
                .tuning
                .get(&(resource, PropertyId::GAIN_DB))
                .copied(),
            binding,
            instance,
            category,
            snapshot,
            spatial,
            bus,
        )
    }
}

fn build_mixer(banks: &[Arc<BankGeneration>], config: &RuntimeConfig) -> AuraliaResult<MixerGraph> {
    let mut providers: BTreeMap<ResourceId, (&Arc<BankGeneration>, usize)> = BTreeMap::new();
    for bank in banks {
        for (index, bus) in bank.program.buses.iter().enumerate() {
            match providers.get(&bus.resource_id) {
                Some((old, _))
                    if (old.mount_priority, old.mount_serial)
                        >= (bank.mount_priority, bank.mount_serial) => {}
                _ => {
                    providers.insert(bus.resource_id, (bank, index));
                }
            }
        }
    }
    if providers.len() > config.max_mixer_buses as usize {
        return Err(AuraliaError::ResourceExhausted("mixer buses"));
    }
    if providers.is_empty() {
        return Ok(MixerGraph {
            buses: vec![RuntimeBus {
                parent: None,
                gain_db: 0.0,
                sends: Vec::new(),
                processors: Vec::new(),
            }],
            by_id: BTreeMap::from([(ResourceId::ZERO, 0)]),
            master: 0,
            process_order: vec![0],
        });
    }
    let ids: Vec<_> = providers.keys().copied().collect();
    let by_id: BTreeMap<_, _> = ids
        .iter()
        .enumerate()
        .map(|(index, id)| (*id, index))
        .collect();
    let mut buses = Vec::with_capacity(ids.len());
    let mut master = None;
    for id in ids {
        let (bank, index) = providers[&id];
        let definition = &bank.program.buses[index];
        let parent = if definition.parent.is_valid() {
            let parent_id = bank.program.buses[definition.parent.0 as usize].resource_id;
            Some(*by_id.get(&parent_id).ok_or_else(|| {
                AuraliaError::InvalidArgument("resolved mixer missing parent".into())
            })?)
        } else {
            None
        };
        let gain_db = bank
            .program
            .property_sets
            .get(definition.property_set.0 as usize)
            .and_then(|properties| properties.get(&PropertyId::GAIN_DB))
            .and_then(PropertyValue::as_f32)
            .unwrap_or(0.0);
        let resolved = buses.len();
        if definition.is_master && master.replace(resolved).is_some() {
            return Err(AuraliaError::InvalidArgument(
                "multiple active Masters".into(),
            ));
        }
        let sends = definition
            .sends
            .iter()
            .map(|send| {
                let target_id = bank.program.buses[send.target.0 as usize].resource_id;
                Ok(RuntimeSend {
                    target: *by_id.get(&target_id).ok_or_else(|| {
                        AuraliaError::InvalidArgument("resolved mixer missing send target".into())
                    })?,
                    kind: send.kind,
                    gain: db_to_gain(send.gain_db),
                })
            })
            .collect::<AuraliaResult<Vec<_>>>()?;
        let processors = if definition.dsp_graph.is_valid() {
            bank.program.dsp_graphs[definition.dsp_graph.0 as usize]
                .processors
                .iter()
                .map(|processor| match processor {
                    DspProcessor::Builtin(processor) => prepare_dsp(processor, config),
                    DspProcessor::Plugin(plugin) => prepare_plugin_dsp(bank, *plugin, config),
                })
                .collect::<AuraliaResult<Vec<_>>>()?
        } else {
            Vec::new()
        };
        buses.push(RuntimeBus {
            parent,
            gain_db,
            sends,
            processors,
        })
    }
    let process_order = mixer_process_order(&buses)?;
    Ok(MixerGraph {
        buses,
        by_id,
        master: master
            .ok_or_else(|| AuraliaError::InvalidArgument("active mixer has no Master".into()))?,
        process_order,
    })
}

fn prepare_plugin_dsp(
    bank: &BankGeneration,
    plugin_id: ResourceId,
    config: &RuntimeConfig,
) -> AuraliaResult<RuntimeDsp> {
    let manifest = bank
        .program
        .plugins
        .iter()
        .find(|plugin| plugin.resource_id == plugin_id)
        .ok_or_else(|| AuraliaError::InvalidArgument("DSP plugin manifest missing".into()))?;
    let module = bank
        .plugin_modules
        .iter()
        .find(|module| module.resource_id == manifest.module)
        .ok_or_else(|| AuraliaError::InvalidArgument("DSP WasmModule missing".into()))?;
    let channels = u32::try_from(config.output_layout.channels())
        .map_err(|_| AuraliaError::UnsupportedFeature(4))?;
    let sample_capacity = config.max_block_frames as usize * channels as usize;
    let parameters = manifest
        .parameters
        .iter()
        .map(|parameter| {
            let default_value = control_value_as_scalar(&parameter.default)?;
            Ok(PluginParameterState {
                parameter_id: parameter.parameter_id,
                default_value,
                last_sent: default_value,
                initialized: false,
            })
        })
        .collect::<AuraliaResult<Vec<_>>>()?;
    match manifest.abi {
        PluginAbi::AuraliaV1 => {
            let instance = WasmPluginInstance::new(
                &module.bytes,
                config.sample_rate,
                config.max_block_frames,
                channels,
                channels,
                10_000_000,
            )?;
            if instance.kind() != WasmPluginKind::AudioEffect {
                return Err(AuraliaError::InvalidBank(
                    "PluginManifest kind disagrees with WASM export".into(),
                ));
            }
            let input_event_capacity = instance.input_event_capacity() as usize;
            let output_event_capacity = instance.output_event_capacity() as usize;
            if manifest.parameters.len() > input_event_capacity {
                return Err(AuraliaError::InvalidBank(
                    "WASM input event capacity cannot hold PluginManifest defaults".into(),
                ));
            }
            Ok(RuntimeDsp::WasmEffect {
                resource_id: plugin_id,
                instance,
                input_planar: vec![0.0; sample_capacity],
                output_planar: vec![0.0; sample_capacity],
                input_events: Vec::with_capacity(input_event_capacity),
                output_events: vec![WasmEvent::default(); output_event_capacity],
                parameters,
                fault_reported: false,
            })
        }
        PluginAbi::WebClap1 | PluginAbi::WebClapLegacy0 => {
            if channels != 2 || manifest.kind != crate::ir::PluginKind::AudioEffect {
                return Err(AuraliaError::UnsupportedFeature(4));
            }
            let instance = WebClapInstance::new(
                &module.bytes,
                WebClapKind::Effect,
                config.sample_rate,
                config.max_block_frames,
                50_000_000,
            )?;
            Ok(RuntimeDsp::WebClapEffect {
                resource_id: plugin_id,
                instance,
                output_interleaved: vec![0.0; sample_capacity],
                input_events: Vec::with_capacity(256),
                parameters,
                fault_reported: false,
            })
        }
    }
}

fn mixer_process_order(buses: &[RuntimeBus]) -> AuraliaResult<Vec<usize>> {
    let mut incoming = vec![0_u32; buses.len()];
    for bus in buses {
        if let Some(parent) = bus.parent {
            incoming[parent] = incoming[parent].saturating_add(1);
        }
        for send in &bus.sends {
            incoming[send.target] = incoming[send.target].saturating_add(1);
        }
    }
    let mut ready: std::collections::BTreeSet<usize> = incoming
        .iter()
        .enumerate()
        .filter_map(|(index, count)| (*count == 0).then_some(index))
        .collect();
    let mut order = Vec::with_capacity(buses.len());
    while let Some(index) = ready.pop_first() {
        order.push(index);
        let mut release = |target: usize| {
            incoming[target] -= 1;
            if incoming[target] == 0 {
                ready.insert(target);
            }
        };
        if let Some(parent) = buses[index].parent {
            release(parent);
        }
        for send in &buses[index].sends {
            release(send.target);
        }
    }
    if order.len() != buses.len() {
        return Err(AuraliaError::InvalidArgument(
            "resolved mixer parent/send cycle".into(),
        ));
    }
    Ok(order)
}

fn prepare_dsp(processor: &BuiltinDsp, config: &RuntimeConfig) -> AuraliaResult<RuntimeDsp> {
    let channels = config.output_layout.channels();
    let coefficient = |milliseconds: f32| {
        if milliseconds <= 0.0 {
            0.0
        } else {
            (-1.0 / (milliseconds * 0.001 * config.sample_rate as f32)).exp()
        }
    };
    Ok(match *processor {
        BuiltinDsp::Gain { gain_db } => RuntimeDsp::Gain(db_to_gain(gain_db)),
        BuiltinDsp::Biquad {
            kind,
            frequency_hz,
            q,
            gain_db,
        } => {
            if frequency_hz >= config.sample_rate as f32 * 0.5 {
                return Err(AuraliaError::InvalidArgument(
                    "biquad frequency must be below Nyquist".into(),
                ));
            }
            let omega = 2.0 * std::f32::consts::PI * frequency_hz / config.sample_rate as f32;
            let cosine = omega.cos();
            let sine = omega.sin();
            let alpha = sine / (2.0 * q);
            let a = 10.0_f32.powf(gain_db / 40.0);
            let sqrt_a = a.sqrt();
            let (b0, b1, b2, a0, a1, a2) = match kind {
                BiquadKind::LowPass => (
                    (1.0 - cosine) * 0.5,
                    1.0 - cosine,
                    (1.0 - cosine) * 0.5,
                    1.0 + alpha,
                    -2.0 * cosine,
                    1.0 - alpha,
                ),
                BiquadKind::HighPass => (
                    (1.0 + cosine) * 0.5,
                    -(1.0 + cosine),
                    (1.0 + cosine) * 0.5,
                    1.0 + alpha,
                    -2.0 * cosine,
                    1.0 - alpha,
                ),
                BiquadKind::BandPass => {
                    (alpha, 0.0, -alpha, 1.0 + alpha, -2.0 * cosine, 1.0 - alpha)
                }
                BiquadKind::Notch => (
                    1.0,
                    -2.0 * cosine,
                    1.0,
                    1.0 + alpha,
                    -2.0 * cosine,
                    1.0 - alpha,
                ),
                BiquadKind::Peak => (
                    1.0 + alpha * a,
                    -2.0 * cosine,
                    1.0 - alpha * a,
                    1.0 + alpha / a,
                    -2.0 * cosine,
                    1.0 - alpha / a,
                ),
                BiquadKind::LowShelf => (
                    a * ((a + 1.0) - (a - 1.0) * cosine + 2.0 * sqrt_a * alpha),
                    2.0 * a * ((a - 1.0) - (a + 1.0) * cosine),
                    a * ((a + 1.0) - (a - 1.0) * cosine - 2.0 * sqrt_a * alpha),
                    (a + 1.0) + (a - 1.0) * cosine + 2.0 * sqrt_a * alpha,
                    -2.0 * ((a - 1.0) + (a + 1.0) * cosine),
                    (a + 1.0) + (a - 1.0) * cosine - 2.0 * sqrt_a * alpha,
                ),
                BiquadKind::HighShelf => (
                    a * ((a + 1.0) + (a - 1.0) * cosine + 2.0 * sqrt_a * alpha),
                    -2.0 * a * ((a - 1.0) + (a + 1.0) * cosine),
                    a * ((a + 1.0) + (a - 1.0) * cosine - 2.0 * sqrt_a * alpha),
                    (a + 1.0) - (a - 1.0) * cosine + 2.0 * sqrt_a * alpha,
                    2.0 * ((a - 1.0) - (a + 1.0) * cosine),
                    (a + 1.0) - (a - 1.0) * cosine - 2.0 * sqrt_a * alpha,
                ),
            };
            RuntimeDsp::Biquad {
                b0: b0 / a0,
                b1: b1 / a0,
                b2: b2 / a0,
                a1: a1 / a0,
                a2: a2 / a0,
                z1: vec![0.0; channels],
                z2: vec![0.0; channels],
            }
        }
        BuiltinDsp::Delay {
            samples,
            feedback,
            mix,
        } => RuntimeDsp::Delay {
            buffer: vec![0.0; samples as usize * channels],
            write_frame: 0,
            delay_frames: samples as usize,
            feedback,
            mix,
        },
        BuiltinDsp::Compressor {
            threshold_db,
            ratio,
            attack_ms,
            release_ms,
        } => RuntimeDsp::Compressor {
            threshold_db,
            ratio,
            attack_coefficient: coefficient(attack_ms),
            release_coefficient: coefficient(release_ms),
            gain: 1.0,
        },
        BuiltinDsp::Limiter {
            ceiling_db,
            release_ms,
        } => RuntimeDsp::Limiter {
            ceiling_db,
            release_coefficient: coefficient(release_ms),
            gain: 1.0,
        },
    })
}

fn seal_event(
    handle: RuntimeHandle,
    serial: u64,
    p: &PreparedData,
    config: &RuntimeConfig,
    scheduled_at: u64,
) -> AuraliaResult<Arc<SealedEvent>> {
    let event = p
        .bank
        .program
        .event(p.event)
        .ok_or_else(|| AuraliaError::InvalidArgument("event vanished".into()))?
        .clone();
    let seekable = p
        .bank
        .program
        .nodes
        .get(event.root.0 as usize)
        .is_some_and(|node| {
            matches!(
                node.kind,
                crate::ir::NodeKind::AudioSource | crate::ir::NodeKind::Timeline
            )
        });
    let mut voices = Vec::new();
    let mut authored_cues = Vec::new();
    let seed = event_seed(config.random_seed, serial, event.resource_id);
    let event_properties = p
        .bank
        .program
        .property_sets
        .get(event.property_set.0 as usize)
        .ok_or_else(|| AuraliaError::InvalidArgument("event property set".into()))?;
    let inherited =
        resolve_static_node_properties(&p.bank, event_properties, &StaticNodeProperties::default());
    expand_node(
        &p.bank,
        &p.parameters,
        &p.switches,
        &p.external,
        &p.locale,
        event.root,
        event.output_bus,
        &inherited,
        seed,
        &mut voices,
        &mut authored_cues,
        0,
    )?;
    // All time conversions used by voice activation are proven on the control
    // thread so malformed authored ticks cannot unwind owned plans on Render.
    for plan in &voices {
        let _ = plan.start_delay.to_runtime_samples(config.sample_rate)?;
        if let Some((_, timeout)) = plan.external_wait {
            let _ = timeout.to_runtime_samples(config.sample_rate)?;
        }
        for binding in &plan.blend_bindings {
            let _ = binding.release.to_runtime_samples(config.sample_rate)?;
        }
    }
    let mut cues = authored_cues
        .into_iter()
        .map(|cue| {
            Ok(ScheduledCue {
                sample_offset: cue.tick.to_runtime_samples(config.sample_rate)?,
                source_node: cue.source_node,
                insertion_serial: cue.insertion_serial,
                kind: cue.kind,
            })
        })
        .collect::<AuraliaResult<Vec<_>>>()?;
    cues.sort_by_key(|cue| (cue.sample_offset, cue.source_node, cue.insertion_serial));
    let mut category_ids: Vec<ResourceId> = event
        .categories
        .iter()
        .filter_map(|index| {
            p.bank
                .program
                .categories
                .get(index.0 as usize)
                .map(|category| category.resource_id)
        })
        .collect();
    category_ids.sort();
    category_ids.dedup();
    let categories: Arc<[ResourceId]> = category_ids.into();
    for plan in &mut voices {
        if plan.categories.is_empty() {
            plan.categories = categories.clone();
        } else if !categories.is_empty() {
            let mut combined = plan.categories.to_vec();
            combined.extend(categories.iter().copied());
            combined.sort();
            combined.dedup();
            plan.categories = combined.into();
        }
        let effective_event_resource = plan.event_resource.unwrap_or(event.resource_id);
        for binding in p.bank.program.bindings.iter().filter(|binding| {
            binding.target_kind == BindingTargetKind::CoreProperty
                && (binding.target_resource == plan.resource_id
                    || binding.target_resource == effective_event_resource
                    || binding.target_resource == plan.bus
                    || plan.categories.contains(&binding.target_resource))
        }) {
            let current_source = if let Some(value) = p.parameters.get(&binding.source) {
                *value
            } else {
                let control = p
                    .bank
                    .program
                    .controls
                    .iter()
                    .find(|control| control.resource_id == binding.source)
                    .ok_or_else(|| {
                        AuraliaError::InvalidArgument("binding source control missing".into())
                    })?;
                control_value_as_scalar(&control.default)?
            };
            let property = PropertyId(u16::try_from(binding.property_or_parameter_id).map_err(
                |_| AuraliaError::InvalidArgument("core binding PropertyId overflow".into()),
            )?);
            plan.core_bindings.push(CorePropertyBindingState {
                source: binding.source,
                property,
                points: binding.points.clone().into(),
                interpolation: binding.interpolation,
                current_source,
                value: evaluate_binding_curve(
                    &binding.points,
                    binding.interpolation,
                    current_source,
                ),
                origin: p
                    .parameter_origins
                    .get(&binding.source)
                    .copied()
                    .unwrap_or(ParameterOrigin::Default),
            });
        }
        for binding in &mut plan.blend_bindings {
            binding.origin = p
                .parameter_origins
                .get(&binding.parameter)
                .copied()
                .unwrap_or(ParameterOrigin::Default);
        }
        if let Some(plugin) = &mut plan.plugin {
            for binding in Arc::make_mut(&mut plugin.parameter_bindings) {
                binding.origin = p
                    .parameter_origins
                    .get(&binding.source)
                    .copied()
                    .unwrap_or(ParameterOrigin::Default);
            }
        }
    }
    let duration_hint = if voices
        .iter()
        .any(|plan| plan.loop_range.is_some() || plan.plugin.is_some())
    {
        None
    } else {
        let voice_duration = voices
            .iter()
            .map(|plan| {
                if let Some((_, timeout)) = plan.external_wait {
                    return Ok(TimeTick(plan.start_delay.0.saturating_add(timeout.0)));
                }
                TimeTick::from_authoring_samples(
                    plan.end_frame - plan.start_frame,
                    plan.media.sample_rate,
                )
                .map(|duration| TimeTick(plan.start_delay.0.saturating_add(duration.0)))
            })
            .collect::<AuraliaResult<Vec<_>>>()?
            .into_iter()
            .max_by_key(|tick| tick.0)
            .unwrap_or(TimeTick(0));
        let cue_duration = cues
            .last()
            .map(|cue| TimeTick::from_authoring_samples(cue.sample_offset, config.sample_rate))
            .transpose()?
            .unwrap_or(TimeTick(0));
        Some(TimeTick(voice_duration.0.max(cue_duration.0)))
    };
    Ok(Arc::new(SealedEvent {
        handle,
        bank: p.bank.clone(),
        event,
        voices,
        user_data: p.user_data,
        duration_hint,
        categories,
        scheduled_at,
        scope: p.scope,
        scope_chain: p.scope_chain.clone(),
        locale: Arc::from(p.locale.as_str()),
        _resolver: p.resolver.clone(),
        spatial: p.spatial,
        cues,
        seekable,
        serial,
    }))
}

fn reserve_snapshot_action_handles(
    state: &mut ControlState,
    sealed: &mut Arc<SealedEvent>,
    mut activation_serial: u64,
) -> AuraliaResult<(Vec<RuntimeHandle>, u64)> {
    let sealed = Arc::get_mut(sealed)
        .ok_or_else(|| AuraliaError::Internal("new SealedEvent was unexpectedly shared".into()))?;
    let mut reserved = Vec::new();
    for cue in &mut sealed.cues {
        let Some((target, target_weight, fade)) = (match &cue.kind {
            CueKind::Action(Action::ApplySnapshot {
                target,
                weight,
                fade,
            }) => Some((*target, *weight, *fade)),
            _ => None,
        }) else {
            continue;
        };
        let definition = sealed
            .bank
            .program
            .snapshots
            .iter()
            .find(|snapshot| snapshot.resource_id == target)
            .cloned();
        let Some(definition) = definition else {
            for handle in reserved {
                let _ = state.snapshots.remove(handle);
            }
            return Err(AuraliaError::InvalidArgument(
                "snapshot action target missing".into(),
            ));
        };
        let handle = match state.snapshots.insert(SnapshotControl {
            bank: sealed.bank.clone(),
            resource_id: target,
            terminal_pending: false,
        }) {
            Ok(handle) => handle,
            Err(error) => {
                for handle in reserved {
                    let _ = state.snapshots.remove(handle);
                }
                return Err(error);
            }
        };
        activation_serial = activation_serial.saturating_add(1);
        reserved.push(handle);
        cue.kind = CueKind::ApplySnapshot {
            handle,
            definition,
            target_weight,
            fade,
            activation_serial,
        };
    }
    Ok((reserved, activation_serial))
}

#[derive(Debug, Clone)]
struct StaticNodeProperties {
    gain: f32,
    pitch_semitone: f32,
    priority: u8,
    spatialized: bool,
    attenuation: Option<AttenuationRecord>,
}

impl Default for StaticNodeProperties {
    fn default() -> Self {
        Self {
            gain: 1.0,
            pitch_semitone: 0.0,
            priority: 50,
            spatialized: false,
            attenuation: None,
        }
    }
}

fn resolve_static_node_properties(
    bank: &BankGeneration,
    properties: &PropertySet,
    inherited: &StaticNodeProperties,
) -> StaticNodeProperties {
    let gain = inherited.gain
        * properties
            .get(&PropertyId::GAIN_DB)
            .and_then(PropertyValue::as_f32)
            .map(db_to_gain)
            .unwrap_or(1.0);
    let pitch_semitone = inherited.pitch_semitone
        + properties
            .get(&PropertyId::PITCH_SEMITONE)
            .and_then(PropertyValue::as_f32)
            .unwrap_or(0.0);
    let priority = properties
        .get(&PropertyId::PRIORITY)
        .and_then(PropertyValue::as_u32)
        .map(|value| value.min(255) as u8)
        .unwrap_or(inherited.priority);
    let spatialized = match properties.get(&PropertyId::SPATIAL_MODE) {
        Some(PropertyValue::Enum(value)) => value == "ThreeD",
        _ => inherited.spatialized,
    };
    let attenuation = properties
        .get(&PropertyId::ATTENUATION_RESOURCE)
        .and_then(|value| match value {
            PropertyValue::ResourceId(resource_id) => bank
                .program
                .attenuation
                .iter()
                .find(|record| record.resource_id == *resource_id)
                .cloned(),
            _ => None,
        })
        .or_else(|| inherited.attenuation.clone());
    StaticNodeProperties {
        gain,
        pitch_semitone,
        priority,
        spatialized,
        attenuation,
    }
}

#[allow(clippy::too_many_arguments)]
fn expand_node(
    bank: &Arc<BankGeneration>,
    params: &BTreeMap<ResourceId, f32>,
    switches: &BTreeMap<ResourceId, u32>,
    external: &BTreeMap<ResourceId, ExternalBinding>,
    locale: &str,
    idx: NodeIndex,
    bus_index: crate::ids::BusIndex,
    inherited: &StaticNodeProperties,
    seed: u64,
    out: &mut Vec<VoicePlan>,
    cues: &mut Vec<AuthoredCue>,
    depth: u32,
) -> AuraliaResult<()> {
    if depth > 256 {
        return Err(AuraliaError::InvalidArgument(
            "playable reference cycle/depth".into(),
        ));
    }
    let node = bank
        .program
        .nodes
        .get(idx.0 as usize)
        .ok_or_else(|| AuraliaError::InvalidArgument("node index".into()))?;
    let props = bank
        .program
        .property_sets
        .get(node.property_set.0 as usize)
        .ok_or_else(|| AuraliaError::InvalidArgument("property set".into()))?;
    let resolved = resolve_static_node_properties(bank, props, inherited);
    let bus = bank
        .program
        .buses
        .get(bus_index.0 as usize)
        .ok_or_else(|| AuraliaError::InvalidArgument("bus".into()))?
        .resource_id;
    match &node.payload {
        NodePayload::AudioSource {
            media: media_index,
            start_source_sample,
            end_source_sample,
            loop_start,
            loop_end,
        } => {
            let original_descriptor = &bank.program.media[media_index.0 as usize];
            let localized_id =
                resolve_localized_media(&bank.program, locale, original_descriptor.resource_id);
            let resolved_media_index = bank
                .program
                .media
                .iter()
                .position(|descriptor| descriptor.resource_id == localized_id)
                .unwrap_or(media_index.0 as usize);
            let media = bank
                .media
                .lock()
                .map_err(|_| AuraliaError::Internal("Bank media mutex poisoned".into()))?
                .get(resolved_media_index)
                .and_then(Option::as_ref)
                .ok_or_else(|| AuraliaError::ResourceExhausted("media is not prepared"))?
                .clone();
            let descriptor = &bank.program.media[resolved_media_index];
            let end_frame = end_source_sample.unwrap_or(media.frame_count());
            let effective_loop_start = loop_start.or(descriptor.loop_start);
            let effective_loop_end = loop_end.or(descriptor.loop_end);
            if *start_source_sample >= end_frame || end_frame > media.frame_count() {
                return Err(AuraliaError::InvalidArgument(
                    "AudioSource source range is invalid".into(),
                ));
            }
            let loop_range = match (effective_loop_start, effective_loop_end) {
                (Some(start), Some(end))
                    if start >= *start_source_sample && start < end && end <= end_frame =>
                {
                    Some((start, end))
                }
                (None, None) => None,
                _ => {
                    return Err(AuraliaError::InvalidArgument(
                        "AudioSource loop range is invalid".into(),
                    ));
                }
            };
            out.push(VoicePlan {
                resource_id: ResourceId(node.stable_identity),
                media,
                gain: resolved.gain,
                pitch_semitone: resolved.pitch_semitone,
                bus,
                priority: resolved.priority,
                categories: Arc::from([]),
                start_delay: TimeTick(0),
                start_frame: *start_source_sample,
                end_frame,
                loop_range,
                external_owner: None,
                external_stream: None,
                external_wait: None,
                spatialized: resolved.spatialized,
                attenuation: resolved.attenuation.clone(),
                blend_bindings: Vec::new(),
                core_bindings: Vec::new(),
                event_resource: None,
                plugin: None,
            })
        }
        NodePayload::ExternalSource {
            slot,
            missing_policy,
            timeout,
            fallback,
        } => {
            if let Some(binding) = external.get(slot) {
                if binding.event_stream.is_some() {
                    return Err(AuraliaError::UnsupportedFeature(4));
                }
                let (media, end_frame, loop_range) = if binding.stream.is_some() {
                    (
                        binding
                            .media
                            .as_ref()
                            .expect("AudioStream placeholder")
                            .clone(),
                        1,
                        Some((0, 1)),
                    )
                } else if let Some(media) = &binding.media {
                    (media.clone(), media.frame_count(), None)
                } else {
                    return Err(AuraliaError::Internal(
                        "external binding has no source data".into(),
                    ));
                };
                out.push(VoicePlan {
                    resource_id: *slot,
                    media,
                    gain: resolved.gain,
                    pitch_semitone: resolved.pitch_semitone,
                    bus,
                    priority: resolved.priority,
                    categories: Arc::from([]),
                    start_delay: TimeTick(0),
                    start_frame: 0,
                    end_frame,
                    loop_range,
                    external_owner: binding.owner.clone(),
                    external_stream: binding.stream.clone(),
                    external_wait: None,
                    spatialized: resolved.spatialized,
                    attenuation: resolved.attenuation.clone(),
                    blend_bindings: Vec::new(),
                    core_bindings: Vec::new(),
                    event_resource: None,
                    plugin: None,
                })
            } else {
                match missing_policy {
                    crate::ir::MissingPolicy::FailEvent => {
                        return Err(AuraliaError::InvalidArgument(
                            "missing required external source".into(),
                        ));
                    }
                    crate::ir::MissingPolicy::UseFallback => expand_node(
                        bank,
                        params,
                        switches,
                        external,
                        locale,
                        *fallback,
                        bus_index,
                        &resolved,
                        seed,
                        out,
                        cues,
                        depth + 1,
                    )?,
                    crate::ir::MissingPolicy::Wait => {
                        let placeholder = PcmMedia {
                            resource_id: *slot,
                            sample_rate: bank
                                .program
                                .media
                                .first()
                                .map_or(48_000, |media| media.sample_rate),
                            channels: 1,
                            frames: Arc::from([0.0_f32]),
                        };
                        out.push(VoicePlan {
                            resource_id: *slot,
                            media: placeholder,
                            gain: resolved.gain,
                            pitch_semitone: resolved.pitch_semitone,
                            bus,
                            priority: resolved.priority,
                            categories: Arc::from([]),
                            start_delay: TimeTick(0),
                            start_frame: 0,
                            end_frame: 1,
                            loop_range: None,
                            external_owner: None,
                            external_stream: None,
                            external_wait: Some((*slot, *timeout)),
                            spatialized: resolved.spatialized,
                            attenuation: resolved.attenuation.clone(),
                            blend_bindings: Vec::new(),
                            core_bindings: Vec::new(),
                            event_resource: None,
                            plugin: None,
                        });
                    }
                    crate::ir::MissingPolicy::SkipSource => {}
                }
            }
        }
        NodePayload::Layer { children } => {
            for child in children {
                expand_node(
                    bank,
                    params,
                    switches,
                    external,
                    locale,
                    *child,
                    bus_index,
                    &resolved,
                    seed,
                    out,
                    cues,
                    depth + 1,
                )?
            }
        }
        NodePayload::Sequence { children } => {
            let mut sequence_offset = TimeTick(0);
            for (child_index, child) in children.iter().enumerate() {
                let first = out.len();
                let first_cue = cues.len();
                expand_node(
                    bank,
                    params,
                    switches,
                    external,
                    locale,
                    *child,
                    bus_index,
                    &resolved,
                    seed,
                    out,
                    cues,
                    depth + 1,
                )?;
                if child_index + 1 < children.len()
                    && out[first..].iter().any(|plan| plan.loop_range.is_some())
                {
                    return Err(AuraliaError::InvalidArgument(
                        "only the final Sequence child may loop indefinitely".into(),
                    ));
                }
                let child_duration = out[first..]
                    .iter()
                    .map(|plan| {
                        TimeTick::from_authoring_samples(
                            plan.end_frame - plan.start_frame,
                            plan.media.sample_rate,
                        )
                        .map(|duration| plan.start_delay.0.saturating_add(duration.0))
                    })
                    .collect::<AuraliaResult<Vec<_>>>()?
                    .into_iter()
                    .max()
                    .unwrap_or(0);
                for plan in &mut out[first..] {
                    plan.start_delay =
                        TimeTick(plan.start_delay.0.saturating_add(sequence_offset.0));
                }
                for cue in &mut cues[first_cue..] {
                    cue.tick = TimeTick(cue.tick.0.saturating_add(sequence_offset.0));
                }
                sequence_offset = TimeTick(sequence_offset.0.saturating_add(child_duration));
            }
        }
        NodePayload::Random {
            mode,
            children,
            weights,
            avoid_last,
        } => {
            let mut selector = RandomSelector::new(
                node_seed(seed, node.stable_identity, 1),
                *avoid_last as usize,
            );
            let child_ids: Vec<_> = children.iter().map(|v| v.0).collect();
            let weights: Vec<_> = weights.iter().map(|v| *v as f64).collect();
            let selected = match mode {
                RandomMode::Weighted => selector.choose_weighted(&child_ids, &weights)?,
                RandomMode::ShuffleBag => selector.choose_shuffle_bag(&child_ids, &weights)?,
            };
            expand_node(
                bank,
                params,
                switches,
                external,
                locale,
                children[selected],
                bus_index,
                &resolved,
                seed,
                out,
                cues,
                depth + 1,
            )?
        }
        NodePayload::Switch {
            control,
            cases,
            default,
        } => {
            let value = switches.get(control).copied().unwrap_or(0);
            let child = cases
                .iter()
                .find(|(v, _)| *v == value)
                .map_or(*default, |(_, i)| *i);
            expand_node(
                bank,
                params,
                switches,
                external,
                locale,
                child,
                bus_index,
                &resolved,
                seed,
                out,
                cues,
                depth + 1,
            )?
        }
        NodePayload::Blend1D {
            parameter,
            curve,
            points,
            release: release_ticks,
        } => {
            let x = params.get(parameter).copied().unwrap_or(0.0);
            let point_values: Arc<[f32]> = points.iter().map(|point| point.0).collect();
            for (point_index, (_, child)) in points.iter().enumerate() {
                let first = out.len();
                expand_node(
                    bank,
                    params,
                    switches,
                    external,
                    locale,
                    *child,
                    bus_index,
                    &resolved,
                    seed,
                    out,
                    cues,
                    depth + 1,
                )?;
                let factor = blend_point_factor(&point_values, point_index, x, *curve);
                for plan in &mut out[first..] {
                    plan.blend_bindings.push(BlendVoiceBinding {
                        parameter: *parameter,
                        points: point_values.clone(),
                        point_index,
                        curve: *curve,
                        release: *release_ticks,
                        factor,
                        current_value: x,
                        origin: ParameterOrigin::Default,
                    });
                }
            }
        }
        NodePayload::Scatter {
            source,
            max_simultaneous,
        } => {
            let first = out.len();
            expand_node(
                bank,
                params,
                switches,
                external,
                locale,
                *source,
                bus_index,
                &resolved,
                seed,
                out,
                cues,
                depth + 1,
            )?;
            let keep = first.saturating_add(*max_simultaneous as usize);
            out.truncate(out.len().min(keep));
        }
        NodePayload::Timeline { timeline } => {
            let timeline = bank
                .program
                .timelines
                .get(timeline.0 as usize)
                .ok_or_else(|| AuraliaError::InvalidArgument("timeline index".into()))?;
            let mut items = timeline.items.iter().collect::<Vec<_>>();
            items.sort_by_key(|item| {
                (
                    item.start.0,
                    timeline_item_class(&item.kind),
                    item.track,
                    item.insertion_serial,
                )
            });
            let mut timeline_parameters = params.clone();
            let mut timeline_switches = switches.clone();
            for item in items {
                match &item.kind {
                    crate::ir::TimelineItemKind::Action(Action::SetParameter { target, value }) => {
                        timeline_parameters.insert(*target, *value);
                    }
                    crate::ir::TimelineItemKind::Action(
                        Action::SetState { target, value } | Action::SetSwitch { target, value },
                    ) => {
                        timeline_switches.insert(*target, *value);
                    }
                    _ => {}
                }
                match &item.kind {
                    crate::ir::TimelineItemKind::Play(child) => {
                        let first = out.len();
                        let first_cue = cues.len();
                        expand_node(
                            bank,
                            &timeline_parameters,
                            &timeline_switches,
                            external,
                            locale,
                            *child,
                            bus_index,
                            &resolved,
                            seed,
                            out,
                            cues,
                            depth + 1,
                        )?;
                        for plan in &mut out[first..] {
                            plan.start_delay =
                                TimeTick(plan.start_delay.0.saturating_add(item.start.0));
                            if item.duration.0 != 0 {
                                let duration_frames =
                                    item.duration.to_runtime_samples(plan.media.sample_rate)?;
                                plan.end_frame = plan
                                    .end_frame
                                    .min(plan.start_frame.saturating_add(duration_frames));
                            }
                        }
                        for cue in &mut cues[first_cue..] {
                            cue.tick = TimeTick(cue.tick.0.saturating_add(item.start.0));
                        }
                    }
                    crate::ir::TimelineItemKind::Marker(id) => cues.push(AuthoredCue {
                        tick: item.start,
                        source_node: idx.0,
                        insertion_serial: item.insertion_serial,
                        kind: CueKind::Marker(*id),
                    }),
                    crate::ir::TimelineItemKind::Action(action) => match action {
                        Action::EmitCallback(id) | Action::Trigger(id) => {
                            let kind = if matches!(action, Action::EmitCallback(_)) {
                                CueKind::User(*id)
                            } else {
                                CueKind::Trigger(*id)
                            };
                            cues.push(AuthoredCue {
                                tick: item.start,
                                source_node: idx.0,
                                insertion_serial: item.insertion_serial,
                                kind,
                            });
                        }
                        Action::Play(target) => {
                            let target_event = bank
                                .program
                                .events
                                .iter()
                                .find(|event| event.resource_id == *target)
                                .cloned()
                                .ok_or_else(|| {
                                    AuraliaError::InvalidArgument(
                                        "Timeline Play action target is not an Event".into(),
                                    )
                                })?;
                            let properties = bank
                                .program
                                .property_sets
                                .get(target_event.property_set.0 as usize)
                                .ok_or_else(|| {
                                    AuraliaError::InvalidArgument(
                                        "Timeline Play target property set".into(),
                                    )
                                })?;
                            let target_properties =
                                resolve_static_node_properties(bank, properties, &resolved);
                            let first_voice = out.len();
                            let first_cue = cues.len();
                            expand_node(
                                bank,
                                &timeline_parameters,
                                &timeline_switches,
                                external,
                                locale,
                                target_event.root,
                                target_event.output_bus,
                                &target_properties,
                                node_seed(seed, target_event.resource_id.0, 7),
                                out,
                                cues,
                                depth + 1,
                            )?;
                            let mut target_categories: Vec<_> = target_event
                                .categories
                                .iter()
                                .filter_map(|index| {
                                    bank.program
                                        .categories
                                        .get(index.0 as usize)
                                        .map(|category| category.resource_id)
                                })
                                .collect();
                            target_categories.sort();
                            target_categories.dedup();
                            let target_categories: Arc<[ResourceId]> = target_categories.into();
                            for plan in &mut out[first_voice..] {
                                plan.start_delay =
                                    TimeTick(plan.start_delay.0.saturating_add(item.start.0));
                                plan.categories = target_categories.clone();
                                plan.event_resource = Some(target_event.resource_id);
                            }
                            for cue in &mut cues[first_cue..] {
                                cue.tick = TimeTick(cue.tick.0.saturating_add(item.start.0));
                            }
                        }
                        _ => cues.push(AuthoredCue {
                            tick: item.start,
                            source_node: idx.0,
                            insertion_serial: item.insertion_serial,
                            kind: CueKind::Action(action.clone()),
                        }),
                    },
                }
            }
        }
        NodePayload::Instrument { plugin } | NodePayload::Generator { plugin } => {
            let manifest = bank
                .program
                .plugins
                .iter()
                .find(|manifest| manifest.resource_id == *plugin)
                .ok_or_else(|| AuraliaError::InvalidArgument("plugin manifest missing".into()))?;
            let module = bank
                .plugin_modules
                .iter()
                .find(|module| module.resource_id == manifest.module)
                .ok_or_else(|| AuraliaError::InvalidArgument("WasmModule missing".into()))?;
            let kind = match manifest.kind {
                crate::ir::PluginKind::Instrument => WasmPluginKind::Instrument,
                crate::ir::PluginKind::AudioGenerator => WasmPluginKind::AudioGenerator,
                crate::ir::PluginKind::EventProcessor => WasmPluginKind::EventProcessor,
                crate::ir::PluginKind::EventGenerator => WasmPluginKind::EventGenerator,
                _ => {
                    return Err(AuraliaError::InvalidArgument(
                        "playable references an incompatible plugin kind".into(),
                    ));
                }
            };
            let mut plugin_parameters = manifest
                .parameters
                .iter()
                .map(|parameter| {
                    Ok(PluginVoiceParameter {
                        parameter_id: parameter.parameter_id,
                        default_value: control_value_as_scalar(&parameter.default)?,
                    })
                })
                .collect::<AuraliaResult<Vec<_>>>()?;
            let parameter_bindings = bank
                .program
                .bindings
                .iter()
                .filter(|binding| {
                    binding.target_kind == crate::ir::BindingTargetKind::PluginParameter
                        && binding.target_resource == *plugin
                })
                .map(|binding| {
                    let current_source = if let Some(value) = params.get(&binding.source) {
                        *value
                    } else {
                        let control = bank
                            .program
                            .controls
                            .iter()
                            .find(|control| control.resource_id == binding.source)
                            .ok_or_else(|| {
                                AuraliaError::InvalidArgument(
                                    "binding source control missing".into(),
                                )
                            })?;
                        control_value_as_scalar(&control.default)?
                    };
                    let value = evaluate_binding_curve(
                        &binding.points,
                        binding.interpolation,
                        current_source,
                    );
                    let target = plugin_parameters
                        .iter_mut()
                        .find(|parameter| {
                            parameter.parameter_id == binding.property_or_parameter_id
                        })
                        .ok_or_else(|| {
                            AuraliaError::InvalidArgument("binding target parameter missing".into())
                        })?;
                    target.default_value = value;
                    Ok(PluginParameterBindingState {
                        source: binding.source,
                        target_parameter: binding.property_or_parameter_id,
                        points: binding.points.clone().into(),
                        interpolation: binding.interpolation,
                        current_source,
                        origin: ParameterOrigin::Default,
                    })
                })
                .collect::<AuraliaResult<Vec<_>>>()?;
            let event_streams: Vec<_> = if matches!(
                kind,
                WasmPluginKind::Instrument | WasmPluginKind::EventProcessor
            ) {
                external
                    .values()
                    .filter_map(|binding| binding.event_stream.clone())
                    .collect()
            } else {
                Vec::new()
            };
            let output_event_streams: Vec<_> = if matches!(
                kind,
                WasmPluginKind::EventProcessor | WasmPluginKind::EventGenerator
            ) {
                external
                    .values()
                    .filter_map(|binding| binding.event_stream.clone())
                    .collect()
            } else {
                Vec::new()
            };
            let owners: Vec<_> = external
                .values()
                .filter_map(|binding| binding.owner.clone())
                .collect();
            out.push(VoicePlan {
                resource_id: *plugin,
                media: PcmMedia {
                    resource_id: *plugin,
                    sample_rate: 48_000,
                    channels: 1,
                    frames: Arc::from([0.0_f32]),
                },
                gain: resolved.gain,
                pitch_semitone: resolved.pitch_semitone,
                bus,
                priority: resolved.priority,
                categories: Arc::from([]),
                start_delay: TimeTick(0),
                start_frame: 0,
                end_frame: 1,
                loop_range: None,
                external_owner: None,
                external_stream: None,
                external_wait: None,
                spatialized: resolved.spatialized,
                attenuation: resolved.attenuation.clone(),
                blend_bindings: Vec::new(),
                core_bindings: Vec::new(),
                event_resource: None,
                plugin: Some(PluginVoicePlan {
                    resource_id: *plugin,
                    module: module.bytes.clone(),
                    kind,
                    abi: manifest.abi,
                    max_tail_samples: manifest.max_tail_samples,
                    parameters: plugin_parameters.into(),
                    parameter_bindings: parameter_bindings.into(),
                    event_streams: event_streams.into(),
                    output_event_streams: output_event_streams.into(),
                    _owners: owners.into(),
                }),
            });
        }
        NodePayload::Reference { .. } => {}
    }
    Ok(())
}

fn cue_order(kind: &CueKind) -> u8 {
    match kind {
        CueKind::Action(Action::SetParameter { .. } | Action::RampParameter { .. }) => 2,
        CueKind::Action(Action::SetState { .. } | Action::SetSwitch { .. }) => 3,
        CueKind::Action(
            Action::Stop { .. }
            | Action::Pause(_)
            | Action::Resume(_)
            | Action::ApplySnapshot { .. }
            | Action::ReleaseSnapshot { .. },
        ) => 4,
        CueKind::ApplySnapshot { .. } => 4,
        CueKind::Action(Action::Play(_)) => 5,
        CueKind::Marker(_)
        | CueKind::User(_)
        | CueKind::Trigger(_)
        | CueKind::Action(Action::EmitCallback(_) | Action::Trigger(_)) => 6,
    }
}

fn wasm_event_order_class(event_type: u16) -> u8 {
    match event_type {
        2 => 1,                 // NoteOff / voice release
        3 | 4 | 5 | 6 | 9 => 2, // parameter and continuous control
        8 => 3,                 // transport/state-like control
        1 => 5,                 // NoteOn
        7 => 6,                 // trigger/user event
        _ => u8::MAX,
    }
}

fn timeline_item_class(kind: &crate::ir::TimelineItemKind) -> u8 {
    match kind {
        crate::ir::TimelineItemKind::Action(
            Action::SetParameter { .. } | Action::RampParameter { .. },
        ) => 2,
        crate::ir::TimelineItemKind::Action(Action::SetState { .. } | Action::SetSwitch { .. }) => {
            3
        }
        crate::ir::TimelineItemKind::Action(
            Action::Stop { .. }
            | Action::Pause(_)
            | Action::Resume(_)
            | Action::ApplySnapshot { .. }
            | Action::ReleaseSnapshot { .. },
        ) => 4,
        crate::ir::TimelineItemKind::Play(_)
        | crate::ir::TimelineItemKind::Action(Action::Play(_)) => 5,
        crate::ir::TimelineItemKind::Marker(_)
        | crate::ir::TimelineItemKind::Action(Action::EmitCallback(_) | Action::Trigger(_)) => 6,
    }
}

fn blend_point_factor(points: &[f32], point_index: usize, x: f32, curve: BlendCurve) -> f32 {
    if points.len() == 1 {
        return (point_index == 0) as u8 as f32;
    }
    if x <= points[0] {
        return (point_index == 0) as u8 as f32;
    }
    if x >= points[points.len() - 1] {
        return (point_index + 1 == points.len()) as u8 as f32;
    }
    let right = points.partition_point(|point| *point < x);
    let left = right - 1;
    let t = (x - points[left]) / (points[right] - points[left]);
    let (left_gain, right_gain) = match curve {
        BlendCurve::Linear => (1.0 - t, t),
        BlendCurve::EqualPower => ((1.0 - t).sqrt(), t.sqrt()),
    };
    if point_index == left {
        left_gain
    } else if point_index == right {
        right_gain
    } else {
        0.0
    }
}

fn render_external_stream_voice(
    config: &RuntimeConfig,
    mixer: &MixerGraph,
    scratch: &mut [f32],
    frames: u32,
    voice: &mut Voice,
    block_start: u64,
    snapshots: &[Option<ActiveSnapshot>],
    tuning: &BTreeMap<(ResourceId, PropertyId), f32>,
    listener: SpatialTransform,
) -> Option<u64> {
    let stream = voice.external_stream.as_ref().expect("checked").clone();
    let output_channels = config.output_layout.channels();
    let source_channels = stream.channels as usize;
    let bus = *mixer.by_id.get(&voice.bus).unwrap_or(&mixer.master);
    let bus_stride = frames as usize * output_channels;
    let base = bus * bus_stride;
    let (spatial_gain, pan) = if voice.spatialized {
        let gain = voice.attenuation.as_ref().map_or(1.0, |attenuation| {
            db_to_gain(
                attenuation
                    .gain
                    .evaluate(distance_mm(listener.position, voice.spatial.position))
                    as f32
                    / 256.0,
            )
        });
        let direction = listener_space_direction(listener, voice.spatial.position);
        let horizontal = (direction[0] * direction[0] + direction[2] * direction[2]).sqrt();
        let pan = if horizontal > 1e-6 {
            (direction[0] / horizontal).clamp(-1.0, 1.0)
        } else {
            0.0
        };
        (gain, pan)
    } else {
        (1.0, 0.0)
    };
    for frame_index in 0..frames as usize {
        if voice.delay_remaining > 0 {
            voice.delay_remaining -= 1;
            continue;
        }
        let Some(frame) = stream.frames.pop() else {
            if stream.closed.load(Ordering::Acquire) {
                return Some(block_start.saturating_add(frame_index as u64));
            }
            continue;
        };
        if voice.state == LogicalVoiceState::Virtual {
            continue;
        }
        if voice.blend_remaining > 0 {
            voice.blend_gain += voice.blend_step;
            voice.blend_remaining -= 1;
            if voice.blend_remaining == 0 {
                voice.blend_gain = voice.blend_target;
                voice.blend_step = 0.0;
                if voice.blend_target <= f32::EPSILON {
                    voice.blend_dormant = true;
                    voice.state = LogicalVoiceState::Virtual;
                    return None;
                }
            }
        }
        let release = if voice.state == LogicalVoiceState::Releasing {
            if voice.release_remaining == 0 {
                return Some(block_start.saturating_add(frame_index as u64));
            }
            voice.release_remaining -= 1;
            voice.release_remaining as f32 / (voice.release_remaining + 1) as f32
        } else {
            1.0
        };
        for channel in 0..output_channels {
            let sample = if source_channels == 1 {
                frame.samples[0]
            } else if source_channels == output_channels {
                frame.samples[channel]
            } else if output_channels == 1 {
                frame.samples[..source_channels].iter().sum::<f32>() / source_channels as f32
            } else {
                frame.samples[channel.min(source_channels - 1)]
            };
            let pan_gain = if voice.spatialized && source_channels == 1 && output_channels >= 2 {
                match channel {
                    0 => (1.0 - pan).sqrt(),
                    1 => (1.0 + pan).sqrt(),
                    _ => 0.0,
                }
            } else {
                1.0
            };
            let value = sample * voice.gain * voice.blend_gain * release * spatial_gain * pan_gain;
            let dynamic_gain = db_to_gain(
                snapshot_gain_db(snapshots, voice, frame_index as u64)
                    + live_tuning_gain_db(tuning, voice)
                    + core_binding_scalar(voice, PropertyId::GAIN_DB),
            );
            let value = value * dynamic_gain;
            scratch[base + frame_index * output_channels + channel] += value;
            voice.last_samples[channel] = value;
        }
        if voice.state == LogicalVoiceState::Releasing && voice.release_remaining == 0
            || stream.closed.load(Ordering::Acquire) && stream.frames.is_empty()
        {
            return Some(block_start.saturating_add(frame_index as u64 + 1));
        }
    }
    None
}

fn render_plugin_voice(
    config: &RuntimeConfig,
    mixer: &MixerGraph,
    bus_scratch: &mut [f32],
    frames: u32,
    voice: &mut Voice,
    block_start: u64,
    snapshots: &[Option<ActiveSnapshot>],
    tuning: &BTreeMap<(ResourceId, PropertyId), f32>,
    diagnostics: &ArrayQueue<Diagnostic>,
) -> Option<u64> {
    let skipped = voice.delay_remaining.min(frames as u64) as usize;
    voice.delay_remaining = voice.delay_remaining.saturating_sub(frames as u64);
    if skipped == frames as usize {
        return None;
    }
    let active_frames = frames as usize - skipped;
    let active_runtime_start = block_start.saturating_add(skipped as u64);
    let channels = config.output_layout.channels();
    let snapshot_resource = voice.resource;
    let snapshot_event_resource = voice.event_resource;
    let snapshot_bus = voice.bus;
    let snapshot_categories = voice.categories.clone();
    let core_gain_db = core_binding_scalar(voice, PropertyId::GAIN_DB);
    let tuning_gain_db = live_tuning_gain_db(tuning, voice);
    let plugin = voice.plugin.as_mut().expect("plugin voice");
    let audio_output_channels = if matches!(
        plugin.instance.kind(),
        WasmPluginKind::EventProcessor | WasmPluginKind::EventGenerator
    ) {
        0
    } else {
        channels
    };

    for stream in plugin.event_streams.iter() {
        while let Some(packet) = stream.events.pop() {
            if plugin.pending_events.len() < plugin.pending_events.capacity() {
                plugin.pending_events.push(packet);
            } else {
                let _ = diagnostics.push(Diagnostic {
                    severity: Severity::Warning,
                    code: 0x5402,
                    classification: DiagnosticClass::Recoverable,
                    runtime_sample_time: active_runtime_start,
                    resource_id: Some(plugin.resource_id),
                    runtime_handle: Some(voice.event),
                    authoring_id: None,
                    message_template_id: 0x5402,
                    numeric_context: [plugin.pending_events.capacity() as i64, 0, 0, 0],
                });
            }
        }
    }
    plugin.ordered_input_events.clear();
    for parameter in &mut plugin.parameters {
        let value = snapshot_plugin_parameter_value(
            snapshots,
            plugin.resource_id,
            parameter.parameter_id,
            parameter.default_value,
            0,
        );
        if !parameter.initialized || parameter.last_sent.to_bits() != value.to_bits() {
            if plugin.ordered_input_events.len() < plugin.ordered_input_events.capacity() {
                plugin.ordered_input_events.push(OrderedWasmEvent {
                    event: WasmEvent {
                        event_type: 9,
                        flags: 0,
                        sample_offset: 0,
                        note_or_target_id: u64::from(parameter.parameter_id),
                        value0: value,
                        value1: value,
                        id: parameter.parameter_id,
                    },
                    insertion_serial: u64::from(parameter.parameter_id),
                });
                parameter.last_sent = value;
                parameter.initialized = true;
            } else {
                let _ = diagnostics.push(Diagnostic {
                    severity: Severity::Warning,
                    code: 0x5403,
                    classification: DiagnosticClass::Recoverable,
                    runtime_sample_time: active_runtime_start,
                    resource_id: Some(plugin.resource_id),
                    runtime_handle: Some(voice.event),
                    authoring_id: None,
                    message_template_id: 0x5403,
                    numeric_context: [plugin.ordered_input_events.capacity() as i64, 9, 0, 0],
                });
            }
        }
    }
    let mut pending_index = 0;
    while pending_index < plugin.pending_events.len() {
        let packet = plugin.pending_events[pending_index];
        let event_time = packet
            .block_start
            .saturating_add(u64::from(packet.event.sample_offset));
        let (range_start, range_end) = match packet.time_domain {
            ExternalEventTimeDomain::RuntimeSampleTime => (
                active_runtime_start,
                active_runtime_start.saturating_add(active_frames as u64),
            ),
            ExternalEventTimeDomain::EventLocal => (
                plugin.local_sample_time,
                plugin
                    .local_sample_time
                    .saturating_add(active_frames as u64),
            ),
        };
        if event_time >= range_end {
            pending_index += 1;
            continue;
        }
        let mut event = packet.event;
        event.sample_offset = event_time
            .saturating_sub(range_start)
            .min(active_frames as u64 - 1) as u32;
        if plugin.ordered_input_events.len() < plugin.ordered_input_events.capacity() {
            plugin.ordered_input_events.push(OrderedWasmEvent {
                event,
                insertion_serial: packet.insertion_serial,
            });
        } else {
            let _ = diagnostics.push(Diagnostic {
                severity: Severity::Warning,
                code: 0x5403,
                classification: DiagnosticClass::Recoverable,
                runtime_sample_time: active_runtime_start,
                resource_id: Some(plugin.resource_id),
                runtime_handle: Some(voice.event),
                authoring_id: None,
                message_template_id: 0x5403,
                numeric_context: [plugin.ordered_input_events.capacity() as i64, 0, 0, 0],
            });
        }
        plugin.pending_events.swap_remove(pending_index);
    }
    plugin.ordered_input_events.sort_unstable_by_key(|ordered| {
        (
            ordered.event.sample_offset,
            wasm_event_order_class(ordered.event.event_type),
            ordered.insertion_serial,
            ordered.event.id,
            ordered.event.note_or_target_id,
        )
    });
    plugin.input_events.clear();
    plugin.input_events.extend(
        plugin
            .ordered_input_events
            .iter()
            .map(|ordered| ordered.event),
    );
    let (event_count, faulted, tail_finished) = match &mut plugin.instance {
        PluginVoiceInstance::Auralia(instance) => {
            let status = instance.process_into_with_transport(
                active_frames as u32,
                &[],
                &plugin.input_events,
                WasmTransportState {
                    runtime_sample_start: active_runtime_start,
                    event_local_sample_start: plugin.local_sample_time,
                    ..WasmTransportState::default()
                },
                &mut plugin.output_planar[..active_frames * audio_output_channels],
                &mut plugin.output_events,
            );
            (
                status.event_count as usize,
                status.faulted,
                status.tail_finished,
            )
        }
        PluginVoiceInstance::WebClap(instance) => {
            plugin.webclap_events.clear();
            for event in &plugin.input_events {
                let converted = match event.event_type {
                    1 => Some(WebClapEvent::NoteOn {
                        sample_offset: event.sample_offset,
                        channel: event.id.min(15) as i16,
                        key: event.note_or_target_id.min(127) as i16,
                        velocity: f64::from(event.value0.clamp(0.0, 1.0)),
                    }),
                    2 => Some(WebClapEvent::NoteOff {
                        sample_offset: event.sample_offset,
                        channel: event.id.min(15) as i16,
                        key: event.note_or_target_id.min(127) as i16,
                        velocity: f64::from(event.value0.clamp(0.0, 1.0)),
                    }),
                    9 => Some(WebClapEvent::Parameter {
                        sample_offset: event.sample_offset,
                        id: event.id,
                        value: f64::from(event.value0),
                    }),
                    _ => None,
                };
                if let Some(event) = converted {
                    plugin.webclap_events.push(event);
                }
            }
            let processed = instance.process_into(
                active_frames as u32,
                &[],
                &plugin.webclap_events,
                &mut plugin.webclap_output_interleaved[..active_frames * audio_output_channels],
            );
            for frame in 0..active_frames {
                for channel in 0..audio_output_channels {
                    plugin.output_planar[channel * active_frames + frame] =
                        plugin.webclap_output_interleaved[frame * audio_output_channels + channel];
                }
            }
            (0, !processed, false)
        }
    };
    if faulted {
        if !plugin.fault_reported {
            plugin.fault_reported = true;
            let _ = diagnostics.push(Diagnostic {
                severity: Severity::Error,
                code: 0x5401,
                classification: DiagnosticClass::InstanceFatal,
                runtime_sample_time: active_runtime_start,
                resource_id: Some(plugin.resource_id),
                runtime_handle: Some(voice.event),
                authoring_id: None,
                message_template_id: 0x5401,
                numeric_context: [0; 4],
            });
        }
        return Some(active_runtime_start);
    }

    for (event_index, event) in plugin.output_events[..event_count]
        .iter()
        .copied()
        .enumerate()
    {
        let packet = ExternalEventPacket {
            time_domain: ExternalEventTimeDomain::RuntimeSampleTime,
            block_start: active_runtime_start,
            block_frames: active_frames as u32,
            event,
            insertion_serial: event_index as u64,
        };
        for stream in plugin.output_event_streams.iter() {
            if stream.events.push(packet).is_err() {
                let _ = diagnostics.push(Diagnostic {
                    severity: Severity::Warning,
                    code: 0x5404,
                    classification: DiagnosticClass::Recoverable,
                    runtime_sample_time: active_runtime_start
                        .saturating_add(u64::from(event.sample_offset)),
                    resource_id: Some(plugin.resource_id),
                    runtime_handle: Some(voice.event),
                    authoring_id: None,
                    message_template_id: 0x5404,
                    numeric_context: [stream.events.capacity() as i64, event_index as i64, 0, 0],
                });
            }
        }
    }

    let bus = mixer.by_id.get(&voice.bus).copied().unwrap_or(mixer.master);
    let stride = frames as usize * channels;
    for frame in 0..active_frames {
        let snapshot_gain = db_to_gain(
            snapshot_gain_db_for_targets(
                snapshots,
                snapshot_resource,
                snapshot_event_resource,
                snapshot_bus,
                &snapshot_categories,
                frame as u64,
            ) + tuning_gain_db
                + core_gain_db,
        );
        let release_gain =
            if voice.state == LogicalVoiceState::Releasing && voice.release_remaining > 0 {
                (voice.release_remaining.saturating_sub(frame as u64) as f32
                    / voice.release_remaining as f32)
                    .clamp(0.0, 1.0)
            } else {
                1.0
            };
        for channel in 0..audio_output_channels {
            bus_scratch[bus * stride + (frame + skipped) * channels + channel] += plugin
                .output_planar[channel * active_frames + frame]
                * voice.gain
                * snapshot_gain
                * release_gain;
        }
    }
    plugin.local_sample_time = plugin
        .local_sample_time
        .saturating_add(active_frames as u64);
    if voice.state == LogicalVoiceState::Releasing {
        voice.release_remaining = voice.release_remaining.saturating_sub(active_frames as u64);
    }
    if tail_finished
        || (plugin.max_tail_samples > 0 && plugin.local_sample_time >= plugin.max_tail_samples)
        || (voice.state == LogicalVoiceState::Releasing && voice.release_remaining == 0)
    {
        Some(active_runtime_start.saturating_add(active_frames as u64))
    } else {
        None
    }
}

fn render_voice(
    config: &RuntimeConfig,
    mixer: &MixerGraph,
    scratch: &mut [f32],
    frames: u32,
    voice: &mut Voice,
    block_start: u64,
    snapshots: &[Option<ActiveSnapshot>],
    tuning: &BTreeMap<(ResourceId, PropertyId), f32>,
    listener: SpatialTransform,
) -> Option<u64> {
    if voice.external_wait_slot.is_some() {
        let active_frames = if voice.delay_remaining >= frames as u64 {
            voice.delay_remaining -= frames as u64;
            0
        } else {
            let active = frames as u64 - voice.delay_remaining;
            voice.delay_remaining = 0;
            active
        };
        if active_frames >= voice.external_wait_remaining {
            let delayed_frames = frames as u64 - active_frames;
            let completion_sample_time = block_start
                .saturating_add(delayed_frames)
                .saturating_add(voice.external_wait_remaining);
            voice.external_wait_remaining = 0;
            voice.external_wait_timed_out = true;
            return Some(completion_sample_time);
        }
        voice.external_wait_remaining -= active_frames;
        return None;
    }
    if voice.blend_dormant {
        return None;
    }
    if voice.external_stream.is_some() {
        return render_external_stream_voice(
            config,
            mixer,
            scratch,
            frames,
            voice,
            block_start,
            snapshots,
            tuning,
            listener,
        );
    }
    if voice.state == LogicalVoiceState::Virtual {
        for frame in 0..frames as u64 {
            if voice.delay_remaining > 0 {
                voice.delay_remaining -= 1;
                continue;
            }
            normalize_voice_cursor(voice);
            if voice.loop_range.is_none() && voice.cursor >= voice.end_frame as f64 {
                return Some(block_start.saturating_add(frame));
            }
            voice.cursor += playback_step(voice, snapshots, tuning, frame);
            normalize_voice_cursor(voice);
            if voice.loop_range.is_none() && voice.cursor >= voice.end_frame as f64 {
                return Some(block_start.saturating_add(frame + 1));
            }
        }
        return None;
    }
    let channels = config.output_layout.channels();
    let src_ch = voice.media.channels as usize;
    let bus = *mixer.by_id.get(&voice.bus).unwrap_or(&mixer.master);
    let bus_stride = frames as usize * channels;
    let base = bus * bus_stride;
    let (spatial_gain, pan) = if voice.spatialized {
        let gain = voice.attenuation.as_ref().map_or(1.0, |attenuation| {
            db_to_gain(
                attenuation
                    .gain
                    .evaluate(distance_mm(listener.position, voice.spatial.position))
                    as f32
                    / 256.0,
            )
        });
        let direction = listener_space_direction(listener, voice.spatial.position);
        let horizontal = (direction[0] * direction[0] + direction[2] * direction[2]).sqrt();
        let pan = if horizontal > 1e-6 {
            (direction[0] / horizontal).clamp(-1.0, 1.0)
        } else {
            0.0
        };
        (gain, pan)
    } else {
        (1.0, 0.0)
    };
    for frame in 0..frames as usize {
        if voice.blend_remaining > 0 {
            voice.blend_gain += voice.blend_step;
            voice.blend_remaining -= 1;
            if voice.blend_remaining == 0 {
                voice.blend_gain = voice.blend_target;
                voice.blend_step = 0.0;
                if voice.blend_target <= f32::EPSILON {
                    voice.blend_dormant = true;
                    voice.state = LogicalVoiceState::Virtual;
                    return None;
                }
            }
        }
        if voice.delay_remaining > 0 {
            voice.delay_remaining -= 1;
            continue;
        }
        normalize_voice_cursor(voice);
        let src_frame = voice.cursor.floor() as u64;
        if src_frame >= voice.end_frame {
            return Some(block_start.saturating_add(frame as u64));
        }
        let release = if voice.state == LogicalVoiceState::Releasing {
            if voice.release_remaining == 0 {
                return Some(block_start.saturating_add(frame as u64));
            }
            voice.release_remaining -= 1;
            voice.release_remaining as f32 / (voice.release_remaining + 1) as f32
        } else {
            1.0
        };
        for ch in 0..channels {
            let next_frame = if voice
                .loop_range
                .is_some_and(|(_, loop_end)| src_frame + 1 >= loop_end)
            {
                voice.loop_range.expect("checked").0
            } else {
                (src_frame + 1).min(voice.end_frame - 1)
            };
            let fraction = (voice.cursor - src_frame as f64) as f32;
            let first = if voice.spatialized && src_ch == 1 && channels >= 2 {
                if ch < 2 {
                    voice.media.frames[src_frame as usize]
                } else {
                    0.0
                }
            } else {
                mapped_media_sample(voice, src_frame, src_ch, channels, ch)
            };
            let second = if voice.spatialized && src_ch == 1 && channels >= 2 {
                if ch < 2 {
                    voice.media.frames[next_frame as usize]
                } else {
                    0.0
                }
            } else {
                mapped_media_sample(voice, next_frame, src_ch, channels, ch)
            };
            let sample = first + (second - first) * fraction;
            let pan_gain = if voice.spatialized && channels >= 2 {
                match ch {
                    0 => (1.0 - pan).sqrt(),
                    1 => (1.0 + pan).sqrt(),
                    _ => 0.0,
                }
            } else {
                1.0
            };
            let v = sample * voice.gain * voice.blend_gain * release * spatial_gain * pan_gain;
            let dynamic_gain = db_to_gain(
                snapshot_gain_db(snapshots, voice, frame as u64)
                    + live_tuning_gain_db(tuning, voice)
                    + core_binding_scalar(voice, PropertyId::GAIN_DB),
            );
            let v = v * dynamic_gain;
            scratch[base + frame * channels + ch] += v;
            voice.last_samples[ch] = v
        }
        voice.cursor += playback_step(voice, snapshots, tuning, frame as u64);
        normalize_voice_cursor(voice);
        if voice.loop_range.is_none() && voice.cursor >= voice.end_frame as f64
            || voice.state == LogicalVoiceState::Releasing && voice.release_remaining == 0
        {
            return Some(block_start.saturating_add(frame as u64 + 1));
        }
    }
    None
}

fn listener_space_direction(listener: SpatialTransform, source: [f32; 3]) -> [f32; 3] {
    let vector = [
        source[0] - listener.position[0],
        source[1] - listener.position[1],
        source[2] - listener.position[2],
    ];
    // Rotate by the inverse unit listener orientation using q*v*q^-1's vector form.
    let q = [
        -listener.orientation[0],
        -listener.orientation[1],
        -listener.orientation[2],
        listener.orientation[3],
    ];
    let u = [q[0], q[1], q[2]];
    let dot_uv = u[0] * vector[0] + u[1] * vector[1] + u[2] * vector[2];
    let dot_uu = u[0] * u[0] + u[1] * u[1] + u[2] * u[2];
    let cross = [
        u[1] * vector[2] - u[2] * vector[1],
        u[2] * vector[0] - u[0] * vector[2],
        u[0] * vector[1] - u[1] * vector[0],
    ];
    [
        2.0 * dot_uv * u[0] + (q[3] * q[3] - dot_uu) * vector[0] + 2.0 * q[3] * cross[0],
        2.0 * dot_uv * u[1] + (q[3] * q[3] - dot_uu) * vector[1] + 2.0 * q[3] * cross[1],
        2.0 * dot_uv * u[2] + (q[3] * q[3] - dot_uu) * vector[2] + 2.0 * q[3] * cross[2],
    ]
}

fn resolve_localized_media(program: &Program, locale: &str, logical: ResourceId) -> ResourceId {
    let mut current = Some(locale);
    for _ in 0..16 {
        let Some(locale) = current else { break };
        let Some(table) = program
            .localization
            .iter()
            .find(|table| table.locale == locale)
        else {
            break;
        };
        if let Ok(index) = table
            .entries
            .binary_search_by_key(&logical, |entry| entry.0)
        {
            return table.entries[index].1;
        }
        current = table.fallback.as_deref();
    }
    logical
}

fn normalize_voice_cursor(voice: &mut Voice) {
    if let Some((loop_start, loop_end)) = voice.loop_range {
        let length = (loop_end - loop_start) as f64;
        if voice.cursor >= loop_end as f64 {
            voice.cursor = loop_start as f64 + (voice.cursor - loop_start as f64) % length;
        }
    }
}

fn mapped_media_sample(
    voice: &Voice,
    frame: u64,
    source_channels: usize,
    output_channels: usize,
    output_channel: usize,
) -> f32 {
    let source = |channel: usize| {
        voice.media.frames[frame as usize * source_channels + channel.min(source_channels - 1)]
    };
    match (source_channels, output_channels) {
        (1, 1) => source(0),
        (1, 2) => source(0),
        (_, 1) if source_channels >= 2 => 0.5 * (source(0) + source(1)),
        (source_count, output_count) if source_count == output_count => source(output_channel),
        (1, output_count) if output_count >= 3 => {
            if output_channel == 2 {
                source(0)
            } else {
                0.0
            }
        }
        (_, _) if output_channel < source_channels.min(output_channels) => source(output_channel),
        _ => 0.0,
    }
}
fn snapshot_gain_db(snapshots: &[Option<ActiveSnapshot>], voice: &Voice, frame: u64) -> f32 {
    snapshot_gain_db_for_targets(
        snapshots,
        voice.resource,
        voice.event_resource,
        voice.bus,
        &voice.categories,
        frame,
    )
}

fn live_tuning_gain_db(tuning: &BTreeMap<(ResourceId, PropertyId), f32>, voice: &Voice) -> f32 {
    let static_base_db = 20.0 * voice.base_gain.max(1.0e-9).log10();
    tuning
        .iter()
        .filter_map(|((target, property), value)| {
            if *property != PropertyId::GAIN_DB {
                None
            } else if *target == voice.resource || *target == voice.event_resource {
                Some(*value - static_base_db)
            } else if voice.categories.contains(target) {
                Some(*value - voice.category_default_db)
            } else if *target == voice.bus {
                Some(*value)
            } else {
                None
            }
        })
        .sum()
}

fn playback_step(
    voice: &Voice,
    snapshots: &[Option<ActiveSnapshot>],
    tuning: &BTreeMap<(ResourceId, PropertyId), f32>,
    frame: u64,
) -> f64 {
    let tuning_pitch = tuning
        .iter()
        .filter_map(|((target, property), value)| {
            if *property != PropertyId::PITCH_SEMITONE {
                None
            } else if *target == voice.resource || *target == voice.event_resource {
                Some(*value - voice.pitch_semitone)
            } else if *target == voice.bus || voice.categories.contains(target) {
                Some(*value)
            } else {
                None
            }
        })
        .sum::<f32>();
    let snapshot_pitch = snapshot_pitch_semitone(snapshots, voice, frame);
    let binding_pitch = core_binding_scalar(voice, PropertyId::PITCH_SEMITONE);
    voice.step * 2.0_f64.powf((tuning_pitch + snapshot_pitch + binding_pitch) as f64 / 12.0)
}

fn core_binding_scalar(voice: &Voice, property: PropertyId) -> f32 {
    voice
        .core_bindings
        .iter()
        .filter(|binding| binding.property == property)
        .map(|binding| binding.value)
        .sum()
}

fn snapshot_pitch_semitone(snapshots: &[Option<ActiveSnapshot>], voice: &Voice, frame: u64) -> f32 {
    let mut value = 0.0;
    let mut previous: Option<(i16, u64)> = None;
    loop {
        let next = snapshots
            .iter()
            .flatten()
            .filter(|snapshot| {
                previous.is_none_or(|key| {
                    (snapshot.definition.priority, snapshot.activation_serial) > key
                })
            })
            .min_by_key(|snapshot| (snapshot.definition.priority, snapshot.activation_serial));
        let Some(snapshot) = next else { break };
        previous = Some((snapshot.definition.priority, snapshot.activation_serial));
        let weight = snapshot.weight_at(frame).clamp(0.0, 1.0);
        for target in &snapshot.definition.modifiers {
            if target.property_or_parameter_id != u32::from(PropertyId::PITCH_SEMITONE.0)
                || !(target.resource_id == voice.resource
                    || target.resource_id == voice.event_resource
                    || target.resource_id == voice.bus
                    || voice.categories.contains(&target.resource_id))
            {
                continue;
            }
            value = match target.modifier {
                SnapshotModifier::AddSemitone(delta) | SnapshotModifier::AddDb(delta) => {
                    value + delta * weight
                }
                SnapshotModifier::Multiply(factor) => value * (1.0 + (factor - 1.0) * weight),
                SnapshotModifier::LerpTo(target) => value + (target - value) * weight,
                SnapshotModifier::OverrideBool(_) | SnapshotModifier::OverrideEnum(_) => value,
            };
        }
    }
    value
}

fn snapshot_gain_db_for_targets(
    snapshots: &[Option<ActiveSnapshot>],
    resource: ResourceId,
    event_resource: ResourceId,
    bus: ResourceId,
    categories: &[ResourceId],
    frame: u64,
) -> f32 {
    let mut gain_db = 0.0;
    let mut previous: Option<(i16, u64)> = None;
    loop {
        let next = snapshots
            .iter()
            .flatten()
            .filter(|snapshot| {
                previous.is_none_or(|key| {
                    (snapshot.definition.priority, snapshot.activation_serial) > key
                })
            })
            .min_by_key(|snapshot| (snapshot.definition.priority, snapshot.activation_serial));
        let Some(snapshot) = next else { break };
        previous = Some((snapshot.definition.priority, snapshot.activation_serial));
        let weight = snapshot.weight_at(frame);
        for target in &snapshot.definition.modifiers {
            if target.property_or_parameter_id == u32::from(PropertyId::GAIN_DB.0)
                && matches!(target.resource_id,id if id==resource||id==event_resource||id==bus||categories.contains(&id))
            {
                let weight = weight.clamp(0.0, 1.0);
                gain_db = match target.modifier {
                    SnapshotModifier::AddDb(value) => gain_db + value * weight,
                    SnapshotModifier::Multiply(value) => gain_db * (1.0 + (value - 1.0) * weight),
                    SnapshotModifier::LerpTo(value) => gain_db + (value - gain_db) * weight,
                    SnapshotModifier::AddSemitone(_)
                    | SnapshotModifier::OverrideBool(_)
                    | SnapshotModifier::OverrideEnum(_) => gain_db,
                };
            }
        }
    }
    gain_db
}

fn snapshot_plugin_parameter_value(
    snapshots: &[Option<ActiveSnapshot>],
    plugin: ResourceId,
    parameter_id: u32,
    mut value: f32,
    frame: u64,
) -> f32 {
    let mut previous: Option<(i16, u64)> = None;
    loop {
        let next = snapshots
            .iter()
            .flatten()
            .filter(|snapshot| {
                previous.is_none_or(|key| {
                    (snapshot.definition.priority, snapshot.activation_serial) > key
                })
            })
            .min_by_key(|snapshot| (snapshot.definition.priority, snapshot.activation_serial));
        let Some(snapshot) = next else { break };
        previous = Some((snapshot.definition.priority, snapshot.activation_serial));
        let weight = snapshot.weight_at(frame).clamp(0.0, 1.0);
        for target in &snapshot.definition.modifiers {
            if target.resource_id != plugin || target.property_or_parameter_id != parameter_id {
                continue;
            }
            value = match target.modifier {
                SnapshotModifier::AddDb(delta) | SnapshotModifier::AddSemitone(delta) => {
                    value + delta * weight
                }
                SnapshotModifier::Multiply(factor) => value * (1.0 + (factor - 1.0) * weight),
                SnapshotModifier::LerpTo(target) => value + (target - value) * weight,
                SnapshotModifier::OverrideBool(target) if weight >= 0.5 => u8::from(target) as f32,
                SnapshotModifier::OverrideEnum(target) if weight >= 0.5 => target as f32,
                SnapshotModifier::OverrideBool(_) | SnapshotModifier::OverrideEnum(_) => value,
            };
        }
    }
    value
}
fn mix_buses(
    config: &RuntimeConfig,
    mixer: &mut MixerGraph,
    scratch: &mut [f32],
    snapshots: &[Option<ActiveSnapshot>],
    frames: u32,
    output: &mut [f32],
    runtime_sample_time: u64,
    diagnostics: &ArrayQueue<Diagnostic>,
) {
    let channels = config.output_layout.channels();
    let stride = frames as usize * channels;
    for order_index in 0..mixer.process_order.len() {
        let i = mixer.process_order[order_index];
        process_bus_dsp(
            &mut mixer.buses[i].processors,
            &mut scratch[i * stride..(i + 1) * stride],
            snapshots,
            channels,
            frames,
            runtime_sample_time,
            diagnostics,
        );
        for send_index in 0..mixer.buses[i].sends.len() {
            let send = mixer.buses[i].sends[send_index];
            if send.kind == SendKind::PreFader {
                add_bus_signal(scratch, stride, i, send.target, send.gain);
            }
        }
        let gain = db_to_gain(mixer.buses[i].gain_db);
        for s in &mut scratch[i * stride..(i + 1) * stride] {
            *s *= gain
        }
        for send_index in 0..mixer.buses[i].sends.len() {
            let send = mixer.buses[i].sends[send_index];
            if send.kind == SendKind::PostFader {
                add_bus_signal(scratch, stride, i, send.target, send.gain);
            }
        }
        if let Some(parent) = mixer.buses[i].parent {
            add_bus_signal(scratch, stride, i, parent, 1.0);
        }
    }
    output.copy_from_slice(&scratch[mixer.master * stride..(mixer.master + 1) * stride])
}

fn add_bus_signal(scratch: &mut [f32], stride: usize, source: usize, target: usize, gain: f32) {
    let (source_start, target_start) = (source * stride, target * stride);
    if source_start < target_start {
        let (left, right) = scratch.split_at_mut(target_start);
        for (target, source) in right[..stride]
            .iter_mut()
            .zip(&left[source_start..source_start + stride])
        {
            *target += *source * gain;
        }
    } else if target_start < source_start {
        let (left, right) = scratch.split_at_mut(source_start);
        for (target, source) in left[target_start..target_start + stride]
            .iter_mut()
            .zip(&right[..stride])
        {
            *target += *source * gain;
        }
    }
}

fn process_bus_dsp(
    processors: &mut [RuntimeDsp],
    samples: &mut [f32],
    snapshots: &[Option<ActiveSnapshot>],
    channels: usize,
    frames: u32,
    runtime_sample_time: u64,
    diagnostics: &ArrayQueue<Diagnostic>,
) {
    for processor in processors {
        match processor {
            RuntimeDsp::Gain(gain) => {
                for sample in samples.iter_mut() {
                    *sample *= *gain;
                }
            }
            RuntimeDsp::Biquad {
                b0,
                b1,
                b2,
                a1,
                a2,
                z1,
                z2,
            } => {
                for frame in samples.chunks_exact_mut(channels) {
                    for channel in 0..channels {
                        let input = frame[channel];
                        let output = *b0 * input + z1[channel];
                        z1[channel] = *b1 * input - *a1 * output + z2[channel];
                        z2[channel] = *b2 * input - *a2 * output;
                        frame[channel] = output;
                    }
                }
            }
            RuntimeDsp::Delay {
                buffer,
                write_frame,
                delay_frames,
                feedback,
                mix,
            } => {
                for frame in samples.chunks_exact_mut(channels) {
                    let base = *write_frame * channels;
                    for channel in 0..channels {
                        let input = frame[channel];
                        let delayed = buffer[base + channel];
                        buffer[base + channel] = input + delayed * *feedback;
                        frame[channel] = input * (1.0 - *mix) + delayed * *mix;
                    }
                    *write_frame += 1;
                    if *write_frame == *delay_frames {
                        *write_frame = 0;
                    }
                }
            }
            RuntimeDsp::Compressor {
                threshold_db,
                ratio,
                attack_coefficient,
                release_coefficient,
                gain,
            } => {
                for frame in samples.chunks_exact_mut(channels) {
                    let peak = frame
                        .iter()
                        .fold(0.0_f32, |peak, value| peak.max(value.abs()));
                    let input_db = 20.0 * peak.max(1.0e-12).log10();
                    let reduction_db = if input_db > *threshold_db {
                        *threshold_db + (input_db - *threshold_db) / *ratio - input_db
                    } else {
                        0.0
                    };
                    let target = db_to_gain(reduction_db);
                    let coefficient = if target < *gain {
                        *attack_coefficient
                    } else {
                        *release_coefficient
                    };
                    *gain = target + coefficient * (*gain - target);
                    for sample in frame {
                        *sample *= *gain;
                    }
                }
            }
            RuntimeDsp::Limiter {
                ceiling_db,
                release_coefficient,
                gain,
            } => {
                for frame in samples.chunks_exact_mut(channels) {
                    let peak = frame
                        .iter()
                        .fold(0.0_f32, |peak, value| peak.max(value.abs()));
                    let input_db = 20.0 * peak.max(1.0e-12).log10();
                    let target = db_to_gain((*ceiling_db - input_db).min(0.0));
                    *gain = if target < *gain {
                        target
                    } else {
                        target + *release_coefficient * (*gain - target)
                    };
                    for sample in frame {
                        *sample *= *gain;
                    }
                }
            }
            RuntimeDsp::WasmEffect {
                resource_id,
                instance,
                input_planar,
                output_planar,
                input_events,
                output_events,
                parameters,
                fault_reported,
            } => {
                let sample_count = frames as usize * channels;
                for frame in 0..frames as usize {
                    for channel in 0..channels {
                        input_planar[channel * frames as usize + frame] =
                            samples[frame * channels + channel];
                    }
                }
                input_events.clear();
                for parameter in parameters {
                    let value = snapshot_plugin_parameter_value(
                        snapshots,
                        *resource_id,
                        parameter.parameter_id,
                        parameter.default_value,
                        0,
                    );
                    if !parameter.initialized || parameter.last_sent.to_bits() != value.to_bits() {
                        input_events.push(WasmEvent {
                            event_type: 9,
                            flags: 0,
                            sample_offset: 0,
                            note_or_target_id: u64::from(parameter.parameter_id),
                            value0: value,
                            value1: value,
                            id: parameter.parameter_id,
                        });
                        parameter.last_sent = value;
                        parameter.initialized = true;
                    }
                }
                let status = instance.process_into_with_transport(
                    frames,
                    &input_planar[..sample_count],
                    input_events,
                    WasmTransportState {
                        runtime_sample_start: runtime_sample_time,
                        ..WasmTransportState::default()
                    },
                    &mut output_planar[..sample_count],
                    output_events,
                );
                for frame in 0..frames as usize {
                    for channel in 0..channels {
                        samples[frame * channels + channel] =
                            output_planar[channel * frames as usize + frame];
                    }
                }
                if status.faulted && !*fault_reported {
                    *fault_reported = true;
                    let _ = diagnostics.push(Diagnostic {
                        severity: Severity::Error,
                        code: 0x5401,
                        classification: DiagnosticClass::Recoverable,
                        runtime_sample_time,
                        resource_id: Some(*resource_id),
                        runtime_handle: None,
                        authoring_id: None,
                        message_template_id: 0x5401,
                        numeric_context: [0; 4],
                    });
                }
            }
            RuntimeDsp::WebClapEffect {
                resource_id,
                instance,
                output_interleaved,
                input_events,
                parameters,
                fault_reported,
            } => {
                input_events.clear();
                for parameter in parameters {
                    let value = snapshot_plugin_parameter_value(
                        snapshots,
                        *resource_id,
                        parameter.parameter_id,
                        parameter.default_value,
                        0,
                    );
                    if !parameter.initialized || parameter.last_sent.to_bits() != value.to_bits() {
                        input_events.push(WebClapEvent::Parameter {
                            sample_offset: 0,
                            id: parameter.parameter_id,
                            value: f64::from(value),
                        });
                        parameter.last_sent = value;
                        parameter.initialized = true;
                    }
                }
                input_events.sort_unstable_by_key(|event| match event {
                    WebClapEvent::Parameter { id, .. } => *id,
                    _ => 0,
                });
                let processed = instance.process_into(
                    frames,
                    samples,
                    input_events,
                    &mut output_interleaved[..samples.len()],
                );
                samples.copy_from_slice(&output_interleaved[..samples.len()]);
                if !processed && !*fault_reported {
                    *fault_reported = true;
                    let _ = diagnostics.push(Diagnostic {
                        severity: Severity::Error,
                        code: 0x5401,
                        classification: DiagnosticClass::Recoverable,
                        runtime_sample_time,
                        resource_id: Some(*resource_id),
                        runtime_handle: None,
                        authoring_id: None,
                        message_template_id: 0x5401,
                        numeric_context: [0; 4],
                    });
                }
            }
        }
    }
}
fn db_to_gain(db: f32) -> f32 {
    if db <= -120.0 {
        0.0
    } else {
        10.0f32.powf(db / 20.0)
    }
}
fn round_q8(db: f32) -> i32 {
    let v = db * 256.0;
    if v >= 0.0 {
        (v + 0.5).floor() as i32
    } else {
        (v - 0.5).ceil() as i32
    }
}

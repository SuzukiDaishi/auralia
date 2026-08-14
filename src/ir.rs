use crate::{
    attenuation::AttenuationRecord,
    error::{AuraliaError, AuraliaResult},
    ids::*,
    property::{PropertySet, SnapshotModifier},
    time::TimeTick,
};
use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, BTreeSet};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[repr(u16)]
pub enum ObjectKind {
    Audio = 1,
    Playable = 2,
    Event = 3,
    Parameter = 4,
    State = 5,
    Switch = 6,
    Bus = 7,
    Category = 8,
    Snapshot = 9,
    Timeline = 10,
    Plugin = 11,
    Attenuation = 12,
    Bank = 13,
    Localization = 14,
    Presentation = 15,
    Midi = 16,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[repr(u32)]
pub enum PluginKind {
    AudioEffect = 1,
    Instrument = 2,
    AudioGenerator = 3,
    EventProcessor = 4,
    EventGenerator = 5,
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
pub enum PluginAbi {
    #[default]
    AuraliaV1,
    WebClap1,
    /// Pre-canonical WebCLAP draft used only by the supplied v0.4.4 fixtures.
    /// It exports `clap_entry` as a global instead of `clap_entry() -> i32`.
    WebClapLegacy0,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct PluginParameter {
    pub parameter_id: u32,
    pub symbol_name: String,
    pub display_name: String,
    pub value_type: ControlValueType,
    pub default: ControlValue,
    pub min: Option<ControlValue>,
    pub max: Option<ControlValue>,
    pub enum_values: Vec<String>,
    pub unit_text: String,
    pub flags: u32,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct PluginManifest {
    pub resource_id: ResourceId,
    pub name: String,
    pub module: ResourceId,
    pub kind: PluginKind,
    pub initial_latency_samples: u32,
    pub max_tail_samples: u64,
    pub parameters: Vec<PluginParameter>,
    #[serde(default)]
    pub abi: PluginAbi,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PluginModule {
    pub resource_id: ResourceId,
    pub bytes: std::sync::Arc<[u8]>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum NodeKind {
    AudioSource,
    ExternalSource,
    Random,
    Sequence,
    Layer,
    Switch,
    Blend1D,
    Timeline,
    Instrument,
    Generator,
    Reference,
    Scatter,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum BlendCurve {
    Linear,
    EqualPower,
}
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum RandomMode {
    Weighted,
    ShuffleBag,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub enum NodePayload {
    AudioSource {
        media: MediaDescriptorIndex,
        start_source_sample: u64,
        end_source_sample: Option<u64>,
        loop_start: Option<u64>,
        loop_end: Option<u64>,
    },
    ExternalSource {
        slot: ResourceId,
        missing_policy: MissingPolicy,
        timeout: TimeTick,
        fallback: NodeIndex,
    },
    Random {
        mode: RandomMode,
        children: Vec<NodeIndex>,
        weights: Vec<f32>,
        avoid_last: u32,
    },
    Sequence {
        children: Vec<NodeIndex>,
    },
    Layer {
        children: Vec<NodeIndex>,
    },
    Switch {
        control: ResourceId,
        cases: Vec<(u32, NodeIndex)>,
        default: NodeIndex,
    },
    Blend1D {
        parameter: ResourceId,
        curve: BlendCurve,
        release: TimeTick,
        points: Vec<(f32, NodeIndex)>,
    },
    Timeline {
        timeline: TimelineIndex,
    },
    Instrument {
        plugin: ResourceId,
    },
    Generator {
        plugin: ResourceId,
    },
    Reference {
        target: ResourceId,
    },
    Scatter {
        source: NodeIndex,
        max_simultaneous: u32,
    },
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum MissingPolicy {
    FailEvent,
    SkipSource,
    UseFallback,
    Wait,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Node {
    pub kind: NodeKind,
    pub flags: u16,
    pub resource_index: ResourceIndex,
    pub stable_identity: [u8; 16],
    pub property_set: PropertySetIndex,
    pub payload: NodePayload,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct EventDefinition {
    pub resource_id: ResourceId,
    pub name: String,
    pub root: NodeIndex,
    pub categories: Vec<CategoryIndex>,
    pub output_bus: BusIndex,
    pub property_set: PropertySetIndex,
    pub flags: u32,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum ControlKind {
    Parameter,
    State,
    Switch,
}
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum ControlValueType {
    F32,
    I32,
    Bool,
    Enum,
}
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub enum ControlValue {
    F32(f32),
    I32(i32),
    Bool(bool),
    Enum(u32),
}
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ControlDefinition {
    pub resource_id: ResourceId,
    pub name: String,
    pub kind: ControlKind,
    pub value_type: ControlValueType,
    pub default: ControlValue,
    pub min: Option<f32>,
    pub max: Option<f32>,
    pub enum_values: Vec<String>,
    pub flags: u32,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum LimitPolicy {
    RejectNew,
    StopOldest,
    StopQuietest,
    StopLowestPriority,
    VirtualizeVictim,
    VirtualizeNew,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct CategoryDefinition {
    pub resource_id: ResourceId,
    pub name: String,
    pub default_gain_db: f32,
    pub priority_offset: i16,
    pub limit: Option<u32>,
    pub policy: LimitPolicy,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum SendKind {
    PreFader,
    PostFader,
}
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Send {
    pub target: BusIndex,
    pub kind: SendKind,
    pub gain_db: f32,
}
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct BusDefinition {
    pub resource_id: ResourceId,
    pub name: String,
    pub parent: BusIndex,
    pub property_set: PropertySetIndex,
    pub dsp_graph: DspGraphIndex,
    pub sends: Vec<Send>,
    pub is_master: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub enum BuiltinDsp {
    Gain {
        gain_db: f32,
    },
    Biquad {
        kind: BiquadKind,
        frequency_hz: f32,
        q: f32,
        gain_db: f32,
    },
    Delay {
        samples: u32,
        feedback: f32,
        mix: f32,
    },
    Compressor {
        threshold_db: f32,
        ratio: f32,
        attack_ms: f32,
        release_ms: f32,
    },
    Limiter {
        ceiling_db: f32,
        release_ms: f32,
    },
}
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum BiquadKind {
    LowPass,
    HighPass,
    BandPass,
    Notch,
    Peak,
    LowShelf,
    HighShelf,
}
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct DspGraph {
    pub processors: Vec<DspProcessor>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub enum DspProcessor {
    Builtin(BuiltinDsp),
    Plugin(ResourceId),
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct SnapshotDefinition {
    pub resource_id: ResourceId,
    pub name: String,
    pub priority: i16,
    pub singleton: bool,
    pub modifiers: Vec<SnapshotTarget>,
}
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct SnapshotTarget {
    pub resource_id: ResourceId,
    pub property_or_parameter_id: u32,
    pub modifier: SnapshotModifier,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum BindingTargetKind {
    CoreProperty,
    PluginParameter,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum BindingInterpolation {
    Step,
    Linear,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum BindingRate {
    Block,
    SampleRamp,
}

#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub struct BindingPoint {
    pub input: f32,
    pub output: f32,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct BindingDefinition {
    pub source: ResourceId,
    pub target_resource: ResourceId,
    pub target_kind: BindingTargetKind,
    pub property_or_parameter_id: u32,
    pub interpolation: BindingInterpolation,
    pub points: Vec<BindingPoint>,
    pub rate: BindingRate,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum MediaEncoding {
    PcmF32,
    PcmS16,
    Opus,
}
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum MediaResidency {
    Resident,
    Stream,
    Prefetch,
}
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum MediaClass {
    ShortSfx,
    Dialogue,
    Music,
    Generic,
}
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct MediaDescriptor {
    pub resource_id: ResourceId,
    pub sample_rate: u32,
    pub channels: u16,
    pub decoded_frames: u64,
    pub loop_start: Option<u64>,
    pub loop_end: Option<u64>,
    pub class: MediaClass,
    pub residency: MediaResidency,
    pub prefetch: TimeTick,
    pub encoding: MediaEncoding,
    pub source_sha256: [u8; 32],
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Timeline {
    pub resource_id: ResourceId,
    pub items: Vec<TimelineItem>,
    pub tempo: Vec<TempoSegment>,
    pub flags: u32,
}
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct TempoSegment {
    pub start: TimeTick,
    pub bpm: f64,
    pub numerator: u32,
    pub denominator: u32,
}
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct TimelineItem {
    pub start: TimeTick,
    pub duration: TimeTick,
    pub track: u32,
    pub kind: TimelineItemKind,
    pub insertion_serial: u64,
}
#[derive(Debug, Clone, Serialize, Deserialize)]
pub enum TimelineItemKind {
    Play(NodeIndex),
    Marker(u32),
    Action(Action),
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub enum Action {
    Play(ResourceId),
    Stop {
        target: ResourceId,
        fade: TimeTick,
    },
    Pause(ResourceId),
    Resume(ResourceId),
    SetParameter {
        target: ResourceId,
        value: f32,
    },
    RampParameter {
        target: ResourceId,
        value: f32,
        duration: TimeTick,
    },
    SetState {
        target: ResourceId,
        value: u32,
    },
    SetSwitch {
        target: ResourceId,
        value: u32,
    },
    ApplySnapshot {
        target: ResourceId,
        weight: f32,
        fade: TimeTick,
    },
    ReleaseSnapshot {
        target: ResourceId,
        fade: TimeTick,
    },
    EmitCallback(u32),
    Trigger(u32),
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct PresentationEntry {
    pub resource_id: ResourceId,
    pub display_name: String,
    pub group_path: String,
    pub order: String,
    pub widget_hint: WidgetHint,
    pub unit_text: String,
    pub skew: WidgetSkew,
    pub tooltip: String,
    pub localized_names: BTreeMap<String, String>,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct BankPresentationMetadata {
    pub title: String,
    pub author: String,
    pub description: String,
    pub artwork: Option<ResourceId>,
    pub duration_hint: Option<TimeTick>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct LocalizationDefinition {
    pub resource_id: ResourceId,
    pub locale: String,
    pub entries: Vec<(ResourceId, ResourceId)>,
    pub fallback: Option<String>,
}
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum WidgetHint {
    Auto,
    Slider,
    Knob,
    Toggle,
    Combo,
    ReadOnly,
}
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum WidgetSkew {
    Linear,
    Log,
    Exp,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct Program {
    pub property_sets: Vec<PropertySet>,
    pub nodes: Vec<Node>,
    pub events: Vec<EventDefinition>,
    pub categories: Vec<CategoryDefinition>,
    pub buses: Vec<BusDefinition>,
    pub dsp_graphs: Vec<DspGraph>,
    pub snapshots: Vec<SnapshotDefinition>,
    pub timelines: Vec<Timeline>,
    pub media: Vec<MediaDescriptor>,
    pub attenuation: Vec<AttenuationRecord>,
    pub presentation: Vec<PresentationEntry>,
    #[serde(default)]
    pub presentation_metadata: BankPresentationMetadata,
    #[serde(default)]
    pub localization: Vec<LocalizationDefinition>,
    pub exports: BTreeMap<String, ResourceId>,
    pub default_entry: Option<ResourceId>,
    #[serde(default)]
    pub controls: Vec<ControlDefinition>,
    #[serde(default)]
    pub plugins: Vec<PluginManifest>,
    #[serde(default)]
    pub bindings: Vec<BindingDefinition>,
}

impl Program {
    pub fn validate(&self) -> AuraliaResult<()> {
        if self.property_sets.first().is_none_or(|s| !s.is_empty()) {
            return Err(AuraliaError::InvalidArgument(
                "property_sets[0] must be empty".into(),
            ));
        }
        if let Some(artwork) = self.presentation_metadata.artwork {
            if !self
                .media
                .iter()
                .any(|descriptor| descriptor.resource_id == artwork)
            {
                return Err(AuraliaError::InvalidArgument(
                    "Presentation artwork does not reference Media".into(),
                ));
            }
        }
        let one_master = self.buses.iter().filter(|b| b.is_master).count();
        if one_master != 1 {
            return Err(AuraliaError::InvalidArgument(
                "exactly one Master bus required".into(),
            ));
        }
        validate_bus_dag(&self.buses)?;
        for (index, plugin) in self.plugins.iter().enumerate() {
            validate_plugin_manifest(plugin)?;
            if self.plugins[..index]
                .iter()
                .any(|other| other.resource_id == plugin.resource_id)
            {
                return Err(AuraliaError::InvalidArgument(
                    "duplicate Plugin ResourceId".into(),
                ));
            }
        }
        for bus in &self.buses {
            if bus.dsp_graph.is_valid()
                && bus
                    .dsp_graph
                    .as_usize()
                    .is_none_or(|index| index >= self.dsp_graphs.len())
            {
                return Err(AuraliaError::InvalidArgument(format!(
                    "bus {} has invalid DSP graph",
                    bus.name
                )));
            }
        }
        for graph in &self.dsp_graphs {
            for processor in &graph.processors {
                match processor {
                    DspProcessor::Builtin(processor) => validate_builtin_dsp(processor)?,
                    DspProcessor::Plugin(plugin) => {
                        if !self.plugins.iter().any(|manifest| {
                            manifest.resource_id == *plugin
                                && manifest.kind == PluginKind::AudioEffect
                        }) {
                            return Err(AuraliaError::InvalidArgument(
                                "DSP graph references a non-AudioEffect plugin".into(),
                            ));
                        }
                    }
                }
            }
        }
        for (i, node) in self.nodes.iter().enumerate() {
            if node
                .property_set
                .as_usize()
                .is_none_or(|p| p >= self.property_sets.len())
            {
                return Err(AuraliaError::InvalidArgument(format!(
                    "node {i} invalid property set"
                )));
            }
            validate_node(node, self)?
        }
        validate_node_dag(&self.nodes)?;
        for event in &self.events {
            if event.root.as_usize().is_none_or(|i| i >= self.nodes.len()) {
                return Err(AuraliaError::InvalidArgument(format!(
                    "event {} invalid root",
                    event.name
                )));
            }
            if event
                .output_bus
                .as_usize()
                .is_none_or(|i| i >= self.buses.len())
            {
                return Err(AuraliaError::InvalidArgument(format!(
                    "event {} invalid bus",
                    event.name
                )));
            }
            if event
                .categories
                .iter()
                .any(|i| i.as_usize().is_none_or(|v| v >= self.categories.len()))
            {
                return Err(AuraliaError::InvalidArgument(format!(
                    "event {} invalid category",
                    event.name
                )));
            }
        }
        for a in &self.attenuation {
            a.validate()?
        }
        for snapshot in &self.snapshots {
            if snapshot.resource_id == ResourceId::ZERO
                || snapshot.name.is_empty()
                || snapshot.modifiers.windows(2).any(|pair| {
                    (pair[0].resource_id, pair[0].property_or_parameter_id)
                        >= (pair[1].resource_id, pair[1].property_or_parameter_id)
                })
            {
                return Err(AuraliaError::InvalidArgument(
                    "invalid SnapshotTable identity/order".into(),
                ));
            }
            for target in &snapshot.modifiers {
                let finite = match target.modifier {
                    SnapshotModifier::AddDb(value)
                    | SnapshotModifier::AddSemitone(value)
                    | SnapshotModifier::Multiply(value)
                    | SnapshotModifier::LerpTo(value) => value.is_finite(),
                    SnapshotModifier::OverrideBool(_) | SnapshotModifier::OverrideEnum(_) => true,
                };
                let valid_target = if target.property_or_parameter_id < 1024 {
                    target.property_or_parameter_id <= u16::MAX as u32
                        && self.has_resource(target.resource_id)
                        && crate::property::PropertyRegistry::core()
                            .get(crate::property::PropertyId(
                                target.property_or_parameter_id as u16,
                            ))
                            .is_some_and(|descriptor| descriptor.snapshot_allowed)
                } else {
                    self.plugins.iter().any(|plugin| {
                        plugin.resource_id == target.resource_id
                            && plugin.parameters.iter().any(|parameter| {
                                parameter.parameter_id == target.property_or_parameter_id
                            })
                    })
                };
                if !finite || !valid_target {
                    return Err(AuraliaError::InvalidArgument(
                        "invalid SnapshotTable target/modifier".into(),
                    ));
                }
            }
        }
        for localization in &self.localization {
            if localization.locale.is_empty()
                || localization
                    .entries
                    .windows(2)
                    .any(|pair| pair[0].0 >= pair[1].0)
                || localization.entries.iter().any(|(_, media)| {
                    !self
                        .media
                        .iter()
                        .any(|descriptor| descriptor.resource_id == *media)
                })
            {
                return Err(AuraliaError::InvalidArgument(
                    "invalid LocalizationTable record".into(),
                ));
            }
        }
        for control in &self.controls {
            if control.enum_values.windows(2).any(|w| w[0] == w[1])
                || control
                    .min
                    .zip(control.max)
                    .is_some_and(|(min, max)| !min.is_finite() || !max.is_finite() || min > max)
            {
                return Err(AuraliaError::InvalidArgument(format!(
                    "invalid control {}",
                    control.name
                )));
            }
        }
        let mut binding_targets = BTreeSet::new();
        for binding in &self.bindings {
            let source_valid = self.controls.iter().any(|control| {
                control.resource_id == binding.source
                    && control.kind == ControlKind::Parameter
                    && control.value_type == ControlValueType::F32
            });
            let points_valid = binding.points.len() >= 2
                && binding
                    .points
                    .iter()
                    .all(|point| point.input.is_finite() && point.output.is_finite())
                && binding
                    .points
                    .windows(2)
                    .all(|pair| pair[0].input < pair[1].input);
            let target_valid = match binding.target_kind {
                BindingTargetKind::PluginParameter => self.plugins.iter().any(|plugin| {
                    plugin.resource_id == binding.target_resource
                        && plugin.parameters.iter().any(|parameter| {
                            parameter.parameter_id == binding.property_or_parameter_id
                        })
                }),
                BindingTargetKind::CoreProperty => {
                    binding.property_or_parameter_id <= u16::MAX as u32
                        && crate::property::PropertyRegistry::core()
                            .get(crate::property::PropertyId(
                                binding.property_or_parameter_id as u16,
                            ))
                            .is_some_and(|descriptor| {
                                descriptor.binding_target_allowed
                                    && (binding.rate != BindingRate::SampleRamp
                                        || descriptor.sample_ramp_supported)
                            })
                        && self.has_resource(binding.target_resource)
                }
            };
            if !source_valid
                || !points_valid
                || !target_valid
                || !binding_targets.insert((
                    binding.target_resource,
                    binding.target_kind as u8,
                    binding.property_or_parameter_id,
                ))
            {
                return Err(AuraliaError::InvalidArgument(
                    "invalid or duplicate BindingTable record".into(),
                ));
            }
        }
        for timeline in &self.timelines {
            if timeline.tempo.iter().any(|segment| {
                !segment.bpm.is_finite()
                    || segment.bpm <= 0.0
                    || segment.numerator == 0
                    || segment.denominator == 0
                    || !segment.denominator.is_power_of_two()
            }) || timeline
                .tempo
                .windows(2)
                .any(|pair| pair[0].start.0 >= pair[1].start.0)
                || timeline.items.windows(2).any(|pair| {
                    (pair[0].start.0, pair[0].track, pair[0].insertion_serial)
                        > (pair[1].start.0, pair[1].track, pair[1].insertion_serial)
                })
            {
                return Err(AuraliaError::InvalidArgument(
                    "invalid Timeline ordering/tempo".into(),
                ));
            }
            for item in &timeline.items {
                match &item.kind {
                    TimelineItemKind::Play(node)
                        if node
                            .as_usize()
                            .is_none_or(|index| index >= self.nodes.len()) =>
                    {
                        return Err(AuraliaError::InvalidArgument(
                            "Timeline Play has invalid NodeIndex".into(),
                        ));
                    }
                    TimelineItemKind::Action(action) => validate_action(action, self)?,
                    TimelineItemKind::Play(_) | TimelineItemKind::Marker(_) => {}
                }
            }
        }
        let mut ids = BTreeSet::new();
        for id in self
            .events
            .iter()
            .map(|v| v.resource_id)
            .chain(self.categories.iter().map(|v| v.resource_id))
            .chain(self.buses.iter().map(|v| v.resource_id))
            .chain(self.media.iter().map(|v| v.resource_id))
            .chain(self.controls.iter().map(|v| v.resource_id))
            .chain(self.snapshots.iter().map(|v| v.resource_id))
            .chain(self.timelines.iter().map(|v| v.resource_id))
            .chain(self.attenuation.iter().map(|v| v.resource_id))
            .chain(self.plugins.iter().map(|v| v.resource_id))
        {
            if !ids.insert(id) {
                return Err(AuraliaError::InvalidArgument(format!(
                    "duplicate ResourceId {id}"
                )));
            }
        }
        if let Some(default) = self.default_entry {
            if !self.events.iter().any(|e| e.resource_id == default) {
                return Err(AuraliaError::InvalidArgument(
                    "default entry is not an event".into(),
                ));
            }
        }
        Ok(())
    }
    fn has_resource(&self, resource_id: ResourceId) -> bool {
        self.events
            .iter()
            .any(|value| value.resource_id == resource_id)
            || self
                .categories
                .iter()
                .any(|value| value.resource_id == resource_id)
            || self
                .buses
                .iter()
                .any(|value| value.resource_id == resource_id)
            || self
                .media
                .iter()
                .any(|value| value.resource_id == resource_id)
            || self
                .controls
                .iter()
                .any(|value| value.resource_id == resource_id)
            || self
                .snapshots
                .iter()
                .any(|value| value.resource_id == resource_id)
            || self
                .timelines
                .iter()
                .any(|value| value.resource_id == resource_id)
            || self
                .attenuation
                .iter()
                .any(|value| value.resource_id == resource_id)
            || self
                .plugins
                .iter()
                .any(|value| value.resource_id == resource_id)
            || self
                .nodes
                .iter()
                .any(|value| ResourceId(value.stable_identity) == resource_id)
    }
    pub fn event(&self, id: ResourceId) -> Option<&EventDefinition> {
        self.events.iter().find(|v| v.resource_id == id)
    }
    pub fn validate_self_playable(&self, event_id: ResourceId) -> AuraliaResult<()> {
        let event = self.event(event_id).ok_or_else(|| {
            AuraliaError::InvalidArgument("SELF_PLAYABLE entry is not an Event".into())
        })?;
        let mut visited = BTreeSet::new();
        let mut pending = vec![event.root];
        while let Some(index) = pending.pop() {
            if !visited.insert(index) {
                continue;
            }
            let node = &self.nodes[index.0 as usize];
            match &node.payload {
                NodePayload::ExternalSource { .. } => {
                    return Err(AuraliaError::InvalidArgument(
                        "SELF_PLAYABLE closure contains ExternalSource".into(),
                    ));
                }
                NodePayload::Reference { .. } => {
                    return Err(AuraliaError::InvalidArgument(
                        "SELF_PLAYABLE closure requires external Bank/plugin content".into(),
                    ));
                }
                NodePayload::Instrument { plugin } | NodePayload::Generator { plugin } => {
                    if !self
                        .plugins
                        .iter()
                        .any(|manifest| manifest.resource_id == *plugin)
                    {
                        return Err(AuraliaError::InvalidArgument(
                            "SELF_PLAYABLE closure requires an embedded plugin".into(),
                        ));
                    }
                }
                NodePayload::Random { children, .. }
                | NodePayload::Sequence { children }
                | NodePayload::Layer { children } => pending.extend(children.iter().copied()),
                NodePayload::Switch { cases, default, .. } => {
                    pending.extend(cases.iter().map(|(_, child)| *child));
                    pending.push(*default);
                }
                NodePayload::Blend1D { points, .. } => {
                    pending.extend(points.iter().map(|(_, child)| *child));
                }
                NodePayload::Scatter { source, .. } => pending.push(*source),
                NodePayload::AudioSource { .. } | NodePayload::Timeline { .. } => {}
            }
        }
        Ok(())
    }
}

fn validate_action(action: &Action, program: &Program) -> AuraliaResult<()> {
    let event_exists = |target| {
        program
            .events
            .iter()
            .any(|event| event.resource_id == target)
    };
    let control = |target, kind| {
        program
            .controls
            .iter()
            .find(|control| control.resource_id == target && control.kind == kind)
    };
    let valid = match action {
        Action::Play(target)
        | Action::Pause(target)
        | Action::Resume(target)
        | Action::Stop { target, .. } => event_exists(*target),
        Action::SetParameter { target, value } => control(*target, ControlKind::Parameter)
            .is_some_and(|control| {
                value.is_finite()
                    && control.min.is_none_or(|minimum| *value >= minimum)
                    && control.max.is_none_or(|maximum| *value <= maximum)
            }),
        Action::RampParameter {
            target,
            value,
            duration,
        } => control(*target, ControlKind::Parameter).is_some_and(|control| {
            value.is_finite()
                && duration.0 != 0
                && control.min.is_none_or(|minimum| *value >= minimum)
                && control.max.is_none_or(|maximum| *value <= maximum)
        }),
        Action::SetState { target, value } => control(*target, ControlKind::State)
            .is_some_and(|control| (*value as usize) < control.enum_values.len()),
        Action::SetSwitch { target, value } => control(*target, ControlKind::Switch)
            .is_some_and(|control| (*value as usize) < control.enum_values.len()),
        Action::ApplySnapshot { target, weight, .. } => {
            weight.is_finite()
                && (0.0..=1.0).contains(weight)
                && program
                    .snapshots
                    .iter()
                    .any(|snapshot| snapshot.resource_id == *target)
        }
        Action::ReleaseSnapshot { target, .. } => program
            .snapshots
            .iter()
            .any(|snapshot| snapshot.resource_id == *target),
        Action::EmitCallback(_) | Action::Trigger(_) => true,
    };
    if !valid {
        return Err(AuraliaError::InvalidArgument(
            "invalid Timeline Action target/value".into(),
        ));
    }
    Ok(())
}

fn validate_builtin_dsp(processor: &BuiltinDsp) -> AuraliaResult<()> {
    let valid = match processor {
        BuiltinDsp::Gain { gain_db } => gain_db.is_finite(),
        BuiltinDsp::Biquad {
            frequency_hz,
            q,
            gain_db,
            ..
        } => {
            frequency_hz.is_finite()
                && *frequency_hz > 0.0
                && q.is_finite()
                && *q > 0.0
                && gain_db.is_finite()
        }
        BuiltinDsp::Delay {
            samples,
            feedback,
            mix,
        } => {
            *samples > 0
                && feedback.is_finite()
                && feedback.abs() < 1.0
                && mix.is_finite()
                && (0.0..=1.0).contains(mix)
        }
        BuiltinDsp::Compressor {
            threshold_db,
            ratio,
            attack_ms,
            release_ms,
        } => {
            threshold_db.is_finite()
                && ratio.is_finite()
                && *ratio >= 1.0
                && attack_ms.is_finite()
                && *attack_ms >= 0.0
                && release_ms.is_finite()
                && *release_ms >= 0.0
        }
        BuiltinDsp::Limiter {
            ceiling_db,
            release_ms,
        } => ceiling_db.is_finite() && release_ms.is_finite() && *release_ms >= 0.0,
    };
    if valid {
        Ok(())
    } else {
        Err(AuraliaError::InvalidArgument(
            "invalid builtin DSP parameters".into(),
        ))
    }
}

fn validate_plugin_manifest(plugin: &PluginManifest) -> AuraliaResult<()> {
    if plugin.resource_id == ResourceId::ZERO
        || plugin.module == ResourceId::ZERO
        || plugin.name.is_empty()
        || plugin
            .parameters
            .windows(2)
            .any(|pair| pair[0].parameter_id >= pair[1].parameter_id)
    {
        return Err(AuraliaError::InvalidArgument(
            "invalid PluginManifest identity/order".into(),
        ));
    }
    for parameter in &plugin.parameters {
        if parameter.parameter_id < 1024
            || parameter.parameter_id == u32::MAX
            || parameter.symbol_name.is_empty()
            || parameter.display_name.is_empty()
            || !control_value_matches(parameter.value_type, &parameter.default)
            || parameter
                .min
                .as_ref()
                .is_some_and(|value| !control_value_matches(parameter.value_type, value))
            || parameter
                .max
                .as_ref()
                .is_some_and(|value| !control_value_matches(parameter.value_type, value))
            || (parameter.value_type == ControlValueType::Enum && parameter.enum_values.is_empty())
            || (parameter.value_type != ControlValueType::Enum && !parameter.enum_values.is_empty())
        {
            return Err(AuraliaError::InvalidArgument(
                "invalid PluginManifest parameter".into(),
            ));
        }
        let numeric = |value: &ControlValue| match value {
            ControlValue::F32(value) if value.is_finite() => Some(*value as f64),
            ControlValue::I32(value) => Some(*value as f64),
            ControlValue::Enum(value) => Some(*value as f64),
            ControlValue::Bool(value) => Some(u8::from(*value) as f64),
            _ => None,
        };
        let Some(default) = numeric(&parameter.default) else {
            return Err(AuraliaError::InvalidArgument(
                "non-finite PluginManifest parameter".into(),
            ));
        };
        let minimum = parameter.min.as_ref().and_then(numeric);
        let maximum = parameter.max.as_ref().and_then(numeric);
        if minimum.is_some_and(|minimum| default < minimum)
            || maximum.is_some_and(|maximum| default > maximum)
            || minimum
                .zip(maximum)
                .is_some_and(|(minimum, maximum)| minimum > maximum)
            || (parameter.value_type == ControlValueType::Enum
                && default as usize >= parameter.enum_values.len())
        {
            return Err(AuraliaError::InvalidArgument(
                "PluginManifest parameter range/default mismatch".into(),
            ));
        }
    }
    Ok(())
}

fn control_value_matches(value_type: ControlValueType, value: &ControlValue) -> bool {
    matches!(
        (value_type, value),
        (ControlValueType::F32, ControlValue::F32(_))
            | (ControlValueType::I32, ControlValue::I32(_))
            | (ControlValueType::Bool, ControlValue::Bool(_))
            | (ControlValueType::Enum, ControlValue::Enum(_))
    )
}

fn validate_node(node: &Node, p: &Program) -> AuraliaResult<()> {
    let kind_matches = matches!(
        (&node.kind, &node.payload),
        (NodeKind::AudioSource, NodePayload::AudioSource { .. })
            | (NodeKind::ExternalSource, NodePayload::ExternalSource { .. })
            | (NodeKind::Random, NodePayload::Random { .. })
            | (NodeKind::Sequence, NodePayload::Sequence { .. })
            | (NodeKind::Layer, NodePayload::Layer { .. })
            | (NodeKind::Switch, NodePayload::Switch { .. })
            | (NodeKind::Blend1D, NodePayload::Blend1D { .. })
            | (NodeKind::Timeline, NodePayload::Timeline { .. })
            | (NodeKind::Instrument, NodePayload::Instrument { .. })
            | (NodeKind::Generator, NodePayload::Generator { .. })
            | (NodeKind::Reference, NodePayload::Reference { .. })
            | (NodeKind::Scatter, NodePayload::Scatter { .. })
    );
    if !kind_matches {
        return Err(AuraliaError::InvalidArgument(
            "NodeKind and NodePayload disagree".into(),
        ));
    }
    let child_ok = |i: NodeIndex| i.as_usize().is_some_and(|v| v < p.nodes.len());
    match &node.payload {
        NodePayload::AudioSource { media, .. } => {
            if media.as_usize().is_none_or(|v| v >= p.media.len()) {
                return Err(AuraliaError::InvalidArgument("invalid media index".into()));
            }
        }
        NodePayload::ExternalSource {
            missing_policy: MissingPolicy::Wait,
            timeout,
            ..
        } if timeout.0 == 0 => {
            return Err(AuraliaError::InvalidArgument(
                "Wait requires finite timeout".into(),
            ));
        }
        NodePayload::ExternalSource { fallback, .. } => {
            if fallback.is_valid() && !child_ok(*fallback) {
                return Err(AuraliaError::InvalidArgument("invalid fallback".into()));
            }
        }
        NodePayload::Random {
            children, weights, ..
        } => {
            if children.is_empty()
                || children.len() != weights.len()
                || children.iter().any(|i| !child_ok(*i))
                || weights.iter().any(|v| !v.is_finite() || *v < 0.0)
            {
                return Err(AuraliaError::InvalidArgument("invalid Random".into()));
            }
        }
        NodePayload::Sequence { children } | NodePayload::Layer { children } => {
            if children.iter().any(|i| !child_ok(*i)) {
                return Err(AuraliaError::InvalidArgument("invalid child index".into()));
            }
        }
        NodePayload::Switch { cases, default, .. } => {
            if cases.iter().any(|(_, i)| !child_ok(*i)) || !child_ok(*default) {
                return Err(AuraliaError::InvalidArgument("invalid Switch".into()));
            }
        }
        NodePayload::Blend1D { points, .. } => {
            if points.is_empty()
                || points.windows(2).any(|w| w[0].0 >= w[1].0)
                || points.iter().any(|(x, i)| !x.is_finite() || !child_ok(*i))
            {
                return Err(AuraliaError::InvalidArgument("invalid Blend1D".into()));
            }
        }
        NodePayload::Timeline { timeline } => {
            if timeline.as_usize().is_none_or(|v| v >= p.timelines.len()) {
                return Err(AuraliaError::InvalidArgument("invalid Timeline".into()));
            }
        }
        NodePayload::Instrument { plugin } => {
            if !p.plugins.iter().any(|manifest| {
                manifest.resource_id == *plugin && manifest.kind == PluginKind::Instrument
            }) {
                return Err(AuraliaError::InvalidArgument(
                    "Instrument references a non-Instrument plugin".into(),
                ));
            }
        }
        NodePayload::Generator { plugin } => {
            if !p.plugins.iter().any(|manifest| {
                manifest.resource_id == *plugin
                    && matches!(
                        manifest.kind,
                        PluginKind::AudioGenerator
                            | PluginKind::EventProcessor
                            | PluginKind::EventGenerator
                    )
            }) {
                return Err(AuraliaError::InvalidArgument(
                    "Generator references an incompatible Generator plugin".into(),
                ));
            }
        }
        NodePayload::Scatter {
            source,
            max_simultaneous,
        } => {
            if !child_ok(*source) || *max_simultaneous == 0 {
                return Err(AuraliaError::InvalidArgument("invalid Scatter".into()));
            }
        }
        _ => {}
    }
    Ok(())
}

fn validate_node_dag(nodes: &[Node]) -> AuraliaResult<()> {
    fn children(payload: &NodePayload, output: &mut Vec<NodeIndex>) {
        match payload {
            NodePayload::Random { children, .. }
            | NodePayload::Sequence { children }
            | NodePayload::Layer { children } => output.extend(children.iter().copied()),
            NodePayload::Switch { cases, default, .. } => {
                output.extend(cases.iter().map(|(_, child)| *child));
                output.push(*default);
            }
            NodePayload::Blend1D { points, .. } => {
                output.extend(points.iter().map(|(_, child)| *child));
            }
            NodePayload::Scatter { source, .. } => output.push(*source),
            NodePayload::ExternalSource { fallback, .. } if fallback.is_valid() => {
                output.push(*fallback)
            }
            _ => {}
        }
    }
    fn visit(index: usize, nodes: &[Node], state: &mut [u8]) -> AuraliaResult<()> {
        if state[index] == 1 {
            return Err(AuraliaError::InvalidArgument(
                "playable node reference cycle".into(),
            ));
        }
        if state[index] == 2 {
            return Ok(());
        }
        state[index] = 1;
        let mut child_nodes = Vec::new();
        children(&nodes[index].payload, &mut child_nodes);
        for child in child_nodes {
            visit(child.0 as usize, nodes, state)?;
        }
        state[index] = 2;
        Ok(())
    }
    let mut state = vec![0; nodes.len()];
    for index in 0..nodes.len() {
        visit(index, nodes, &mut state)?;
    }
    Ok(())
}
fn validate_bus_dag(buses: &[BusDefinition]) -> AuraliaResult<()> {
    fn visit(i: usize, b: &[BusDefinition], state: &mut [u8]) -> AuraliaResult<()> {
        if state[i] == 1 {
            return Err(AuraliaError::InvalidArgument("bus/send cycle".into()));
        }
        if state[i] == 2 {
            return Ok(());
        }
        state[i] = 1;
        let bus = &b[i];
        if bus.parent.is_valid() {
            let p = bus
                .parent
                .as_usize()
                .filter(|v| *v < b.len())
                .ok_or_else(|| AuraliaError::InvalidArgument("invalid bus parent".into()))?;
            visit(p, b, state)?
        }
        for s in &bus.sends {
            let t = s
                .target
                .as_usize()
                .filter(|v| *v < b.len())
                .ok_or_else(|| AuraliaError::InvalidArgument("invalid send target".into()))?;
            visit(t, b, state)?
        }
        state[i] = 2;
        Ok(())
    }
    let mut state = vec![0; buses.len()];
    for i in 0..buses.len() {
        visit(i, buses, &mut state)?
    }
    Ok(())
}

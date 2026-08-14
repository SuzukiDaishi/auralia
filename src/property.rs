use crate::{
    error::{AuraliaError, AuraliaResult},
    ids::ResourceId,
    time::TimeTick,
};
use serde::{Deserialize, Serialize};
use std::{collections::BTreeMap, sync::OnceLock};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(transparent)]
pub struct PropertyId(pub u16);

impl PropertyId {
    pub const GAIN_DB: Self = Self(1);
    pub const PITCH_SEMITONE: Self = Self(2);
    pub const PRIORITY: Self = Self(5);
    pub const VIRTUALIZATION_THRESHOLD_DB: Self = Self(7);
    pub const OUTPUT_BUS: Self = Self(8);
    pub const SPATIAL_MODE: Self = Self(14);
    pub const ATTENUATION_RESOURCE: Self = Self(15);
    pub const DOPPLER_SCALE: Self = Self(16);
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(tag = "type", content = "value")]
pub enum PropertyValue {
    Bool(bool),
    I32(i32),
    U32(u32),
    F32(f32),
    ResourceId(ResourceId),
    ResourceIdList(Vec<ResourceId>),
    Enum(String),
    TimeTick(TimeTick),
    None,
}

impl PropertyValue {
    pub fn as_f32(&self) -> Option<f32> {
        if let Self::F32(v) = self {
            Some(*v)
        } else {
            None
        }
    }
    pub fn as_u32(&self) -> Option<u32> {
        if let Self::U32(v) = self {
            Some(*v)
        } else {
            None
        }
    }
}

pub type PropertySet = BTreeMap<PropertyId, PropertyValue>;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Deserialize)]
pub enum StaticScope {
    Project,
    Folder,
    Object,
    Profile,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Deserialize)]
pub enum CompositionRule {
    AdditiveDb,
    AdditiveSemitone,
    MultiplicativeRatio,
    PriorityInteger,
    ReplaceEnum,
    ReplaceResource,
    ReplaceList,
    CompileOnly,
}

#[derive(Debug, Clone, Deserialize)]
pub struct PropertyDescriptor {
    pub id: u16,
    pub name: String,
    pub value_type: String,
    pub unit: Option<String>,
    pub static_default: serde_json::Value,
    pub allowed_static_scopes: Vec<StaticScope>,
    pub profile_override_allowed: bool,
    pub composition_rule: CompositionRule,
    pub min: Option<f64>,
    pub max: Option<f64>,
    pub clamp: String,
    pub snapshot_allowed: bool,
    pub binding_target_allowed: bool,
    pub sample_ramp_supported: bool,
    pub live_tunable: bool,
    #[serde(default)]
    pub enum_values: Vec<String>,
}

#[derive(Debug, Deserialize)]
struct RegistryFile {
    schema: u32,
    properties: Vec<PropertyDescriptor>,
}

#[derive(Debug)]
pub struct PropertyRegistry {
    by_id: BTreeMap<PropertyId, PropertyDescriptor>,
    by_name: BTreeMap<String, PropertyId>,
}

impl PropertyRegistry {
    pub fn from_json(input: &str) -> AuraliaResult<Self> {
        let file: RegistryFile = serde_json::from_str(input)?;
        if file.schema != 1 {
            return Err(AuraliaError::UnsupportedFeature(file.schema));
        }
        let mut by_id = BTreeMap::new();
        let mut by_name = BTreeMap::new();
        for descriptor in file.properties {
            let id = PropertyId(descriptor.id);
            if by_id.contains_key(&id) || by_name.contains_key(&descriptor.name) {
                return Err(AuraliaError::InvalidArgument(
                    "duplicate property registry entry".into(),
                ));
            }
            validate_descriptor(&descriptor)?;
            by_name.insert(descriptor.name.clone(), id);
            by_id.insert(id, descriptor);
        }
        Ok(Self { by_id, by_name })
    }
    pub fn core() -> &'static Self {
        static REGISTRY: OnceLock<PropertyRegistry> = OnceLock::new();
        REGISTRY.get_or_init(|| {
            PropertyRegistry::from_json(include_str!(concat!(env!("CARGO_MANIFEST_DIR"), "/docs/Auralia_Specification_v0_4_3_Review_Integrated/Auralia_Specification_v0_4_3_Review_Integrated/schemas/core_properties_v1.json")))
                .expect("normative core property registry must remain valid")
        })
    }
    pub fn get(&self, id: PropertyId) -> Option<&PropertyDescriptor> {
        self.by_id.get(&id)
    }
    pub fn descriptors(&self) -> impl Iterator<Item = (PropertyId, &PropertyDescriptor)> {
        self.by_id.iter().map(|(id, descriptor)| (*id, descriptor))
    }
    pub fn id_by_name(&self, name: &str) -> Option<PropertyId> {
        self.by_name.get(name).copied()
    }
    pub fn iter(&self) -> impl Iterator<Item = (&PropertyId, &PropertyDescriptor)> {
        self.by_id.iter()
    }

    pub fn validate_value(
        &self,
        id: PropertyId,
        value: &PropertyValue,
    ) -> AuraliaResult<PropertyValue> {
        let d = self
            .get(id)
            .ok_or_else(|| AuraliaError::InvalidArgument(format!("unknown PropertyId {}", id.0)))?;
        let type_ok = matches!(
            (d.value_type.as_str(), value),
            ("bool", PropertyValue::Bool(_))
                | ("i32", PropertyValue::I32(_))
                | ("u32", PropertyValue::U32(_))
                | ("f32", PropertyValue::F32(_))
                | (
                    "ResourceId",
                    PropertyValue::ResourceId(_) | PropertyValue::None
                )
                | ("ResourceIdList", PropertyValue::ResourceIdList(_))
                | ("enum", PropertyValue::Enum(_))
                | ("TimeTick", PropertyValue::TimeTick(_))
        );
        if !type_ok {
            return Err(AuraliaError::InvalidArgument(format!(
                "{} expects {}",
                d.name, d.value_type
            )));
        }
        match value {
            PropertyValue::F32(v) if !v.is_finite() => Err(AuraliaError::InvalidArgument(format!(
                "{} forbids NaN/Inf",
                d.name
            ))),
            PropertyValue::F32(v) => Ok(PropertyValue::F32(clamp_f64(*v as f64, d)? as f32)),
            PropertyValue::I32(v) => Ok(PropertyValue::I32(clamp_f64(*v as f64, d)? as i32)),
            PropertyValue::U32(v) => Ok(PropertyValue::U32(clamp_f64(*v as f64, d)? as u32)),
            PropertyValue::TimeTick(v) => Ok(PropertyValue::TimeTick(TimeTick(clamp_f64(
                v.0 as f64, d,
            )?
                as u64))),
            PropertyValue::Enum(v) if !d.enum_values.iter().any(|e| e == v) => Err(
                AuraliaError::InvalidArgument(format!("invalid {} enum value {v}", d.name)),
            ),
            PropertyValue::ResourceIdList(v) => {
                let mut sorted = v.clone();
                sorted.sort();
                sorted.dedup();
                Ok(PropertyValue::ResourceIdList(sorted))
            }
            other => Ok(other.clone()),
        }
    }
}

fn validate_descriptor(d: &PropertyDescriptor) -> AuraliaResult<()> {
    if d.id == 0 {
        return Err(AuraliaError::InvalidArgument(
            "PropertyId zero is reserved".into(),
        ));
    }
    if let (Some(min), Some(max)) = (d.min, d.max) {
        if min > max {
            return Err(AuraliaError::InvalidArgument(format!(
                "{} min > max",
                d.name
            )));
        }
    }
    if d.value_type == "enum" && d.enum_values.is_empty() {
        return Err(AuraliaError::InvalidArgument(format!(
            "{} has no enum values",
            d.name
        )));
    }
    Ok(())
}

fn clamp_f64(value: f64, d: &PropertyDescriptor) -> AuraliaResult<f64> {
    if !value.is_finite() {
        return Err(AuraliaError::InvalidArgument(format!(
            "{} forbids NaN/Inf",
            d.name
        )));
    }
    if d.clamp == "Clamp" {
        Ok(value
            .max(d.min.unwrap_or(value))
            .min(d.max.unwrap_or(value)))
    } else if d.min.is_some_and(|x| value < x) || d.max.is_some_and(|x| value > x) {
        Err(AuraliaError::InvalidArgument(format!(
            "{} outside range",
            d.name
        )))
    } else {
        Ok(value)
    }
}

#[derive(Debug, Clone, Default)]
pub struct StaticPropertyLayers<'a> {
    pub project: Option<&'a PropertySet>,
    pub folders_root_to_leaf: Vec<&'a PropertySet>,
    pub object: Option<&'a PropertySet>,
    pub profile: Option<&'a PropertySet>,
}

pub fn resolve_static(
    id: PropertyId,
    layers: &StaticPropertyLayers<'_>,
    registry: &PropertyRegistry,
) -> AuraliaResult<PropertyValue> {
    let descriptor = registry
        .get(id)
        .ok_or_else(|| AuraliaError::InvalidArgument(format!("unknown PropertyId {}", id.0)))?;
    let mut value = default_value(descriptor)?;
    if let Some(v) = layers.project.and_then(|s| s.get(&id)) {
        value = registry.validate_value(id, v)?;
    }
    for folder in &layers.folders_root_to_leaf {
        if let Some(v) = folder.get(&id) {
            value = registry.validate_value(id, v)?;
        }
    }
    if let Some(v) = layers.object.and_then(|s| s.get(&id)) {
        value = registry.validate_value(id, v)?;
    }
    if descriptor.profile_override_allowed {
        if let Some(v) = layers.profile.and_then(|s| s.get(&id)) {
            value = registry.validate_value(id, v)?;
        }
    }
    Ok(value)
}

fn default_value(d: &PropertyDescriptor) -> AuraliaResult<PropertyValue> {
    if d.static_default.is_null() {
        return Ok(PropertyValue::None);
    }
    match d.value_type.as_str() {
        "bool" => d.static_default.as_bool().map(PropertyValue::Bool),
        "i32" => d
            .static_default
            .as_i64()
            .and_then(|v| i32::try_from(v).ok())
            .map(PropertyValue::I32),
        "u32" => d
            .static_default
            .as_u64()
            .and_then(|v| u32::try_from(v).ok())
            .map(PropertyValue::U32),
        "f32" => d
            .static_default
            .as_f64()
            .map(|v| PropertyValue::F32(v as f32)),
        "enum" => d
            .static_default
            .as_str()
            .map(|v| PropertyValue::Enum(v.into())),
        "TimeTick" => d
            .static_default
            .as_u64()
            .map(|v| PropertyValue::TimeTick(TimeTick(v))),
        "ResourceIdList" => Some(PropertyValue::ResourceIdList(Vec::new())),
        "ResourceId" if d.static_default.as_str() == Some("Master") => Some(PropertyValue::None),
        _ => None,
    }
    .ok_or_else(|| AuraliaError::InvalidArgument(format!("invalid default for {}", d.name)))
}

#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub enum SnapshotModifier {
    AddDb(f32),
    AddSemitone(f32),
    Multiply(f32),
    LerpTo(f32),
    OverrideBool(bool),
    OverrideEnum(u32),
}

pub fn compose_snapshot_scalar(
    mut value: f32,
    ordered: impl IntoIterator<Item = (f32, SnapshotModifier)>,
) -> f32 {
    for (weight, modifier) in ordered {
        let weight = weight.clamp(0.0, 1.0);
        value = match modifier {
            SnapshotModifier::AddDb(v) | SnapshotModifier::AddSemitone(v) => value + weight * v,
            SnapshotModifier::Multiply(v) => value * (1.0 + (v - 1.0) * weight),
            SnapshotModifier::LerpTo(v) => value + (v - value) * weight,
            SnapshotModifier::OverrideBool(v) if weight >= 0.5 => {
                if v {
                    1.0
                } else {
                    0.0
                }
            }
            SnapshotModifier::OverrideEnum(v) if weight >= 0.5 => v as f32,
            _ => value,
        };
    }
    value
}

#[derive(Debug, Clone, Copy, Default, Serialize, Deserialize)]
pub struct EffectiveBreakdown {
    pub static_base: f32,
    pub live_tuning: f32,
    pub binding: f32,
    pub instance: f32,
    pub category: f32,
    pub snapshot: f32,
    pub spatial: f32,
    pub bus: f32,
    pub effective: f32,
}

impl EffectiveBreakdown {
    pub fn additive_db(
        static_base: f32,
        live_tuning: Option<f32>,
        binding: f32,
        instance: f32,
        category: f32,
        snapshot: f32,
        spatial: f32,
        bus: f32,
    ) -> Self {
        let live_tuning = live_tuning.unwrap_or(static_base);
        let effective = live_tuning + binding + instance + category + snapshot + spatial + bus;
        Self {
            static_base,
            live_tuning,
            binding,
            instance,
            category,
            snapshot,
            spatial,
            bus,
            effective,
        }
    }
}

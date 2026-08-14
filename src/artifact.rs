use crate::{
    asd1::Value,
    bank::{Bank, BankIndex, Encoding, Manifest, ResourceType, TocEntry},
    error::{AuraliaError, AuraliaResult},
    ids::ResourceId,
    ir::{ControlValue, PluginModule, Program},
    property::{PropertyId, PropertyRegistry, PropertySet, PropertyValue},
    runtime::PcmMedia,
};
#[cfg(feature = "authoring")]
use crate::{
    bank::{BankBuilder, BankFlags},
    compiler::CompileOutput,
    project::ProjectManifest,
};
use sha2::{Digest, Sha256};
use std::{collections::BTreeMap, sync::Arc};

const PROGRAM_FORMAT: &str = "AuraliaAudioIrAsd1V1";

#[derive(Debug, Clone)]
pub struct LoadedArtifact {
    pub logical_bank_id: ResourceId,
    pub program: Program,
    pub media: Vec<PcmMedia>,
    pub plugin_modules: Vec<PluginModule>,
}

#[derive(Debug, Clone)]
pub struct LoadedBankMetadata {
    pub logical_bank_id: ResourceId,
    pub manifest: Manifest,
    pub program: Program,
    pub plugin_modules: Vec<PluginModule>,
}

pub fn deterministic_bank_id(
    project_namespace: [u8; 16],
    revision: [u8; 32],
    profile: &str,
    target: &str,
) -> ResourceId {
    let mut hash = Sha256::new();
    hash.update(b"AURALIA_BANK_V1");
    hash.update(project_namespace);
    hash.update(revision);
    hash.update(profile.as_bytes());
    hash.update([0]);
    hash.update(target.as_bytes());
    let digest = hash.finalize();
    ResourceId(digest[..16].try_into().expect("SHA-256 prefix"))
}

#[cfg(feature = "authoring")]
pub fn build_bank(
    compiled: &CompileOutput,
    project: &ProjectManifest,
    revision: [u8; 32],
    profile: &str,
    target: &str,
) -> AuraliaResult<Vec<u8>> {
    build_bank_named(
        compiled,
        project,
        revision,
        profile,
        target,
        &project.project.name,
    )
}

#[cfg(feature = "authoring")]
pub fn build_bank_named(
    compiled: &CompileOutput,
    project: &ProjectManifest,
    revision: [u8; 32],
    profile: &str,
    target: &str,
    bank_name: &str,
) -> AuraliaResult<Vec<u8>> {
    compiled.program.validate()?;
    if compiled.media.len() != compiled.program.media.len() {
        return Err(AuraliaError::InvalidArgument(
            "compiled media count mismatch".into(),
        ));
    }
    let namespace = *project.namespace()?.as_bytes();
    let bank_id = deterministic_bank_id(namespace, revision, profile, target);
    let mut exports: Vec<_> = compiled
        .program
        .exports
        .iter()
        .map(|(name, id)| (name.clone(), *id))
        .collect();
    exports.sort_by(|a, b| a.0.as_bytes().cmp(b.0.as_bytes()));
    let mut required_features = vec![1, 6];
    if compiled
        .program
        .media
        .iter()
        .any(|media| media.residency != crate::ir::MediaResidency::Resident)
    {
        required_features.push(2);
    }
    if compiled
        .program
        .media
        .iter()
        .any(|media| media.encoding == crate::ir::MediaEncoding::Opus)
    {
        required_features.push(3);
    }
    if !compiled.program.attenuation.is_empty() {
        required_features.push(5);
    }
    if !compiled.program.plugins.is_empty() {
        required_features.push(4);
    }
    if !compiled.program.localization.is_empty() {
        required_features.push(200);
    }
    if compiled
        .program
        .nodes
        .iter()
        .any(|node| node.kind == crate::ir::NodeKind::Scatter)
    {
        required_features.push(202);
    }
    required_features.sort_unstable();
    required_features.dedup();
    let manifest = Manifest {
        bank_id,
        name: bank_name.to_owned(),
        default_entry: compiled.program.default_entry,
        exports,
        required_features,
        dependencies: Vec::new(),
        build_target: target.to_owned(),
        build_profile: profile.to_owned(),
        compiler_id: format!("auralia-rust/{}", env!("CARGO_PKG_VERSION")),
        project_namespace: namespace,
        authoring_sample_rate: project.project.authoring_sample_rate,
        presentation_table: Some(tagged_id(bank_id, b"presentation")),
        reproducible_bytes: true,
        encoder_fingerprint: "pcm-f32le-v1".into(),
    };
    let mut flags = BankFlags::STANDALONE;
    if let Some(default_entry) = manifest.default_entry {
        compiled.program.validate_self_playable(default_entry)?;
        flags |= BankFlags::SELF_PLAYABLE;
    }
    let mut builder = BankBuilder::new(bank_id, BankFlags(flags));
    builder.add_manifest(&manifest)?;

    let program_payload = Value::Map(BTreeMap::from([
        (1, Value::Text(PROGRAM_FORMAT.into())),
        (2, encode_audio_ir_nodes(&compiled.program)),
        (3, json_to_asd1(serde_json::to_value(&compiled.program)?)?),
    ]))
    .encode()?;
    builder.add(
        tagged_id(bank_id, b"program"),
        ResourceType::AudioIr,
        Encoding::Raw,
        8,
        program_payload,
    )?;
    builder.add(
        tagged_id(bank_id, b"properties"),
        ResourceType::PropertyTable,
        Encoding::Raw,
        8,
        encode_property_table(&compiled.program.property_sets)?,
    )?;
    for (tag, resource_type, payload) in structured_runtime_tables(&compiled.program)? {
        builder.add(
            tagged_id(bank_id, tag),
            resource_type,
            Encoding::Raw,
            8,
            payload,
        )?;
    }

    for (descriptor, media) in compiled.program.media.iter().zip(&compiled.media) {
        media.validate()?;
        if descriptor.resource_id != media.resource_id
            || descriptor.sample_rate != media.sample_rate
            || descriptor.channels != media.channels
            || descriptor.decoded_frames != media.frame_count()
        {
            return Err(AuraliaError::InvalidArgument(format!(
                "media descriptor mismatch for {}",
                descriptor.resource_id
            )));
        }
        let (encoding, bytes) = match descriptor.encoding {
            crate::ir::MediaEncoding::PcmF32 => {
                let mut bytes = Vec::with_capacity(media.frames.len() * 4);
                for sample in media.frames.iter() {
                    bytes.extend_from_slice(&sample.to_le_bytes());
                }
                (Encoding::PcmF32, bytes)
            }
            crate::ir::MediaEncoding::PcmS16 => {
                let mut bytes = Vec::with_capacity(media.frames.len() * 2);
                for sample in media.frames.iter() {
                    let quantized =
                        (sample.clamp(-1.0, 32767.0 / 32768.0) * 32768.0).round() as i16;
                    bytes.extend_from_slice(&quantized.to_le_bytes());
                }
                (Encoding::PcmS16, bytes)
            }
            crate::ir::MediaEncoding::Opus => {
                if descriptor.sample_rate != 48_000 || !(1..=2).contains(&descriptor.channels) {
                    return Err(AuraliaError::InvalidArgument(
                        "Core Opus cook requires 48 kHz mono/stereo PCM".into(),
                    ));
                }
                (
                    Encoding::Opus,
                    ruopus::encode_ogg_opus(&media.frames, descriptor.channels as usize, 96_000),
                )
            }
        };
        builder.add(media.resource_id, ResourceType::Media, encoding, 16, bytes)?;
    }
    for stream in &compiled.midi_streams {
        builder.add(
            stream.resource_id,
            ResourceType::ImportedEventStream,
            Encoding::Raw,
            8,
            stream.source.encode_aem1()?,
        )?;
    }
    validate_plugin_modules(&compiled.program, &compiled.plugin_modules)?;
    for plugin in &compiled.program.plugins {
        let payload = Value::Map(BTreeMap::from([
            (1, Value::Text("AuraliaPluginManifestV1".into())),
            (2, json_to_asd1(serde_json::to_value(plugin)?)?),
        ]))
        .encode()?;
        builder.add(
            plugin.resource_id,
            ResourceType::PluginManifest,
            Encoding::Raw,
            8,
            payload,
        )?;
    }
    for module in &compiled.plugin_modules {
        builder.add(
            module.resource_id,
            ResourceType::WasmModule,
            Encoding::WasmBinary,
            8,
            module.bytes.to_vec(),
        )?;
    }
    builder.build()
}

pub fn load_bank(bank: &Bank) -> AuraliaResult<LoadedArtifact> {
    let program = load_program_tables(&bank.entries, bank.bank_id, |resource_id| {
        bank.payload(resource_id)
    })?;
    let mut media = Vec::with_capacity(program.media.len());
    let plugin_modules = load_plugin_payloads(&program, &bank.entries, |resource_id| {
        bank.payload(resource_id)
    })?;
    for descriptor in &program.media {
        let entry = bank
            .entries
            .iter()
            .find(|entry| {
                entry.resource_id == descriptor.resource_id
                    && entry.resource_type == ResourceType::Media
            })
            .ok_or_else(|| {
                AuraliaError::InvalidBank(format!(
                    "media resource {} missing",
                    descriptor.resource_id
                ))
            })?;
        media.push(decode_media_payload(
            descriptor,
            entry,
            bank.payload(entry.resource_id)?,
        )?);
    }
    Ok(LoadedArtifact {
        logical_bank_id: bank.bank_id,
        program,
        media,
        plugin_modules,
    })
}

/// Loads only the structured runtime metadata already fetched by a range-backed mount.
/// Media payloads are deliberately absent so mounting a Stream bank never implies a whole-file
/// read. Each supplied payload is hash-checked again at this trust boundary.
pub fn load_bank_metadata(
    index: &BankIndex,
    payloads: &BTreeMap<ResourceId, Vec<u8>>,
) -> AuraliaResult<LoadedBankMetadata> {
    let program = load_program_tables(&index.entries, index.bank_id, |resource_id| {
        let entry = index
            .entries
            .iter()
            .find(|entry| entry.resource_id == resource_id)
            .ok_or_else(|| AuraliaError::InvalidBank("payload absent from TOC".into()))?;
        let bytes = payloads
            .get(&resource_id)
            .ok_or_else(|| AuraliaError::InvalidBank("mandatory payload not fetched".into()))?;
        if bytes.len() as u64 != entry.stored_size || Sha256::digest(bytes)[..] != entry.sha256 {
            return Err(AuraliaError::InvalidBank(
                "mandatory payload size/hash mismatch".into(),
            ));
        }
        Ok(bytes.as_slice())
    })?;
    let plugin_modules = load_plugin_payloads(&program, &index.entries, |resource_id| {
        payloads
            .get(&resource_id)
            .map(Vec::as_slice)
            .ok_or_else(|| AuraliaError::InvalidBank("plugin payload absent".into()))
    })?;
    Ok(LoadedBankMetadata {
        logical_bank_id: index.bank_id,
        manifest: index.manifest.clone(),
        program,
        plugin_modules,
    })
}

fn validate_plugin_modules(program: &Program, modules: &[PluginModule]) -> AuraliaResult<()> {
    let mut ids = std::collections::BTreeSet::new();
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

fn load_plugin_payloads<'a>(
    program: &Program,
    entries: &[TocEntry],
    mut payload_for: impl FnMut(ResourceId) -> AuraliaResult<&'a [u8]>,
) -> AuraliaResult<Vec<PluginModule>> {
    for plugin in &program.plugins {
        let entry = entries
            .iter()
            .find(|entry| {
                entry.resource_id == plugin.resource_id
                    && entry.resource_type == ResourceType::PluginManifest
            })
            .ok_or_else(|| AuraliaError::InvalidBank("PluginManifest resource missing".into()))?;
        if entry.encoding != Encoding::Raw {
            return Err(AuraliaError::InvalidBank(
                "PluginManifest must use Raw encoding".into(),
            ));
        }
        let value = Value::decode(payload_for(entry.resource_id)?)?;
        let map = value.as_map()?;
        if map.get(&1).and_then(|value| value.as_text().ok()) != Some("AuraliaPluginManifestV1")
            || map.get(&2) != Some(&json_to_asd1(serde_json::to_value(plugin)?)?)
        {
            return Err(AuraliaError::InvalidBank(
                "PluginManifest is non-canonical or disagrees with AudioIR".into(),
            ));
        }
    }
    let mut modules = Vec::new();
    let mut module_ids = std::collections::BTreeSet::new();
    for plugin in &program.plugins {
        if !module_ids.insert(plugin.module) {
            continue;
        }
        let entry = entries
            .iter()
            .find(|entry| {
                entry.resource_id == plugin.module
                    && entry.resource_type == ResourceType::WasmModule
            })
            .ok_or_else(|| AuraliaError::InvalidBank("WasmModule resource missing".into()))?;
        if entry.encoding != Encoding::WasmBinary {
            return Err(AuraliaError::InvalidBank(
                "WasmModule must use WasmBinary encoding".into(),
            ));
        }
        let bytes = payload_for(entry.resource_id)?;
        if bytes.is_empty() {
            return Err(AuraliaError::InvalidBank("empty WasmModule".into()));
        }
        modules.push(PluginModule {
            resource_id: plugin.module,
            bytes: Arc::from(bytes),
        });
    }
    validate_plugin_modules(program, &modules).map_err(|error| match error {
        AuraliaError::InvalidArgument(message) => AuraliaError::InvalidBank(message),
        other => other,
    })?;
    Ok(modules)
}

fn load_program_tables<'a>(
    entries: &[TocEntry],
    bank_id: ResourceId,
    mut payload_for: impl FnMut(ResourceId) -> AuraliaResult<&'a [u8]>,
) -> AuraliaResult<Program> {
    let program_entry = entries
        .iter()
        .find(|entry| entry.resource_type == ResourceType::AudioIr)
        .ok_or_else(|| AuraliaError::InvalidBank("AudioIr resource missing".into()))?;
    let payload = Value::decode(payload_for(program_entry.resource_id)?)?;
    let map = payload.as_map()?;
    if map
        .get(&1)
        .ok_or_else(|| AuraliaError::InvalidStructuredData("program format missing".into()))?
        .as_text()?
        != PROGRAM_FORMAT
    {
        return Err(AuraliaError::InvalidStructuredData(
            "unsupported program archive format".into(),
        ));
    }
    let encoded_nodes = map
        .get(&2)
        .ok_or_else(|| AuraliaError::InvalidStructuredData("AudioIR nodes missing".into()))?;
    let supplemental = map.get(&3).ok_or_else(|| {
        AuraliaError::InvalidStructuredData("AudioIR supplemental tables missing".into())
    })?;
    let program: Program = serde_json::from_value(asd1_to_json(supplemental)?)?;
    if encoded_nodes != &encode_audio_ir_nodes(&program) {
        return Err(AuraliaError::InvalidBank(
            "canonical AudioIR nodes disagree with supplemental tables".into(),
        ));
    }
    program.validate()?;
    let property_entry = entries
        .iter()
        .find(|entry| entry.resource_type == ResourceType::PropertyTable)
        .ok_or_else(|| AuraliaError::InvalidBank("PropertyTable resource missing".into()))?;
    let property_sets = decode_property_table(payload_for(property_entry.resource_id)?)?;
    if property_sets != program.property_sets {
        return Err(AuraliaError::InvalidBank(
            "PropertyTable and AudioIR property sets disagree".into(),
        ));
    }
    for (tag, resource_type, expected) in structured_runtime_tables(&program)? {
        let entry = entries
            .iter()
            .find(|entry| entry.resource_type == resource_type)
            .ok_or_else(|| {
                AuraliaError::InvalidBank(format!("{resource_type:?} resource missing"))
            })?;
        let actual = payload_for(entry.resource_id)?;
        Value::decode(actual)?;
        if actual != expected {
            return Err(AuraliaError::InvalidBank(format!(
                "{resource_type:?} is non-canonical or disagrees with AudioIR"
            )));
        }
        let expected_id = tagged_id(bank_id, tag);
        if entry.resource_id != expected_id {
            return Err(AuraliaError::InvalidBank(format!(
                "{resource_type:?} has unexpected ResourceId"
            )));
        }
    }
    Ok(program)
}

pub fn decode_media_payload(
    descriptor: &crate::ir::MediaDescriptor,
    entry: &TocEntry,
    bytes: &[u8],
) -> AuraliaResult<PcmMedia> {
    let bytes_per_sample = match entry.encoding {
        Encoding::PcmF32 => Some(4_u64),
        Encoding::PcmS16 => Some(2_u64),
        Encoding::Opus => None,
        _ => {
            return Err(AuraliaError::InvalidBank(
                "Media resource uses a non-audio encoding".into(),
            ));
        }
    };
    let descriptor_encoding = match descriptor.encoding {
        crate::ir::MediaEncoding::PcmF32 => Encoding::PcmF32,
        crate::ir::MediaEncoding::PcmS16 => Encoding::PcmS16,
        crate::ir::MediaEncoding::Opus => Encoding::Opus,
    };
    if entry.encoding != descriptor_encoding {
        return Err(AuraliaError::InvalidBank(
            "MediaDescriptor encoding disagrees with payload".into(),
        ));
    }
    let expected_samples = descriptor
        .decoded_frames
        .checked_mul(descriptor.channels as u64)
        .ok_or_else(|| AuraliaError::InvalidBank("media size overflow".into()))?;
    if bytes_per_sample.is_some_and(|sample_size| {
        expected_samples
            .checked_mul(sample_size)
            .is_none_or(|expected_bytes| bytes.len() as u64 != expected_bytes)
            || bytes.len() % sample_size as usize != 0
    }) {
        return Err(AuraliaError::InvalidBank(format!(
            "media size mismatch for {}",
            descriptor.resource_id
        )));
    }
    let samples: Vec<f32> = match entry.encoding {
        Encoding::PcmF32 => bytes
            .chunks_exact(4)
            .map(|chunk| f32::from_le_bytes(chunk.try_into().expect("chunk")))
            .collect(),
        Encoding::PcmS16 => bytes
            .chunks_exact(2)
            .map(|chunk| i16::from_le_bytes(chunk.try_into().expect("chunk")) as f32 / 32768.0)
            .collect(),
        Encoding::Opus => {
            let (mut samples, head) = ruopus::decode_ogg_opus(bytes).map_err(|error| {
                AuraliaError::InvalidBank(format!("invalid Ogg Opus payload: {error}"))
            })?;
            if descriptor.sample_rate != 48_000
                || u16::from(head.channel_count) != descriptor.channels
                || (samples.len() as u64) < expected_samples
            {
                return Err(AuraliaError::InvalidBank(
                    "decoded Opus format/length disagrees with MediaDescriptor".into(),
                ));
            }
            // The convenience encoder zero-pads its final Opus packet. The bank's
            // decoded_frames value is the authoritative end-trim point.
            samples.truncate(expected_samples as usize);
            samples
        }
        _ => unreachable!("checked above"),
    };
    if samples.iter().any(|sample| !sample.is_finite()) {
        return Err(AuraliaError::InvalidBank("PCM contains NaN/Inf".into()));
    }
    Ok(PcmMedia {
        resource_id: descriptor.resource_id,
        sample_rate: descriptor.sample_rate,
        channels: descriptor.channels,
        frames: Arc::from(samples),
    })
}

fn encode_audio_ir_nodes(program: &Program) -> Value {
    use crate::ir::NodePayload;
    let optional_u64 = |value: Option<u64>| value.map(Value::U64).unwrap_or(Value::Null);
    Value::Array(
        program
            .nodes
            .iter()
            .map(|node| {
                let payload = match &node.payload {
                    NodePayload::AudioSource {
                        media,
                        start_source_sample,
                        end_source_sample,
                        loop_start,
                        loop_end,
                    } => Value::Array(vec![
                        Value::U64(media.0 as u64),
                        Value::U64(*start_source_sample),
                        optional_u64(*end_source_sample),
                        optional_u64(*loop_start),
                        optional_u64(*loop_end),
                    ]),
                    NodePayload::ExternalSource {
                        slot,
                        missing_policy,
                        timeout,
                        fallback,
                    } => Value::Array(vec![
                        Value::Bytes(slot.0.to_vec()),
                        Value::U64(*missing_policy as u64),
                        Value::U64(timeout.0),
                        Value::U64(fallback.0 as u64),
                    ]),
                    NodePayload::Random {
                        mode,
                        children,
                        weights,
                        avoid_last,
                    } => Value::Array(vec![
                        Value::U64(*mode as u64),
                        Value::Array(
                            children
                                .iter()
                                .map(|child| Value::U64(child.0 as u64))
                                .collect(),
                        ),
                        Value::Array(weights.iter().copied().map(Value::F32).collect()),
                        Value::U64(*avoid_last as u64),
                    ]),
                    NodePayload::Sequence { children } | NodePayload::Layer { children } => {
                        Value::Array(
                            children
                                .iter()
                                .map(|child| Value::U64(child.0 as u64))
                                .collect(),
                        )
                    }
                    NodePayload::Switch {
                        control,
                        cases,
                        default,
                    } => Value::Array(vec![
                        Value::Bytes(control.0.to_vec()),
                        Value::Array(
                            cases
                                .iter()
                                .map(|(value, child)| {
                                    Value::Array(vec![
                                        Value::U64(*value as u64),
                                        Value::U64(child.0 as u64),
                                    ])
                                })
                                .collect(),
                        ),
                        Value::U64(default.0 as u64),
                    ]),
                    NodePayload::Blend1D {
                        parameter,
                        curve,
                        release,
                        points,
                    } => Value::Array(vec![
                        Value::Bytes(parameter.0.to_vec()),
                        Value::U64(*curve as u64),
                        Value::U64(release.0),
                        Value::Array(
                            points
                                .iter()
                                .map(|(position, child)| {
                                    Value::Array(vec![
                                        Value::F32(*position),
                                        Value::U64(child.0 as u64),
                                    ])
                                })
                                .collect(),
                        ),
                    ]),
                    NodePayload::Timeline { timeline } => {
                        Value::Array(vec![Value::U64(timeline.0 as u64)])
                    }
                    NodePayload::Instrument { plugin } | NodePayload::Generator { plugin } => {
                        Value::Array(vec![Value::Bytes(plugin.0.to_vec())])
                    }
                    NodePayload::Reference { target } => {
                        Value::Array(vec![Value::Bytes(target.0.to_vec())])
                    }
                    NodePayload::Scatter {
                        source,
                        max_simultaneous,
                    } => Value::Array(vec![
                        Value::U64(source.0 as u64),
                        Value::U64(*max_simultaneous as u64),
                    ]),
                };
                Value::Map(BTreeMap::from([
                    (1, Value::U64(node.kind as u64)),
                    (2, Value::U64(node.flags as u64)),
                    (3, Value::U64(node.resource_index.0 as u64)),
                    (4, Value::Bytes(node.stable_identity.to_vec())),
                    (5, Value::U64(node.property_set.0 as u64)),
                    (6, payload),
                ]))
            })
            .collect(),
    )
}

// Supplemental records use a deterministic, typed JSON data model carried entirely in ASD1.
// Object member names are stored as a UTF-8-byte-sorted array because ASD1 maps permit only
// unsigned integer keys. This keeps forward-compatible serde fields without embedding JSON bytes.
fn json_to_asd1(value: serde_json::Value) -> AuraliaResult<Value> {
    use serde_json::Value as Json;
    let tagged = |tag, payload| Value::Map(BTreeMap::from([(1, Value::U64(tag)), (2, payload)]));
    Ok(match value {
        Json::Null => tagged(0, Value::Null),
        Json::Bool(value) => tagged(1, Value::Bool(value)),
        Json::Number(value) if value.is_u64() => tagged(2, Value::U64(value.as_u64().unwrap())),
        Json::Number(value) if value.is_i64() => tagged(3, Value::I64(value.as_i64().unwrap())),
        Json::Number(value) => {
            let value = value
                .as_f64()
                .ok_or_else(|| AuraliaError::InvalidStructuredData("invalid number".into()))?
                as f32;
            if !value.is_finite() {
                return Err(AuraliaError::InvalidStructuredData(
                    "non-finite supplemental float".into(),
                ));
            }
            tagged(4, Value::F32(value))
        }
        Json::String(value) => tagged(5, Value::Text(value)),
        Json::Array(values) => tagged(
            6,
            Value::Array(
                values
                    .into_iter()
                    .map(json_to_asd1)
                    .collect::<AuraliaResult<Vec<_>>>()?,
            ),
        ),
        Json::Object(values) => {
            let mut values = values.into_iter().collect::<Vec<_>>();
            values.sort_by(|left, right| left.0.as_bytes().cmp(right.0.as_bytes()));
            tagged(
                7,
                Value::Array(
                    values
                        .into_iter()
                        .map(|(key, value)| {
                            Ok(Value::Array(vec![Value::Text(key), json_to_asd1(value)?]))
                        })
                        .collect::<AuraliaResult<Vec<_>>>()?,
                ),
            )
        }
    })
}

fn asd1_to_json(value: &Value) -> AuraliaResult<serde_json::Value> {
    use serde_json::{Map, Number, Value as Json};
    let map = value.as_map()?;
    let tag = map
        .get(&1)
        .ok_or_else(|| AuraliaError::InvalidStructuredData("supplemental tag missing".into()))?
        .as_u64()?;
    let payload = map.get(&2).ok_or_else(|| {
        AuraliaError::InvalidStructuredData("supplemental payload missing".into())
    })?;
    Ok(match tag {
        0 if matches!(payload, Value::Null) => Json::Null,
        1 => match payload {
            Value::Bool(value) => Json::Bool(*value),
            _ => return Err(AuraliaError::InvalidStructuredData("expected bool".into())),
        },
        2 => Json::Number(Number::from(payload.as_u64()?)),
        3 => {
            let value = match payload {
                Value::I64(value) => *value,
                Value::U64(value) => i64::try_from(*value).map_err(|_| {
                    AuraliaError::InvalidStructuredData("signed integer overflow".into())
                })?,
                _ => {
                    return Err(AuraliaError::InvalidStructuredData(
                        "expected signed integer".into(),
                    ));
                }
            };
            Json::Number(Number::from(value))
        }
        4 => match payload {
            Value::F32(value) => {
                Json::Number(Number::from_f64(f64::from(*value)).ok_or_else(|| {
                    AuraliaError::InvalidStructuredData("invalid supplemental float".into())
                })?)
            }
            _ => return Err(AuraliaError::InvalidStructuredData("expected f32".into())),
        },
        5 => Json::String(payload.as_text()?.to_owned()),
        6 => Json::Array(
            payload
                .as_array()?
                .iter()
                .map(asd1_to_json)
                .collect::<AuraliaResult<Vec<_>>>()?,
        ),
        7 => {
            let mut output = Map::new();
            let mut previous: Option<&[u8]> = None;
            for pair in payload.as_array()? {
                let pair = pair.as_array()?;
                if pair.len() != 2 {
                    return Err(AuraliaError::InvalidStructuredData(
                        "supplemental object member must have two items".into(),
                    ));
                }
                let key = pair[0].as_text()?;
                if previous.is_some_and(|candidate| candidate >= key.as_bytes()) {
                    return Err(AuraliaError::InvalidStructuredData(
                        "supplemental object keys are not strictly sorted".into(),
                    ));
                }
                previous = Some(key.as_bytes());
                output.insert(key.to_owned(), asd1_to_json(&pair[1])?);
            }
            Json::Object(output)
        }
        _ => {
            return Err(AuraliaError::InvalidStructuredData(
                "unknown supplemental value tag".into(),
            ));
        }
    })
}

fn structured_runtime_tables(
    program: &Program,
) -> AuraliaResult<Vec<(&'static [u8], ResourceType, Vec<u8>)>> {
    let rid = |id: ResourceId| Value::Bytes(id.0.to_vec());
    let option_u64 = |value: Option<u64>| value.map(Value::U64).unwrap_or(Value::Null);
    let events = Value::Map(BTreeMap::from([(
        1,
        Value::Array(
            program
                .events
                .iter()
                .map(|event| {
                    Value::Map(BTreeMap::from([
                        (1, rid(event.resource_id)),
                        (2, Value::U64(event.root.0 as u64)),
                        (
                            3,
                            Value::Array(
                                event
                                    .categories
                                    .iter()
                                    .map(|category| Value::U64(category.0 as u64))
                                    .collect(),
                            ),
                        ),
                        (4, Value::U64(event.output_bus.0 as u64)),
                        (5, Value::U64(event.property_set.0 as u64)),
                        (6, Value::U64(event.flags as u64)),
                    ]))
                })
                .collect(),
        ),
    )]))
    .encode()?;

    let controls = Value::Map(BTreeMap::from([(
        1,
        Value::Array(
            program
                .controls
                .iter()
                .map(|control| {
                    let default = match control.default {
                        ControlValue::F32(value) => Value::F32(value),
                        ControlValue::I32(value) => Value::I64(value as i64),
                        ControlValue::Bool(value) => Value::Bool(value),
                        ControlValue::Enum(value) => Value::U64(value as u64),
                    };
                    Value::Map(BTreeMap::from([
                        (1, rid(control.resource_id)),
                        (2, Value::U64(control.kind as u64)),
                        (3, Value::U64(control.value_type as u64)),
                        (4, default),
                        (5, control.min.map(Value::F32).unwrap_or(Value::Null)),
                        (6, control.max.map(Value::F32).unwrap_or(Value::Null)),
                        (
                            7,
                            Value::Array(
                                control
                                    .enum_values
                                    .iter()
                                    .cloned()
                                    .map(Value::Text)
                                    .collect(),
                            ),
                        ),
                        (8, Value::U64(control.flags as u64)),
                    ]))
                })
                .collect(),
        ),
    )]))
    .encode()?;

    let categories = Value::Map(BTreeMap::from([(
        1,
        Value::Array(
            program
                .categories
                .iter()
                .map(|category| {
                    Value::Map(BTreeMap::from([
                        (1, rid(category.resource_id)),
                        (2, Value::F32(category.default_gain_db)),
                        (3, Value::I64(category.priority_offset as i64)),
                        (
                            4,
                            category
                                .limit
                                .map(|value| Value::U64(value as u64))
                                .unwrap_or(Value::Null),
                        ),
                        (5, Value::U64(category.policy as u64)),
                    ]))
                })
                .collect(),
        ),
    )]))
    .encode()?;

    let mixer = Value::Map(BTreeMap::from([(
        1,
        Value::Array(
            program
                .buses
                .iter()
                .map(|bus| {
                    Value::Map(BTreeMap::from([
                        (1, rid(bus.resource_id)),
                        (2, Value::U64(bus.parent.0 as u64)),
                        (3, Value::U64(bus.property_set.0 as u64)),
                        (4, Value::U64(bus.dsp_graph.0 as u64)),
                        (
                            5,
                            Value::Array(
                                bus.sends
                                    .iter()
                                    .map(|send| {
                                        Value::Array(vec![
                                            Value::U64(send.target.0 as u64),
                                            Value::U64(send.kind as u64),
                                            Value::F32(send.gain_db),
                                        ])
                                    })
                                    .collect(),
                            ),
                        ),
                        (6, Value::Bool(bus.is_master)),
                    ]))
                })
                .collect(),
        ),
    )]))
    .encode()?;

    let media = Value::Map(BTreeMap::from([(
        1,
        Value::Array(
            program
                .media
                .iter()
                .map(|media| {
                    Value::Map(BTreeMap::from([
                        (1, rid(media.resource_id)),
                        (2, Value::U64(media.sample_rate as u64)),
                        (3, Value::U64(media.channels as u64)),
                        (4, Value::U64(media.decoded_frames)),
                        (5, option_u64(media.loop_start)),
                        (6, option_u64(media.loop_end)),
                        (7, Value::U64(media.class as u64)),
                        (8, Value::U64(media.residency as u64)),
                        (9, Value::U64(media.prefetch.0)),
                        (10, Value::U64(media.encoding as u64)),
                        (11, Value::Bytes(media.source_sha256.to_vec())),
                    ]))
                })
                .collect(),
        ),
    )]))
    .encode()?;

    let dsp_graphs = Value::Map(BTreeMap::from([(
        1,
        json_to_asd1(serde_json::to_value(&program.dsp_graphs)?)?,
    )]))
    .encode()?;
    let snapshots = Value::Map(BTreeMap::from([(
        1,
        json_to_asd1(serde_json::to_value(&program.snapshots)?)?,
    )]))
    .encode()?;
    let timelines = Value::Map(BTreeMap::from([(
        1,
        json_to_asd1(serde_json::to_value(&program.timelines)?)?,
    )]))
    .encode()?;
    let attenuation = Value::Map(BTreeMap::from([(
        1,
        json_to_asd1(serde_json::to_value(&program.attenuation)?)?,
    )]))
    .encode()?;
    let presentation = Value::Map(BTreeMap::from([
        (
            1,
            json_to_asd1(serde_json::to_value(&program.presentation)?)?,
        ),
        (
            2,
            json_to_asd1(serde_json::to_value(&program.presentation_metadata)?)?,
        ),
    ]))
    .encode()?;
    let bindings = Value::Map(BTreeMap::from([(
        1,
        json_to_asd1(serde_json::to_value(&program.bindings)?)?,
    )]))
    .encode()?;
    let localization = Value::Map(BTreeMap::from([(
        1,
        json_to_asd1(serde_json::to_value(&program.localization)?)?,
    )]))
    .encode()?;

    Ok(vec![
        (b"events", ResourceType::EventTable, events),
        (b"controls", ResourceType::ParameterTable, controls),
        (b"categories", ResourceType::CategoryTable, categories),
        (b"mixer", ResourceType::MixerTable, mixer),
        (
            b"media-descriptors",
            ResourceType::MediaDescriptorTable,
            media,
        ),
        (b"dsp-graphs", ResourceType::DspGraphTable, dsp_graphs),
        (b"snapshots", ResourceType::SnapshotTable, snapshots),
        (b"timelines", ResourceType::TimelineTable, timelines),
        (b"attenuation", ResourceType::AttenuationTable, attenuation),
        (b"bindings", ResourceType::BindingTable, bindings),
        (
            b"presentation",
            ResourceType::PresentationTable,
            presentation,
        ),
        (
            b"localization",
            ResourceType::LocalizationTable,
            localization,
        ),
    ])
}

#[cfg(feature = "authoring")]
fn encode_property_table(property_sets: &[PropertySet]) -> AuraliaResult<Vec<u8>> {
    if property_sets.first().is_none_or(|set| !set.is_empty()) {
        return Err(AuraliaError::InvalidArgument(
            "property_sets[0] must be empty".into(),
        ));
    }
    let registry = PropertyRegistry::core();
    let sets = property_sets
        .iter()
        .map(|set| {
            let values = set
                .iter()
                .map(|(id, value)| {
                    let value = registry.validate_value(*id, value)?;
                    Ok(Value::Array(vec![
                        Value::U64(id.0 as u64),
                        encode_property_value(*id, &value)?,
                    ]))
                })
                .collect::<AuraliaResult<Vec<_>>>()?;
            Ok(Value::Array(values))
        })
        .collect::<AuraliaResult<Vec<_>>>()?;
    Value::Map(BTreeMap::from([(1, Value::Array(sets))])).encode()
}

#[cfg(feature = "authoring")]
fn encode_property_value(id: PropertyId, value: &PropertyValue) -> AuraliaResult<Value> {
    Ok(match value {
        PropertyValue::Bool(value) => Value::Bool(*value),
        PropertyValue::I32(value) => Value::I64(*value as i64),
        PropertyValue::U32(value) => Value::U64(*value as u64),
        PropertyValue::F32(value) => Value::F32(*value),
        PropertyValue::ResourceId(value) => Value::Bytes(value.0.to_vec()),
        PropertyValue::ResourceIdList(values) => {
            let mut values = values.clone();
            values.sort();
            values.dedup();
            Value::Array(
                values
                    .into_iter()
                    .map(|value| Value::Bytes(value.0.to_vec()))
                    .collect(),
            )
        }
        PropertyValue::Enum(value) => {
            let descriptor = PropertyRegistry::core()
                .get(id)
                .ok_or_else(|| AuraliaError::InvalidArgument("unknown PropertyId".into()))?;
            let ordinal = descriptor
                .enum_values
                .iter()
                .position(|candidate| candidate == value)
                .ok_or_else(|| AuraliaError::InvalidArgument("invalid enum property".into()))?;
            Value::U64(ordinal as u64)
        }
        PropertyValue::TimeTick(value) => Value::U64(value.0),
        PropertyValue::None => Value::Null,
    })
}

fn decode_property_table(bytes: &[u8]) -> AuraliaResult<Vec<PropertySet>> {
    let value = Value::decode(bytes)?;
    let sets = value
        .as_map()?
        .get(&1)
        .ok_or_else(|| AuraliaError::InvalidStructuredData("property_sets missing".into()))?
        .as_array()?;
    let registry = PropertyRegistry::core();
    let mut output = Vec::with_capacity(sets.len());
    for encoded_set in sets {
        let mut set = PropertySet::new();
        let mut previous = None;
        for encoded_property in encoded_set.as_array()? {
            let pair = encoded_property.as_array()?;
            if pair.len() != 2 {
                return Err(AuraliaError::InvalidStructuredData(
                    "PropertySet item must be [id,value]".into(),
                ));
            }
            let raw_id = u16::try_from(pair[0].as_u64()?)
                .map_err(|_| AuraliaError::InvalidStructuredData("PropertyId overflow".into()))?;
            if previous.is_some_and(|value| raw_id <= value) {
                return Err(AuraliaError::InvalidStructuredData(
                    "PropertySet is not strictly sorted".into(),
                ));
            }
            previous = Some(raw_id);
            let id = PropertyId(raw_id);
            let descriptor = registry.get(id).ok_or_else(|| {
                AuraliaError::InvalidStructuredData(format!("unknown PropertyId {raw_id}"))
            })?;
            let value = decode_property_value(&pair[1], descriptor)?;
            set.insert(id, registry.validate_value(id, &value)?);
        }
        output.push(set);
    }
    if output.first().is_none_or(|set| !set.is_empty()) {
        return Err(AuraliaError::InvalidStructuredData(
            "property_sets[0] must be empty".into(),
        ));
    }
    Ok(output)
}

fn decode_property_value(
    value: &Value,
    descriptor: &crate::property::PropertyDescriptor,
) -> AuraliaResult<PropertyValue> {
    let invalid = || AuraliaError::InvalidStructuredData("property typed value mismatch".into());
    Ok(match descriptor.value_type.as_str() {
        "bool" => match value {
            Value::Bool(value) => PropertyValue::Bool(*value),
            _ => return Err(invalid()),
        },
        "i32" => match value {
            Value::I64(value) => PropertyValue::I32(i32::try_from(*value).map_err(|_| invalid())?),
            Value::U64(value) => PropertyValue::I32(i32::try_from(*value).map_err(|_| invalid())?),
            _ => return Err(invalid()),
        },
        "u32" => PropertyValue::U32(u32::try_from(value.as_u64()?).map_err(|_| invalid())?),
        "f32" => match value {
            Value::F32(value) => PropertyValue::F32(*value),
            _ => return Err(invalid()),
        },
        "ResourceId" => match value {
            Value::Null => PropertyValue::None,
            _ => PropertyValue::ResourceId(ResourceId(value.as_bytes16()?)),
        },
        "ResourceIdList" => PropertyValue::ResourceIdList(
            value
                .as_array()?
                .iter()
                .map(|value| value.as_bytes16().map(ResourceId))
                .collect::<AuraliaResult<Vec<_>>>()?,
        ),
        "enum" => {
            let ordinal = usize::try_from(value.as_u64()?).map_err(|_| invalid())?;
            PropertyValue::Enum(
                descriptor
                    .enum_values
                    .get(ordinal)
                    .cloned()
                    .ok_or_else(invalid)?,
            )
        }
        "TimeTick" => PropertyValue::TimeTick(crate::time::TimeTick(value.as_u64()?)),
        _ => return Err(invalid()),
    })
}

fn tagged_id(bank_id: ResourceId, tag: &[u8]) -> ResourceId {
    let mut hash = Sha256::new();
    hash.update(b"AURALIA_BANK_RESOURCE_V1");
    hash.update(bank_id.0);
    hash.update(tag);
    let digest = hash.finalize();
    ResourceId(digest[..16].try_into().expect("SHA-256 prefix"))
}

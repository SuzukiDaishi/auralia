//! Shared project compiler/linker entry points used by the CLI and Editor.

use crate::{
    artifact::build_bank_named,
    bank::{Bank, ResourceType, core_supported_features},
    compiler::{CompileOutput, compile_project},
    error::{AuraliaError, AuraliaResult},
    ids::{MediaDescriptorIndex, NodeIndex, TimelineIndex},
    ir::{Action, NodePayload, TimelineItemKind},
    project::{ProjectManifest, project_revision},
    syntax::LosslessCst,
};
use serde::Serialize;
use sha2::{Digest, Sha256};
use std::{
    collections::{BTreeMap, BTreeSet, VecDeque},
    fs,
    path::{Path, PathBuf},
    sync::Arc,
};

#[derive(Debug)]
pub struct CheckedProject {
    pub root: PathBuf,
    pub manifest: ProjectManifest,
    pub compiled: CompileOutput,
}

#[derive(Debug, Clone)]
pub struct BuildResult {
    pub bank_name: String,
    pub profile: String,
    pub bank_path: PathBuf,
    pub size_report_path: PathBuf,
    pub bank_size: usize,
    pub resource_count: usize,
    pub previous_artifact_sha256: Option<String>,
    pub previous_resource_ids: Vec<String>,
}

#[derive(Serialize)]
struct SizeResource {
    resource_id: String,
    resource_type: String,
    encoding: String,
    stored_size: u64,
    decoded_size: u64,
    resident_estimate: u64,
    initial_fetch: bool,
    dependency_reason: &'static str,
}

pub fn check_project(start: &Path) -> AuraliaResult<CheckedProject> {
    let (root, manifest) = ProjectManifest::discover(start)?;
    ProjectManifest::load_cargo_manifest(&root)?;
    let compiled = compile_project(&root, &manifest)?;
    Ok(CheckedProject {
        root,
        manifest,
        compiled,
    })
}

/// Compile, link, atomically publish and re-open a Bank.
pub fn build_project(
    start: &Path,
    profile: Option<&str>,
    target: Option<&str>,
    output: Option<&Path>,
) -> AuraliaResult<BuildResult> {
    build_project_named(start, profile, target, output, None)
}

/// Build one explicitly named Bank. When `bank` is omitted, the manifest's
/// default Bank is selected (or the legacy implicit Bank when none are declared).
pub fn build_project_named(
    start: &Path,
    profile: Option<&str>,
    target: Option<&str>,
    output: Option<&Path>,
    bank: Option<&str>,
) -> AuraliaResult<BuildResult> {
    let checked = check_project(start)?;
    if !checked.compiled.diagnostics.is_empty() {
        return Err(AuraliaError::Source {
            code: "AUR1999",
            message: format!(
                "{} compiler diagnostic(s); run `cargo auralia check`",
                checked.compiled.diagnostics.len()
            ),
        });
    }
    let profile = profile.unwrap_or(&checked.manifest.build.default_profile);
    validate_output_component("profile", profile)?;
    let bank_name = if checked.compiled.banks.is_empty() {
        bank.unwrap_or("default")
    } else {
        bank.unwrap_or(&checked.manifest.build.default_bank)
    };
    validate_output_component("Bank", bank_name)?;
    let mut linked = checked.compiled.clone();
    if !linked.banks.is_empty() {
        let definition = linked
            .banks
            .iter()
            .find(|definition| definition.name == bank_name)
            .ok_or_else(|| {
                AuraliaError::InvalidArgument(format!(
                    "Bank {bank_name} is not declared; available: {}",
                    linked
                        .banks
                        .iter()
                        .map(|definition| definition.name.as_str())
                        .collect::<Vec<_>>()
                        .join(", ")
                ))
            })?
            .clone();
        linked.program.exports = definition.exports;
        linked.program.default_entry = definition.default_entry;
    } else if bank.is_some() && bank_name != "default" {
        return Err(AuraliaError::InvalidArgument(format!(
            "Bank {bank_name} is not declared (this project has only implicit Bank default)",
        )));
    }
    apply_bank_closure(&mut linked)?;
    let configured = checked.manifest.profile.get(profile);
    let target = target
        .filter(|value| !value.is_empty())
        .or_else(|| {
            configured
                .map(|value| value.target.as_str())
                .filter(|value| !value.is_empty())
        })
        .unwrap_or_else(|| if profile == "web" { "web" } else { "native" });
    let sources = checked.manifest.source_files(&checked.root)?;
    let source_revision = project_revision(&checked.root, &sources)?;
    let mut revision_hash = Sha256::new();
    revision_hash.update(source_revision);
    for media in &linked.program.media {
        revision_hash.update(media.source_sha256);
    }
    let revision: [u8; 32] = revision_hash.finalize().into();
    let bytes = build_bank_named(
        &linked,
        &checked.manifest,
        revision,
        profile,
        target,
        bank_name,
    )?;
    let bank_path = output.map(Path::to_path_buf).unwrap_or_else(|| {
        checked
            .root
            .join("target")
            .join("auralia")
            .join(profile)
            .join(format!("{bank_name}.abank"))
    });
    if let Some(parent) = bank_path.parent() {
        fs::create_dir_all(parent)?;
    }
    atomic_replace(&bank_path, &bytes)?;

    let bank_size = bytes.len();
    let parsed = Bank::parse(Arc::from(bytes), &core_supported_features())?;
    parsed.verify_all_payloads()?;
    let resources: Vec<_> = parsed
        .entries
        .iter()
        .map(|entry| SizeResource {
            resource_id: entry.resource_id.to_string(),
            resource_type: format!("{:?}", entry.resource_type),
            encoding: format!("{:?}", entry.encoding),
            stored_size: entry.stored_size,
            decoded_size: entry.decoded_size,
            resident_estimate: if entry.resource_type == ResourceType::Media {
                entry.decoded_size
            } else {
                entry.stored_size
            },
            initial_fetch: entry.resource_type != ResourceType::Media,
            dependency_reason: if entry.resource_type == ResourceType::Manifest {
                "bank root"
            } else {
                "referenced by compiled program"
            },
        })
        .collect();
    let report = serde_json::json!({
        "schema": 1,
        "bank_id": parsed.bank_id.to_string(),
        "bank_size": bank_size,
        "resources": resources,
    });
    let size_report_path = bank_path.with_extension("size.json");
    atomic_replace(&size_report_path, &serde_json::to_vec_pretty(&report)?)?;
    Ok(BuildResult {
        bank_name: bank_name.to_owned(),
        profile: profile.to_owned(),
        bank_size,
        resource_count: parsed.entries.len(),
        previous_artifact_sha256: None,
        previous_resource_ids: Vec::new(),
        bank_path,
        size_report_path,
    })
}

/// Publish a fully built staging result only after re-reading both generated
/// files. The Bank and its size report move as one recoverable WAL operation,
/// so a failed/cancelled job cannot replace the last-good artifact.
pub fn publish_staged_build(root: &Path, staged: &BuildResult) -> AuraliaResult<BuildResult> {
    let root = root.canonicalize()?;
    let bank_bytes = fs::read(&staged.bank_path)?;
    let parsed = Bank::parse(Arc::from(bank_bytes.clone()), &core_supported_features())?;
    parsed.verify_all_payloads()?;
    let report_bytes = fs::read(&staged.size_report_path)?;
    let _: serde_json::Value = serde_json::from_slice(&report_bytes)?;

    let bank_relative = PathBuf::from("target")
        .join("auralia")
        .join(&staged.profile)
        .join(format!("{}.abank", staged.bank_name));
    let report_relative = bank_relative.with_extension("size.json");
    let previous_bytes = fs::read(root.join(&bank_relative)).ok();
    let previous_artifact_sha256 = previous_bytes
        .as_ref()
        .map(|bytes| format!("{:x}", Sha256::digest(bytes)));
    let previous_resource_ids = previous_bytes
        .and_then(|bytes| Bank::parse(Arc::from(bytes), &core_supported_features()).ok())
        .map(|bank| {
            bank.entries
                .iter()
                .map(|entry| entry.resource_id.to_string())
                .collect()
        })
        .unwrap_or_default();
    let mut writes = BTreeMap::new();
    writes.insert(bank_relative.clone(), bank_bytes);
    writes.insert(report_relative.clone(), report_bytes);
    let expected = writes
        .keys()
        .map(|path| {
            let target = root.join(path);
            let hash = if target.is_file() {
                crate::project::file_hash(&target)?
            } else {
                crate::authoring_fs::MISSING_FILE_HASH
            };
            Ok((path.clone(), hash))
        })
        .collect::<AuraliaResult<BTreeMap<_, _>>>()?;
    crate::authoring_fs::atomic_replace_files(&root, &writes, &expected)?;
    Ok(BuildResult {
        bank_name: staged.bank_name.clone(),
        profile: staged.profile.clone(),
        bank_path: root.join(bank_relative),
        size_report_path: root.join(report_relative),
        bank_size: staged.bank_size,
        resource_count: staged.resource_count,
        previous_artifact_sha256,
        previous_resource_ids,
    })
}

fn apply_bank_closure(linked: &mut CompileOutput) -> AuraliaResult<()> {
    let mut reachable_events: BTreeSet<_> = linked.program.exports.values().copied().collect();
    if let Some(default) = linked.program.default_entry {
        reachable_events.insert(default);
    }
    let mut event_queue: VecDeque<_> = reachable_events.iter().copied().collect();
    let mut reachable_nodes = BTreeSet::<usize>::new();
    let mut node_queue = VecDeque::<usize>::new();
    let mut reachable_timelines = BTreeSet::<usize>::new();
    let mut reachable_media = BTreeSet::<usize>::new();
    let mut reachable_plugins = BTreeSet::new();

    while !event_queue.is_empty() || !node_queue.is_empty() {
        while let Some(id) = event_queue.pop_front() {
            let event = linked
                .program
                .events
                .iter()
                .find(|event| event.resource_id == id)
                .ok_or_else(|| {
                    AuraliaError::InvalidArgument(format!("Bank export {id} is not playable"))
                })?;
            if let Some(index) = event.root.as_usize()
                && reachable_nodes.insert(index)
            {
                node_queue.push_back(index);
            }
        }
        while let Some(index) = node_queue.pop_front() {
            let node = linked.program.nodes.get(index).ok_or_else(|| {
                AuraliaError::InvalidArgument("Bank closure found invalid node".into())
            })?;
            let mut push_node = |node: NodeIndex| {
                if let Some(index) = node.as_usize()
                    && reachable_nodes.insert(index)
                {
                    node_queue.push_back(index);
                }
            };
            match &node.payload {
                NodePayload::AudioSource { media, .. } => {
                    if let Some(index) = media.as_usize() {
                        reachable_media.insert(index);
                    }
                }
                NodePayload::ExternalSource { fallback, .. } => push_node(*fallback),
                NodePayload::Random { children, .. }
                | NodePayload::Sequence { children }
                | NodePayload::Layer { children } => {
                    for child in children {
                        push_node(*child);
                    }
                }
                NodePayload::Switch { cases, default, .. } => {
                    for (_, child) in cases {
                        push_node(*child);
                    }
                    push_node(*default);
                }
                NodePayload::Blend1D { points, .. } => {
                    for (_, child) in points {
                        push_node(*child);
                    }
                }
                NodePayload::Timeline { timeline } => {
                    let timeline_index = timeline.as_usize().ok_or_else(|| {
                        AuraliaError::InvalidArgument("invalid Bank timeline".into())
                    })?;
                    if reachable_timelines.insert(timeline_index) {
                        let timeline =
                            linked
                                .program
                                .timelines
                                .get(timeline_index)
                                .ok_or_else(|| {
                                    AuraliaError::InvalidArgument("invalid Bank timeline".into())
                                })?;
                        for item in &timeline.items {
                            match item.kind {
                                TimelineItemKind::Play(child) => push_node(child),
                                TimelineItemKind::Action(Action::Play(event_id)) => {
                                    if reachable_events.insert(event_id) {
                                        event_queue.push_back(event_id);
                                    }
                                }
                                _ => {}
                            }
                        }
                    }
                }
                NodePayload::Instrument { plugin } | NodePayload::Generator { plugin } => {
                    reachable_plugins.insert(*plugin);
                }
                NodePayload::Reference { target } => {
                    if reachable_events.insert(*target) {
                        event_queue.push_back(*target);
                    }
                }
                NodePayload::Scatter { source, .. } => push_node(*source),
            }
        }
    }

    // Mixer is a shared Bank dependency. Include plugin processors from every
    // retained bus graph even when no event refers to the bus by name.
    for graph in &linked.program.dsp_graphs {
        for processor in &graph.processors {
            if let crate::ir::DspProcessor::Plugin(plugin) = processor {
                reachable_plugins.insert(*plugin);
            }
        }
    }

    let node_map: BTreeMap<usize, u32> = reachable_nodes
        .iter()
        .enumerate()
        .map(|(new, old)| (*old, new as u32))
        .collect();
    let timeline_map: BTreeMap<usize, u32> = reachable_timelines
        .iter()
        .enumerate()
        .map(|(new, old)| (*old, new as u32))
        .collect();
    let media_map: BTreeMap<usize, u32> = reachable_media
        .iter()
        .enumerate()
        .map(|(new, old)| (*old, new as u32))
        .collect();
    let remap_node = |index: NodeIndex| -> AuraliaResult<NodeIndex> {
        index
            .as_usize()
            .and_then(|old| node_map.get(&old).copied())
            .map(NodeIndex)
            .ok_or_else(|| AuraliaError::InvalidArgument("Bank node closure is incomplete".into()))
    };

    let mut nodes = Vec::with_capacity(reachable_nodes.len());
    for old in &reachable_nodes {
        let mut node = linked.program.nodes[*old].clone();
        match &mut node.payload {
            NodePayload::AudioSource { media, .. } => {
                let old = (*media).as_usize().ok_or_else(|| {
                    AuraliaError::InvalidArgument("invalid Bank media index".into())
                })?;
                *media = MediaDescriptorIndex(*media_map.get(&old).ok_or_else(|| {
                    AuraliaError::InvalidArgument("Bank media closure is incomplete".into())
                })?);
            }
            NodePayload::ExternalSource { fallback, .. } => *fallback = remap_node(*fallback)?,
            NodePayload::Random { children, .. }
            | NodePayload::Sequence { children }
            | NodePayload::Layer { children } => {
                for child in children {
                    *child = remap_node(*child)?;
                }
            }
            NodePayload::Switch { cases, default, .. } => {
                for (_, child) in cases {
                    *child = remap_node(*child)?;
                }
                *default = remap_node(*default)?;
            }
            NodePayload::Blend1D { points, .. } => {
                for (_, child) in points {
                    *child = remap_node(*child)?;
                }
            }
            NodePayload::Timeline { timeline } => {
                let old = (*timeline).as_usize().ok_or_else(|| {
                    AuraliaError::InvalidArgument("invalid Bank timeline index".into())
                })?;
                *timeline = TimelineIndex(*timeline_map.get(&old).ok_or_else(|| {
                    AuraliaError::InvalidArgument("Bank timeline closure is incomplete".into())
                })?);
            }
            NodePayload::Scatter { source, .. } => *source = remap_node(*source)?,
            NodePayload::Instrument { .. }
            | NodePayload::Generator { .. }
            | NodePayload::Reference { .. } => {}
        }
        nodes.push(node);
    }

    let mut timelines = Vec::with_capacity(reachable_timelines.len());
    for old in &reachable_timelines {
        let mut timeline = linked.program.timelines[*old].clone();
        for item in &mut timeline.items {
            if let TimelineItemKind::Play(node) = &mut item.kind {
                *node = remap_node(*node)?;
            }
        }
        timelines.push(timeline);
    }
    let retained_media_ids: BTreeSet<_> = reachable_media
        .iter()
        .map(|index| linked.program.media[*index].resource_id)
        .collect();
    linked.program.nodes = nodes;
    linked.program.timelines = timelines;
    linked.program.events = linked
        .program
        .events
        .iter()
        .filter(|event| reachable_events.contains(&event.resource_id))
        .cloned()
        .map(|mut event| {
            event.root = remap_node(event.root).expect("closure already validated");
            event
        })
        .collect();
    linked.program.media = reachable_media
        .iter()
        .map(|index| linked.program.media[*index].clone())
        .collect();
    linked
        .media
        .retain(|media| retained_media_ids.contains(&media.resource_id));
    linked
        .program
        .plugins
        .retain(|plugin| reachable_plugins.contains(&plugin.resource_id));
    let module_ids: BTreeSet<_> = linked
        .program
        .plugins
        .iter()
        .map(|plugin| plugin.module)
        .collect();
    linked
        .plugin_modules
        .retain(|module| module_ids.contains(&module.resource_id));
    linked.program.validate()?;
    Ok(())
}

/// Build every explicitly declared Bank. Legacy projects produce their single
/// implicit default Bank. An explicit output path is valid only for one Bank.
pub fn build_all_projects(
    start: &Path,
    profile: Option<&str>,
    target: Option<&str>,
    output: Option<&Path>,
) -> AuraliaResult<Vec<BuildResult>> {
    let checked = check_project(start)?;
    let names: Vec<String> = if checked.compiled.banks.is_empty() {
        vec!["default".into()]
    } else {
        checked
            .compiled
            .banks
            .iter()
            .map(|definition| definition.name.clone())
            .collect()
    };
    if output.is_some() && names.len() != 1 {
        return Err(AuraliaError::InvalidArgument(
            "--output cannot be used while building multiple Banks; pass --bank".into(),
        ));
    }
    names
        .iter()
        .map(|name| build_project_named(start, profile, target, output, Some(name)))
        .collect()
}

fn validate_output_component(label: &str, value: &str) -> AuraliaResult<()> {
    let path = Path::new(value);
    if value.is_empty()
        || value == "."
        || value == ".."
        || path.components().count() != 1
        || value.contains(['/', '\\'])
    {
        return Err(AuraliaError::InvalidArgument(format!(
            "{label} name must be one safe path component"
        )));
    }
    Ok(())
}

/// Apply the conservative v0.4 formatter: normalize line endings, remove
/// trailing horizontal whitespace and preserve every significant token/comment.
pub fn format_project(start: &Path, check_only: bool) -> AuraliaResult<usize> {
    let (root, manifest) = ProjectManifest::discover(start)?;
    let mut changed = 0;
    for path in manifest.source_files(&root)? {
        let source = fs::read_to_string(&path)?;
        let cst = LosslessCst::parse(source.replace("\r\n", "\n").replace('\r', "\n"));
        if let Some(diagnostic) = cst.diagnostics().first() {
            return Err(AuraliaError::Source {
                code: diagnostic.code,
                message: format!(
                    "{}:{}-{}: {}",
                    path.display(),
                    diagnostic.range.start,
                    diagnostic.range.end,
                    diagnostic.message
                ),
            });
        }
        let mut formatted = cst
            .source()
            .lines()
            .map(|line| line.trim_end_matches([' ', '\t']))
            .collect::<Vec<_>>()
            .join("\n");
        formatted.push('\n');
        if formatted != source {
            changed += 1;
            if !check_only {
                atomic_replace(&path, formatted.as_bytes())?;
            }
        }
    }
    Ok(changed)
}

fn atomic_replace(path: &Path, bytes: &[u8]) -> AuraliaResult<()> {
    let nonce = uuid::Uuid::now_v7();
    let extension = path
        .extension()
        .and_then(|value| value.to_str())
        .unwrap_or("file");
    let temporary = path.with_extension(format!("{extension}.{nonce}.tmp"));
    let backup = path.with_extension(format!("{extension}.{nonce}.backup"));
    fs::write(&temporary, bytes)?;
    let had_original = path.exists();
    if had_original {
        fs::rename(path, &backup)?;
    }
    if let Err(error) = fs::rename(&temporary, path) {
        if had_original {
            let _ = fs::rename(&backup, path);
        }
        let _ = fs::remove_file(&temporary);
        return Err(error.into());
    }
    if had_original {
        fs::remove_file(backup)?;
    }
    Ok(())
}

use crate::{
    attenuation::{AttenuationRecord, CurvePointQ8, CurveQ8, Interpolation},
    error::{AuraliaError, AuraliaResult},
    ids::{
        AuthoringId, BusIndex, CategoryIndex, DspGraphIndex, MediaDescriptorIndex, NodeIndex,
        ProjectNamespaceId, PropertySetIndex, ResourceId, ResourceIndex, TimelineIndex,
    },
    ir::{
        Action, BlendCurve, BusDefinition, CategoryDefinition, ControlDefinition, ControlKind,
        ControlValue, ControlValueType, EventDefinition, LimitPolicy, LocalizationDefinition,
        MediaClass, MediaDescriptor, MediaEncoding, MediaResidency, MissingPolicy, Node, NodeKind,
        NodePayload, ObjectKind, PluginKind, PluginModule, PresentationEntry, Program, RandomMode,
        SnapshotDefinition, SnapshotTarget, TempoSegment, Timeline, TimelineItem, TimelineItemKind,
        WidgetHint, WidgetSkew,
    },
    midi::MidiSource,
    project::ProjectManifest,
    property::{PropertyRegistry, PropertySet, PropertyValue, SnapshotModifier},
    runtime::PcmMedia,
    syntax::{LosslessCst, TokenKind},
    time::TimeTick,
    webclap::import_bundle,
};
use sha2::{Digest, Sha256};
use std::{
    collections::{BTreeMap, BTreeSet},
    path::{Path, PathBuf},
    str::FromStr,
    sync::Arc,
};

#[derive(Debug, Clone)]
pub struct CompileOutput {
    pub program: Program,
    pub media: Vec<PcmMedia>,
    pub plugin_modules: Vec<PluginModule>,
    pub source_spans: BTreeMap<ResourceId, SourceSpan>,
    pub diagnostics: Vec<CompilerDiagnostic>,
    pub banks: Vec<CompiledBank>,
    pub midi_streams: Vec<CompiledMidiStream>,
}
#[derive(Debug, Clone)]
pub struct CompiledMidiStream {
    pub resource_id: ResourceId,
    pub source_path: PathBuf,
    pub source: MidiSource,
}
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CompiledBank {
    pub name: String,
    pub exports: BTreeMap<String, ResourceId>,
    pub default_entry: Option<ResourceId>,
}
#[derive(Debug, Clone)]
pub struct SourceSpan {
    pub path: PathBuf,
    pub start: usize,
    pub end: usize,
    pub authoring_id: AuthoringId,
    pub symbol: String,
    pub display: String,
    pub workunit: String,
}
#[derive(Debug, Clone)]
pub struct CompilerDiagnostic {
    pub code: &'static str,
    pub path: PathBuf,
    pub start: usize,
    pub end: usize,
    pub message: String,
}

#[derive(Debug, Clone)]
struct Unit {
    path: PathBuf,
    domain: String,
    mount: String,
    name: String,
    declarations: Vec<Decl>,
}
#[derive(Debug, Clone, Default)]
struct FolderContext {
    prefix: String,
    defaults: PropertySet,
}
#[derive(Debug, Clone)]
struct Attrs {
    id: Option<AuthoringId>,
    display: Option<String>,
    tooltip: Option<String>,
    group: Option<String>,
    order: Option<String>,
}
#[derive(Debug, Clone)]
enum Decl {
    Plugin {
        attrs: Attrs,
        name: String,
        path: String,
        span: (usize, usize),
    },
    Bank {
        name: String,
        exports: Vec<String>,
        default: Option<String>,
        span: (usize, usize),
    },
    Audio {
        attrs: Attrs,
        name: String,
        path: String,
        properties: PropertySet,
        span: (usize, usize),
    },
    Midi {
        attrs: Attrs,
        name: String,
        path: String,
        span: (usize, usize),
    },
    Event {
        attrs: Attrs,
        name: String,
        root: Expr,
        properties: PropertySet,
        span: (usize, usize),
        categories: Vec<String>,
        output: Option<String>,
    },
    Playable {
        attrs: Attrs,
        name: String,
        root: Expr,
        properties: PropertySet,
        span: (usize, usize),
        categories: Vec<String>,
        output: Option<String>,
    },
    Control {
        attrs: Attrs,
        name: String,
        kind: ControlKind,
        value_type: ControlValueType,
        default: ControlValue,
        min: Option<f32>,
        max: Option<f32>,
        enum_values: Vec<String>,
        span: (usize, usize),
    },
    Category {
        attrs: Attrs,
        name: String,
        default_gain_db: f32,
        priority_offset: i16,
        limit: Option<u32>,
        policy: LimitPolicy,
        span: (usize, usize),
    },
    Mixer {
        attrs: Attrs,
        name: String,
        buses: Vec<BusAst>,
        span: (usize, usize),
    },
    Snapshot {
        attrs: Attrs,
        name: String,
        priority: i16,
        singleton: bool,
        targets: Vec<SnapshotAstTarget>,
        span: (usize, usize),
    },
    Localization {
        attrs: Attrs,
        name: String,
        locale: String,
        entries: Vec<(String, String)>,
        fallback: Option<String>,
        span: (usize, usize),
    },
    Attenuation {
        attrs: Attrs,
        name: String,
        value: AttenuationAst,
        span: (usize, usize),
    },
    Timeline {
        attrs: Attrs,
        name: String,
        items: Vec<TimelineItemAst>,
        tempo: Vec<TempoSegment>,
        span: (usize, usize),
    },
    Unknown {
        kind: String,
        name: String,
        span: (usize, usize),
    },
}
#[derive(Debug, Clone, Default)]
struct AttenuationAst {
    min_distance_mm: Option<u32>,
    max_distance_mm: Option<u32>,
    gain: Vec<CurvePointQ8>,
    gain_interpolation: Option<Interpolation>,
    lpf_hz: Vec<(u32, f32)>,
    hpf_hz: Vec<(u32, f32)>,
    spread: Vec<(u32, f32)>,
    reverb_send: Vec<CurvePointQ8>,
    reverb_interpolation: Option<Interpolation>,
    priority_offset: Vec<(u32, i16)>,
}
#[derive(Debug, Clone)]
struct BusAst {
    attrs: Attrs,
    name: String,
    path: String,
    parent: Option<String>,
    properties: PropertySet,
}
#[derive(Debug, Clone)]
struct SnapshotAstTarget {
    target: String,
    property: u16,
    modifier: SnapshotModifier,
}
#[derive(Debug, Clone)]
struct TimelineItemAst {
    start: TimeTick,
    duration: TimeTick,
    track: u32,
    kind: TimelineItemAstKind,
    insertion_serial: u64,
}
#[derive(Debug, Clone)]
enum TimelineItemAstKind {
    Play(Expr),
    PlayEvent(String),
    Marker(u32),
    Action(ActionAst),
}

#[derive(Debug, Clone)]
enum ActionAst {
    Stop {
        target: String,
        fade: TimeTick,
    },
    Pause(String),
    Resume(String),
    SetParameter {
        target: String,
        value: f32,
    },
    RampParameter {
        target: String,
        value: f32,
        duration: TimeTick,
    },
    SetState {
        target: String,
        value: String,
    },
    SetSwitch {
        target: String,
        value: String,
    },
    ApplySnapshot {
        target: String,
        weight: f32,
        fade: TimeTick,
    },
    ReleaseSnapshot {
        target: String,
        fade: TimeTick,
    },
    EmitCallback(u32),
    Trigger(u32),
}
#[derive(Debug, Clone)]
enum Expr {
    Processor {
        plugin: String,
        kind: PluginKind,
        properties: PropertySet,
    },
    Play(String, PropertySet),
    InlineAudio(String, PropertySet),
    Random {
        children: Vec<(Expr, f32)>,
        avoid_last: u32,
        shuffle: bool,
    },
    Sequence(Vec<Expr>),
    Layer(Vec<Expr>),
    Switch {
        control: String,
        cases: Vec<(String, Expr)>,
    },
    Blend {
        parameter: String,
        curve: BlendCurve,
        release: TimeTick,
        points: Vec<(f32, Expr)>,
    },
    Scatter {
        source: Box<Expr>,
        max_simultaneous: u32,
    },
    Timeline(String, PropertySet),
    External {
        name: String,
        properties: PropertySet,
        missing_policy: MissingPolicy,
        timeout: TimeTick,
        fallback: Option<Box<Expr>>,
    },
}

pub fn compile_project(root: &Path, manifest: &ProjectManifest) -> AuraliaResult<CompileOutput> {
    compile_project_with_provider(root, manifest, &crate::source_provider::DiskSourceProvider)
}

pub fn compile_project_with_provider(
    root: &Path,
    manifest: &ProjectManifest,
    provider: &dyn crate::source_provider::SourceProvider,
) -> AuraliaResult<CompileOutput> {
    let namespace = manifest.namespace()?;
    let files = manifest.source_files(root)?;
    let mut units = Vec::new();
    let mut diagnostics = Vec::new();
    for path in files {
        match parse_unit(&path, provider) {
            Ok(unit) => units.push(unit),
            Err(AuraliaError::Source { code, message }) => diagnostics.push(CompilerDiagnostic {
                code,
                path: path.clone(),
                start: 0,
                end: 0,
                message,
            }),
            Err(e) => return Err(e),
        }
    }
    for unit in &units {
        for declaration in &unit.declarations {
            if let Decl::Unknown { kind, name, span } = declaration {
                diagnostics.push(CompilerDiagnostic {
                    code: "AUR1220",
                    path: unit.path.clone(),
                    start: span.0,
                    end: span.1,
                    message: format!(
                        "unsupported top-level declaration {kind} {name}; it was not emitted"
                    ),
                })
            }
        }
    }
    if !diagnostics.is_empty() {
        return Ok(CompileOutput {
            program: Program::default(),
            media: vec![],
            plugin_modules: vec![],
            source_spans: BTreeMap::new(),
            diagnostics,
            banks: vec![],
            midi_streams: vec![],
        });
    }
    lower(root, manifest, namespace, units, provider)
}

fn parse_unit(
    path: &Path,
    provider: &dyn crate::source_provider::SourceProvider,
) -> AuraliaResult<Unit> {
    let source = provider.read_text(path)?;
    let cst = LosslessCst::parse(source.clone());
    if let Some(d) = cst.diagnostics().first() {
        return Err(AuraliaError::Source {
            code: d.code,
            message: d.message.clone(),
        });
    }
    let lex: Vec<Lex> = cst
        .tokens()
        .iter()
        .filter(|t| !matches!(t.kind, TokenKind::Whitespace | TokenKind::Comment))
        .map(|t| Lex {
            text: source[t.range.clone()].to_owned(),
            start: t.range.start,
            end: t.range.end,
        })
        .collect();
    let mut p = Parser { lex, pos: 0 };
    p.expect("auralia")?;
    p.expect_string_value("0.4")?;
    p.expect(";")?;
    p.expect("workunit")?;
    let name = p.ident()?;
    p.expect("{")?;
    p.expect("domain")?;
    let domain = p.ident()?;
    p.expect(";")?;
    p.expect("mount")?;
    let mount = p.string()?;
    p.expect(";")?;
    p.expect("}")?;
    let (flattened, folder_contexts) = flatten_folder_declarations(&p.lex[p.pos..])?;
    p.lex.truncate(p.pos);
    p.lex.extend(flattened);
    let mut declarations = Vec::new();
    while !p.eof() {
        let attrs = p.attributes()?;
        if p.eof() {
            break;
        }
        let start = p.peek().map_or(source.len(), |v| v.start);
        let folder = folder_contexts.get(&start).cloned().unwrap_or_default();
        let kind = p.ident()?;
        match kind.as_str() {
            "plugin" => {
                let name = folder_name(&folder, p.ident()?);
                let bundle_path = p.string()?;
                p.expect(";")?;
                declarations.push(Decl::Plugin {
                    attrs,
                    name,
                    path: bundle_path,
                    span: (start, p.previous_end()),
                })
            }
            "instrument" | "generator" => {
                let name = folder_name(&folder, p.ident()?);
                p.expect("{")?;
                let mut processor = None;
                let mut properties = BTreeMap::new();
                while !p.eat("}") {
                    if p.eat("processor") {
                        processor = Some(folder_reference(&folder, p.qualified()?));
                        p.expect(";")?;
                    } else {
                        p.parse_property_into(&mut properties)?
                    }
                }
                let processor = processor.ok_or_else(|| AuraliaError::Source {
                    code: "AURW101",
                    message: format!("{kind} {name} requires processor"),
                })?;
                let root = Expr::Processor {
                    plugin: processor,
                    kind: if kind == "instrument" {
                        PluginKind::Instrument
                    } else {
                        PluginKind::AudioGenerator
                    },
                    properties: inherit_folder_properties(&folder, BTreeMap::new()),
                };
                declarations.push(Decl::Playable {
                    attrs,
                    name,
                    root,
                    properties: inherit_folder_properties(&folder, properties),
                    span: (start, p.previous_end()),
                    categories: vec![],
                    output: None,
                })
            }
            "bank" => {
                let name = p.ident()?;
                p.expect("{")?;
                let mut exports = Vec::new();
                let mut default = None;
                while !p.eat("}") {
                    match p.ident()?.as_str() {
                        "export" => {
                            exports.push(folder_reference(&folder, p.qualified()?));
                            p.expect(";")?;
                        }
                        "default" => {
                            if default.is_some() {
                                return Err(AuraliaError::Source {
                                    code: "AURW102",
                                    message: format!("bank {name} has more than one default"),
                                });
                            }
                            default = Some(folder_reference(&folder, p.qualified()?));
                            p.expect(";")?;
                        }
                        field => {
                            return Err(AuraliaError::Source {
                                code: "AURW103",
                                message: format!("unknown bank field {field}"),
                            });
                        }
                    }
                }
                p.eat(";");
                declarations.push(Decl::Bank {
                    name,
                    exports,
                    default,
                    span: (start, p.previous_end()),
                })
            }
            "audio" => {
                let name = folder_name(&folder, p.ident()?);
                let media = p.string()?;
                let properties = inherit_folder_properties(
                    &folder,
                    if p.at("{") {
                        p.property_block()?
                    } else {
                        BTreeMap::new()
                    },
                );
                p.eat(";");
                declarations.push(Decl::Audio {
                    attrs,
                    name,
                    path: media,
                    properties,
                    span: (start, p.previous_end()),
                })
            }
            "midi" => {
                let name = folder_name(&folder, p.ident()?);
                let source_path = p.string()?;
                p.expect(";")?;
                declarations.push(Decl::Midi {
                    attrs,
                    name,
                    path: source_path,
                    span: (start, p.previous_end()),
                })
            }
            "parameter" | "state" | "switch" | "switchdef" => {
                let name = folder_name(&folder, p.ident()?);
                let control_kind = match kind.as_str() {
                    "parameter" => ControlKind::Parameter,
                    "state" => ControlKind::State,
                    _ => ControlKind::Switch,
                };
                let (value_type, default, min, max, enum_values) = p.control_body(control_kind)?;
                p.eat(";");
                declarations.push(Decl::Control {
                    attrs,
                    name,
                    kind: control_kind,
                    value_type,
                    default,
                    min,
                    max,
                    enum_values,
                    span: (start, p.previous_end()),
                })
            }
            "category" => {
                let name = folder_name(&folder, p.ident()?);
                p.expect("{")?;
                let mut default_gain_db = 0.0;
                let mut priority_offset = 0i16;
                let mut limit = None;
                let mut policy = LimitPolicy::StopLowestPriority;
                while !p.eat("}") {
                    let field = p.ident()?;
                    match field.as_str() {
                        "gain" | "gain_db" | "default_gain_db" => {
                            default_gain_db = p.number_f32()?
                        }
                        "priority_offset" => {
                            let value = p.number_f32()?;
                            if value.fract() != 0.0
                                || value < i16::MIN as f32
                                || value > i16::MAX as f32
                            {
                                return Err(AuraliaError::Source {
                                    code: "AUR1227",
                                    message: "category priority_offset must be i16".into(),
                                });
                            }
                            priority_offset = value as i16
                        }
                        "limit" => limit = Some(p.number_u32()?),
                        "policy" | "on_limit" => policy = parse_limit_policy(&p.ident()?)?,
                        _ => {
                            return Err(AuraliaError::Source {
                                code: "AUR1228",
                                message: format!("unknown category field {field}"),
                            });
                        }
                    }
                    p.expect(";")?
                }
                declarations.push(Decl::Category {
                    attrs,
                    name,
                    default_gain_db,
                    priority_offset,
                    limit,
                    policy,
                    span: (start, p.previous_end()),
                })
            }
            "mixer" => {
                let name = folder_name(&folder, p.ident()?);
                let buses = p.mixer_buses()?;
                declarations.push(Decl::Mixer {
                    attrs,
                    name,
                    buses,
                    span: (start, p.previous_end()),
                })
            }
            "snapshot" => {
                let name = folder_name(&folder, p.ident()?);
                p.expect("{")?;
                let mut priority = 0i16;
                let mut singleton = false;
                let mut targets = Vec::new();
                while !p.eat("}") {
                    let field = p.ident()?;
                    match field.as_str() {
                        "priority" => {
                            let value = p.number_f32()?;
                            if value.fract() != 0.0
                                || value < i16::MIN as f32
                                || value > i16::MAX as f32
                            {
                                return Err(AuraliaError::Source {
                                    code: "AUR1235",
                                    message: "snapshot priority must be i16".into(),
                                });
                            }
                            priority = value as i16;
                            p.expect(";")?
                        }
                        "singleton" => {
                            singleton = match p.scalar_token()?.as_str() {
                                "true" => true,
                                "false" => false,
                                _ => {
                                    return Err(AuraliaError::Source {
                                        code: "AUR1236",
                                        message: "snapshot singleton must be bool".into(),
                                    });
                                }
                            };
                            p.expect(";")?
                        }
                        "target" => {
                            let target = folder_reference(&folder, p.qualified()?);
                            let property_name = p.ident()?;
                            let property = PropertyRegistry::core()
                                .id_by_name(&canonical_property_name(&property_name))
                                .ok_or_else(|| AuraliaError::Source {
                                    code: "AUR1203",
                                    message: format!("unknown property {property_name}"),
                                })?;
                            let modifier_name = p.ident()?;
                            let modifier = match modifier_name.as_str() {
                                "AddDb" => SnapshotModifier::AddDb(p.number_f32()?),
                                "AddSemitone" => SnapshotModifier::AddSemitone(p.number_f32()?),
                                "Multiply" => SnapshotModifier::Multiply(p.number_f32()?),
                                "LerpTo" => SnapshotModifier::LerpTo(p.number_f32()?),
                                "OverrideBool" => SnapshotModifier::OverrideBool(
                                    match p.scalar_token()?.as_str() {
                                        "true" => true,
                                        "false" => false,
                                        _ => {
                                            return Err(AuraliaError::Source {
                                                code: "AUR1237",
                                                message: "OverrideBool expects bool".into(),
                                            });
                                        }
                                    },
                                ),
                                "OverrideEnum" => SnapshotModifier::OverrideEnum(p.number_u32()?),
                                _ => {
                                    return Err(AuraliaError::Source {
                                        code: "AUR1238",
                                        message: format!(
                                            "unknown snapshot modifier {modifier_name}"
                                        ),
                                    });
                                }
                            };
                            p.expect(";")?;
                            targets.push(SnapshotAstTarget {
                                target,
                                property: property.0,
                                modifier,
                            })
                        }
                        _ => {
                            return Err(AuraliaError::Source {
                                code: "AUR1239",
                                message: format!("unknown snapshot field {field}"),
                            });
                        }
                    }
                }
                declarations.push(Decl::Snapshot {
                    attrs,
                    name,
                    priority,
                    singleton,
                    targets,
                    span: (start, p.previous_end()),
                })
            }
            "attenuation" => {
                let name = folder_name(&folder, p.ident()?);
                let value = p.attenuation_body()?;
                declarations.push(Decl::Attenuation {
                    attrs,
                    name,
                    value,
                    span: (start, p.previous_end()),
                })
            }
            "localization" => {
                let name = folder_name(&folder, p.ident()?);
                p.expect("{")?;
                let mut locale = None;
                let mut entries = Vec::new();
                let mut fallback = None;
                while !p.eat("}") {
                    match p.ident()?.as_str() {
                        "locale" => {
                            locale = Some(p.string()?);
                            p.expect(";")?;
                        }
                        "entry" => {
                            let logical = folder_reference(&folder, p.qualified()?);
                            p.expect("=")?;
                            p.expect(">")?;
                            let media = folder_reference(&folder, p.qualified()?);
                            p.expect(";")?;
                            entries.push((logical, media));
                        }
                        "fallback" => {
                            fallback = Some(p.string()?);
                            p.expect(";")?;
                        }
                        field => {
                            return Err(AuraliaError::Source {
                                code: "AUR1242",
                                message: format!("unknown localization field {field}"),
                            });
                        }
                    }
                }
                declarations.push(Decl::Localization {
                    attrs,
                    name,
                    locale: locale.ok_or_else(|| AuraliaError::Source {
                        code: "AUR1243",
                        message: "localization requires locale".into(),
                    })?,
                    entries,
                    fallback,
                    span: (start, p.previous_end()),
                })
            }
            "timeline" => {
                let name = folder_name(&folder, p.ident()?);
                let (mut items, tempo) = p.timeline_body()?;
                for item in &mut items {
                    match &mut item.kind {
                        TimelineItemAstKind::Play(expression) => {
                            apply_folder_to_expr(&folder, expression)
                        }
                        TimelineItemAstKind::PlayEvent(reference) => {
                            *reference = folder_reference(&folder, std::mem::take(reference));
                        }
                        TimelineItemAstKind::Action(action) => {
                            apply_folder_to_action(&folder, action)
                        }
                        _ => {}
                    }
                }
                declarations.push(Decl::Timeline {
                    attrs,
                    name,
                    items,
                    tempo,
                    span: (start, p.previous_end()),
                })
            }
            "event" | "playable" => {
                let name = folder_name(&folder, p.ident()?);
                p.expect("{")?;
                let mut properties = BTreeMap::new();
                let mut root = None;
                let mut categories = Vec::new();
                let mut output = None;
                while !p.eat("}") {
                    if p.eat("root") {
                        let mut expression = p.expression()?;
                        apply_folder_to_expr(&folder, &mut expression);
                        root = Some(expression);
                        p.expect(";")?
                    } else if p.at("on") {
                        p.skip_balanced_statement()?
                    } else if p.eat("categories") {
                        p.expect("[")?;
                        while !p.eat("]") {
                            categories.push(folder_reference(&folder, p.qualified()?));
                            if !p.eat(",") {
                                p.expect("]")?;
                                break;
                            }
                        }
                        p.expect(";")?
                    } else if p.eat("output") {
                        output = Some(folder_reference(&folder, p.qualified()?));
                        p.expect(";")?
                    } else {
                        p.parse_property_into(&mut properties)?
                    }
                }
                let properties = inherit_folder_properties(&folder, properties);
                let root = root.ok_or_else(|| AuraliaError::Source {
                    code: "AUR1201",
                    message: format!("{kind} {name} has no root"),
                })?;
                let span = (start, p.previous_end());
                if kind == "event" {
                    declarations.push(Decl::Event {
                        attrs,
                        name,
                        root,
                        properties,
                        span,
                        categories,
                        output,
                    })
                } else {
                    declarations.push(Decl::Playable {
                        attrs,
                        name,
                        root,
                        properties,
                        span,
                        categories,
                        output,
                    })
                }
            }
            _ => {
                let name = if p.peek().is_some_and(|v| is_ident(&v.text)) {
                    p.ident()?
                } else {
                    String::new()
                };
                p.skip_declaration_tail()?;
                declarations.push(Decl::Unknown {
                    kind,
                    name,
                    span: (start, p.previous_end()),
                })
            }
        }
    }
    Ok(Unit {
        path: path.to_path_buf(),
        domain,
        mount,
        name,
        declarations,
    })
}

#[derive(Debug, Clone)]
struct Lex {
    text: String,
    start: usize,
    end: usize,
}

fn flatten_folder_declarations(
    tokens: &[Lex],
) -> AuraliaResult<(Vec<Lex>, BTreeMap<usize, FolderContext>)> {
    let mut flattened = Vec::new();
    let mut contexts = BTreeMap::new();
    flatten_folder_level(
        tokens,
        &FolderContext::default(),
        &mut flattened,
        &mut contexts,
    )?;
    Ok((flattened, contexts))
}

fn flatten_folder_level(
    tokens: &[Lex],
    inherited: &FolderContext,
    flattened: &mut Vec<Lex>,
    contexts: &mut BTreeMap<usize, FolderContext>,
) -> AuraliaResult<()> {
    let mut position = 0;
    while position < tokens.len() {
        let declaration_start = position;
        let mut keyword = position;
        while tokens.get(keyword).is_some_and(|token| token.text == "@") {
            keyword += 1;
            while tokens.get(keyword).is_some_and(|token| token.text != ")") {
                keyword += 1;
            }
            if keyword >= tokens.len() {
                return Err(AuraliaError::Source {
                    code: "AUR1270",
                    message: "unterminated Folder attribute".into(),
                });
            }
            keyword += 1;
        }
        if tokens
            .get(keyword)
            .is_some_and(|token| token.text == "folder")
        {
            let name = tokens
                .get(keyword + 1)
                .filter(|token| is_ident(&token.text))
                .ok_or_else(|| AuraliaError::Source {
                    code: "AUR1271",
                    message: "Folder requires a symbol name".into(),
                })?
                .text
                .clone();
            let open = keyword + 2;
            if !tokens.get(open).is_some_and(|token| token.text == "{") {
                return Err(AuraliaError::Source {
                    code: "AUR1272",
                    message: "Folder requires a body".into(),
                });
            }
            let close = matching_brace(tokens, open)?;
            let (body, local_defaults) = strip_folder_defaults(&tokens[open + 1..close])?;
            let mut context = inherited.clone();
            context.prefix = if inherited.prefix.is_empty() {
                name
            } else {
                format!("{}::{name}", inherited.prefix)
            };
            context.defaults.extend(local_defaults);
            flatten_folder_level(&body, &context, flattened, contexts)?;
            position = close + 1;
            if tokens.get(position).is_some_and(|token| token.text == ";") {
                position += 1;
            }
            continue;
        }
        let end = declaration_end(tokens, keyword)?;
        // parse_unit consumes declaration attributes before looking up the
        // Folder context, so key by the declaration keyword rather than '@'.
        let start_offset = tokens[keyword].start;
        contexts.insert(start_offset, inherited.clone());
        flattened.extend_from_slice(&tokens[declaration_start..end]);
        position = end;
    }
    Ok(())
}

fn strip_folder_defaults(tokens: &[Lex]) -> AuraliaResult<(Vec<Lex>, PropertySet)> {
    let mut body = Vec::new();
    let mut defaults = BTreeMap::new();
    let mut position = 0;
    while position < tokens.len() {
        if tokens[position].text == "defaults"
            && tokens
                .get(position + 1)
                .is_some_and(|token| token.text == "{")
        {
            let close = matching_brace(tokens, position + 1)?;
            let mut parser = Parser {
                lex: tokens[position + 1..=close].to_vec(),
                pos: 0,
            };
            defaults.extend(parser.property_block()?);
            position = close + 1;
            if tokens.get(position).is_some_and(|token| token.text == ";") {
                position += 1;
            }
        } else {
            let end = declaration_end(tokens, position)?;
            body.extend_from_slice(&tokens[position..end]);
            position = end;
        }
    }
    Ok((body, defaults))
}

fn matching_brace(tokens: &[Lex], open: usize) -> AuraliaResult<usize> {
    let mut depth = 0_u32;
    for (index, token) in tokens.iter().enumerate().skip(open) {
        match token.text.as_str() {
            "{" => depth += 1,
            "}" => {
                depth = depth.saturating_sub(1);
                if depth == 0 {
                    return Ok(index);
                }
            }
            _ => {}
        }
    }
    Err(AuraliaError::Source {
        code: "AUR1273",
        message: "unterminated declaration body".into(),
    })
}

fn declaration_end(tokens: &[Lex], keyword: usize) -> AuraliaResult<usize> {
    let mut depth = 0_u32;
    for index in keyword..tokens.len() {
        match tokens[index].text.as_str() {
            "{" => depth += 1,
            "}" => {
                if depth == 0 {
                    return Err(AuraliaError::Source {
                        code: "AUR1274",
                        message: "unexpected closing brace".into(),
                    });
                }
                depth -= 1;
                if depth == 0 {
                    return Ok(index
                        + 1
                        + usize::from(
                            tokens.get(index + 1).is_some_and(|token| token.text == ";"),
                        ));
                }
            }
            ";" if depth == 0 => return Ok(index + 1),
            _ => {}
        }
    }
    Err(AuraliaError::Source {
        code: "AUR1275",
        message: "unterminated declaration".into(),
    })
}

fn folder_name(context: &FolderContext, name: String) -> String {
    if context.prefix.is_empty() {
        name
    } else {
        format!("{}::{name}", context.prefix)
    }
}

fn folder_reference(context: &FolderContext, reference: String) -> String {
    if context.prefix.is_empty() || reference.contains("::") {
        reference
    } else {
        format!("{}::{reference}", context.prefix)
    }
}

fn inherit_folder_properties(context: &FolderContext, local: PropertySet) -> PropertySet {
    let mut effective = context.defaults.clone();
    effective.extend(local);
    effective
}

fn apply_folder_to_expr(context: &FolderContext, expression: &mut Expr) {
    match expression {
        Expr::Processor { plugin, .. } => {
            *plugin = folder_reference(context, std::mem::take(plugin));
        }
        Expr::Play(reference, _) => {
            *reference = folder_reference(context, std::mem::take(reference));
        }
        Expr::External { name, fallback, .. } => {
            *name = folder_reference(context, std::mem::take(name));
            if let Some(fallback) = fallback {
                apply_folder_to_expr(context, fallback);
            }
        }
        Expr::Timeline(reference, _) => {
            *reference = folder_reference(context, std::mem::take(reference));
        }
        Expr::Blend {
            parameter, points, ..
        } => {
            *parameter = folder_reference(context, std::mem::take(parameter));
            for (_, child) in points {
                apply_folder_to_expr(context, child);
            }
        }
        Expr::Random { children, .. } => {
            for (child, _) in children {
                apply_folder_to_expr(context, child);
            }
        }
        Expr::Sequence(children) | Expr::Layer(children) => {
            for child in children {
                apply_folder_to_expr(context, child);
            }
        }
        Expr::Switch { control, cases } => {
            *control = folder_reference(context, std::mem::take(control));
            for (_, child) in cases {
                apply_folder_to_expr(context, child);
            }
        }
        Expr::Scatter { source, .. } => apply_folder_to_expr(context, source),
        Expr::InlineAudio(..) => {}
    }
}

fn apply_folder_to_action(context: &FolderContext, action: &mut ActionAst) {
    let target = match action {
        ActionAst::Stop { target, .. }
        | ActionAst::Pause(target)
        | ActionAst::Resume(target)
        | ActionAst::SetParameter { target, .. }
        | ActionAst::RampParameter { target, .. }
        | ActionAst::SetState { target, .. }
        | ActionAst::SetSwitch { target, .. }
        | ActionAst::ApplySnapshot { target, .. }
        | ActionAst::ReleaseSnapshot { target, .. } => Some(target),
        ActionAst::EmitCallback(_) | ActionAst::Trigger(_) => None,
    };
    if let Some(target) = target {
        *target = folder_reference(context, std::mem::take(target));
    }
}

struct Parser {
    lex: Vec<Lex>,
    pos: usize,
}
impl Parser {
    fn eof(&self) -> bool {
        self.pos >= self.lex.len()
    }
    fn peek(&self) -> Option<&Lex> {
        self.lex.get(self.pos)
    }
    fn previous_end(&self) -> usize {
        self.lex
            .get(self.pos.saturating_sub(1))
            .map_or(0, |v| v.end)
    }
    fn at(&self, s: &str) -> bool {
        self.peek().is_some_and(|v| v.text == s)
    }
    fn eat(&mut self, s: &str) -> bool {
        if self.at(s) {
            self.pos += 1;
            true
        } else {
            false
        }
    }
    fn expect(&mut self, s: &str) -> AuraliaResult<()> {
        if self.eat(s) {
            Ok(())
        } else {
            Err(self.expected(s))
        }
    }
    fn expected(&self, s: &str) -> AuraliaError {
        AuraliaError::Source {
            code: "AUR1200",
            message: format!(
                "expected {s}, found {}",
                self.peek().map_or("EOF", |v| v.text.as_str())
            ),
        }
    }
    fn ident(&mut self) -> AuraliaResult<String> {
        let v = self.peek().ok_or_else(|| self.expected("identifier"))?;
        if !is_ident(&v.text) {
            return Err(self.expected("identifier"));
        }
        let out = v.text.clone();
        self.pos += 1;
        Ok(out)
    }
    fn string(&mut self) -> AuraliaResult<String> {
        let v = self.peek().ok_or_else(|| self.expected("string"))?;
        if !(v.text.starts_with('"') && v.text.ends_with('"')) {
            return Err(self.expected("string"));
        }
        let out = serde_json::from_str(&v.text)?;
        self.pos += 1;
        Ok(out)
    }
    fn expect_string_value(&mut self, expected: &str) -> AuraliaResult<()> {
        let actual = self.string()?;
        if actual == expected {
            Ok(())
        } else {
            Err(AuraliaError::Source {
                code: "AUR1202",
                message: format!("expected string {expected}"),
            })
        }
    }
    fn attributes(&mut self) -> AuraliaResult<Attrs> {
        let mut attrs = Attrs {
            id: None,
            display: None,
            tooltip: None,
            group: None,
            order: None,
        };
        while self.eat("@") {
            let name = self.ident()?;
            self.expect("(")?;
            let value = self.string()?;
            self.expect(")")?;
            match name.as_str() {
                "id" => attrs.id = Some(AuthoringId::from_str(&value)?.validate_v7()?),
                "display" => attrs.display = Some(value),
                "tooltip" => attrs.tooltip = Some(value),
                "group" => attrs.group = Some(value),
                "order" => attrs.order = Some(value),
                _ => {}
            }
        }
        Ok(attrs)
    }
    fn qualified(&mut self) -> AuraliaResult<String> {
        let mut out = self.ident()?;
        while self.eat(":") {
            self.expect(":")?;
            out.push_str("::");
            out.push_str(&self.ident()?)
        }
        Ok(out)
    }
    fn property_block(&mut self) -> AuraliaResult<PropertySet> {
        self.expect("{")?;
        let mut out = BTreeMap::new();
        while !self.eat("}") {
            self.parse_property_into(&mut out)?
        }
        Ok(out)
    }
    fn timeline_body(&mut self) -> AuraliaResult<(Vec<TimelineItemAst>, Vec<TempoSegment>)> {
        self.expect("{")?;
        let mut items = Vec::new();
        let mut bpm = 120.0_f64;
        let mut numerator = 4_u32;
        let mut denominator = 4_u32;
        let mut track = 0_u32;
        let mut insertion_serial = 0_u64;
        while !self.eat("}") {
            if self.eat("tempo") {
                bpm = self.number_f32()? as f64;
                if !bpm.is_finite() || bpm <= 0.0 {
                    return Err(AuraliaError::Source {
                        code: "AUR1290",
                        message: "timeline tempo must be finite and positive".into(),
                    });
                }
                self.expect(";")?;
                continue;
            }
            if self.eat("time_signature") {
                numerator = self.number_u32()?;
                self.expect("/")?;
                denominator = self.number_u32()?;
                if numerator == 0 || denominator == 0 || !denominator.is_power_of_two() {
                    return Err(AuraliaError::Source {
                        code: "AUR1291",
                        message:
                            "timeline time signature requires a positive power-of-two denominator"
                                .into(),
                    });
                }
                self.expect(";")?;
                continue;
            }
            self.expect("track")?;
            let _track_name = self.ident()?;
            self.expect("{")?;
            while !self.eat("}") {
                let kind = self
                    .peek()
                    .map(|token| token.text.as_str())
                    .ok_or_else(|| self.expected("timeline item"))?;
                if matches!(
                    kind,
                    "play"
                        | "audio"
                        | "random"
                        | "sequence"
                        | "layer"
                        | "switch"
                        | "blend"
                        | "scatter"
                        | "external"
                        | "timeline"
                ) {
                    let expression = self.expression()?;
                    self.expect("at")?;
                    let start = parse_time_tick(&self.scalar_token()?)?;
                    let duration = if self.eat("duration") {
                        parse_time_tick(&self.scalar_token()?)?
                    } else {
                        TimeTick(0)
                    };
                    self.expect(";")?;
                    items.push(TimelineItemAst {
                        start,
                        duration,
                        track,
                        kind: TimelineItemAstKind::Play(expression),
                        insertion_serial,
                    });
                    insertion_serial = insertion_serial.saturating_add(1);
                    continue;
                }
                let item_kind = self.ident()?;
                if !matches!(item_kind.as_str(), "marker" | "callback" | "trigger") {
                    return Err(AuraliaError::Source {
                        code: "AUR1292",
                        message: format!("unknown timeline item {item_kind}"),
                    });
                }
                let id = self.timeline_label_id()?;
                self.expect("at")?;
                let start = parse_time_tick(&self.scalar_token()?)?;
                let kind = match item_kind.as_str() {
                    "marker" => TimelineItemAstKind::Marker(id),
                    "callback" => TimelineItemAstKind::Action(ActionAst::EmitCallback(id)),
                    "trigger" => TimelineItemAstKind::Action(ActionAst::Trigger(id)),
                    _ => unreachable!(),
                };
                items.push(TimelineItemAst {
                    start,
                    duration: TimeTick(0),
                    track,
                    kind,
                    insertion_serial,
                });
                insertion_serial = insertion_serial.saturating_add(1);
                if self.eat("{") {
                    if item_kind != "marker" {
                        return Err(AuraliaError::Source {
                            code: "AUR1293",
                            message: "only timeline markers may contain action blocks".into(),
                        });
                    }
                    while !self.eat("}") {
                        self.expect("action")?;
                        let kind = self.timeline_action()?;
                        self.expect(";")?;
                        items.push(TimelineItemAst {
                            start,
                            duration: TimeTick(0),
                            track,
                            kind,
                            insertion_serial,
                        });
                        insertion_serial = insertion_serial.saturating_add(1);
                    }
                } else {
                    self.expect(";")?;
                }
            }
            track = track.checked_add(1).ok_or_else(|| AuraliaError::Source {
                code: "AUR1295",
                message: "too many timeline tracks".into(),
            })?;
        }
        items.sort_by_key(|item| (item.start.0, item.track, item.insertion_serial));
        Ok((
            items,
            vec![TempoSegment {
                start: TimeTick(0),
                bpm,
                numerator,
                denominator,
            }],
        ))
    }
    fn timeline_action(&mut self) -> AuraliaResult<TimelineItemAstKind> {
        let action = self.ident()?;
        Ok(match action.as_str() {
            "callback" => {
                TimelineItemAstKind::Action(ActionAst::EmitCallback(self.timeline_label_id()?))
            }
            "trigger" => TimelineItemAstKind::Action(ActionAst::Trigger(self.timeline_label_id()?)),
            "play" => TimelineItemAstKind::PlayEvent(self.qualified()?),
            "stop" => {
                let target = self.qualified()?;
                let fade = if self.eat("fade") {
                    parse_time_tick(&self.scalar_token()?)?
                } else {
                    TimeTick(0)
                };
                TimelineItemAstKind::Action(ActionAst::Stop { target, fade })
            }
            "pause" => TimelineItemAstKind::Action(ActionAst::Pause(self.qualified()?)),
            "resume" => TimelineItemAstKind::Action(ActionAst::Resume(self.qualified()?)),
            "set_parameter" | "parameter" => {
                let target = self.qualified()?;
                self.eat("=");
                TimelineItemAstKind::Action(ActionAst::SetParameter {
                    target,
                    value: self.number_f32()?,
                })
            }
            "ramp_parameter" | "ramp" => {
                let target = self.qualified()?;
                if !self.eat("to") {
                    self.eat("=");
                }
                let value = self.number_f32()?;
                if !self.eat("over") && !self.eat("duration") {
                    return Err(AuraliaError::Source {
                        code: "AUR1294",
                        message: "parameter ramp requires 'over <time>'".into(),
                    });
                }
                TimelineItemAstKind::Action(ActionAst::RampParameter {
                    target,
                    value,
                    duration: parse_time_tick(&self.scalar_token()?)?,
                })
            }
            "set_state" | "state" => {
                let target = self.qualified()?;
                self.eat("=");
                TimelineItemAstKind::Action(ActionAst::SetState {
                    target,
                    value: self.scalar_token()?,
                })
            }
            "set_switch" | "switch" => {
                let target = self.qualified()?;
                self.eat("=");
                TimelineItemAstKind::Action(ActionAst::SetSwitch {
                    target,
                    value: self.scalar_token()?,
                })
            }
            "apply_snapshot" => {
                let target = self.qualified()?;
                let mut weight = 1.0;
                let mut fade = TimeTick(0);
                if self.eat("weight") {
                    weight = self.number_f32()?;
                }
                if self.eat("fade") {
                    fade = parse_time_tick(&self.scalar_token()?)?;
                }
                TimelineItemAstKind::Action(ActionAst::ApplySnapshot {
                    target,
                    weight,
                    fade,
                })
            }
            "release_snapshot" => {
                let target = self.qualified()?;
                let fade = if self.eat("fade") {
                    parse_time_tick(&self.scalar_token()?)?
                } else {
                    TimeTick(0)
                };
                TimelineItemAstKind::Action(ActionAst::ReleaseSnapshot { target, fade })
            }
            other => {
                return Err(AuraliaError::Source {
                    code: "AUR1294",
                    message: format!("unsupported marker action {other}"),
                });
            }
        })
    }
    fn timeline_label_id(&mut self) -> AuraliaResult<u32> {
        let label = if self.peek().is_some_and(|token| token.text.starts_with('"')) {
            self.string()?
        } else {
            self.scalar_token()?
        };
        if let Ok(value) = label.parse::<u32>() {
            return Ok(value);
        }
        let digest = Sha256::digest(label.as_bytes());
        Ok(u32::from_le_bytes(
            digest[..4].try_into().expect("four bytes"),
        ))
    }
    fn mixer_buses(&mut self) -> AuraliaResult<Vec<BusAst>> {
        self.expect("{")?;
        let mut buses = Vec::new();
        while !self.eat("}") {
            let attrs = self.attributes()?;
            self.expect("bus")?;
            self.parse_bus(attrs, None, String::new(), &mut buses)?
        }
        Ok(buses)
    }
    fn parse_bus(
        &mut self,
        attrs: Attrs,
        parent: Option<String>,
        prefix: String,
        out: &mut Vec<BusAst>,
    ) -> AuraliaResult<()> {
        let name = self.ident()?;
        let path = if prefix.is_empty() {
            name.clone()
        } else {
            format!("{prefix}::{name}")
        };
        if self.eat(";") {
            out.push(BusAst {
                attrs,
                name,
                path,
                parent,
                properties: BTreeMap::new(),
            });
            return Ok(());
        }
        self.expect("{")?;
        let mut properties = BTreeMap::new();
        let record_index = out.len();
        out.push(BusAst {
            attrs: attrs.clone(),
            name: name.clone(),
            path: path.clone(),
            parent: parent.clone(),
            properties: BTreeMap::new(),
        });
        while !self.eat("}") {
            if self.at("@") || self.at("bus") {
                let child_attrs = self.attributes()?;
                self.expect("bus")?;
                self.parse_bus(child_attrs, Some(path.clone()), path.clone(), out)?
            } else {
                self.parse_property_into(&mut properties)?
            }
        }
        out[record_index].properties = properties;
        Ok(())
    }
    fn control_body(
        &mut self,
        kind: ControlKind,
    ) -> AuraliaResult<(
        ControlValueType,
        ControlValue,
        Option<f32>,
        Option<f32>,
        Vec<String>,
    )> {
        let type_name = if self.eat(":") {
            self.ident()?
        } else if matches!(kind, ControlKind::Parameter) {
            "f32".into()
        } else {
            "enum".into()
        };
        let value_type = match type_name.to_ascii_lowercase().as_str() {
            "f32" | "float" => ControlValueType::F32,
            "i32" | "int" => ControlValueType::I32,
            "bool" => ControlValueType::Bool,
            "enum" => ControlValueType::Enum,
            _ => {
                return Err(AuraliaError::Source {
                    code: "AUR1221",
                    message: format!("unsupported control type {type_name}"),
                });
            }
        };
        self.expect("{")?;
        let mut enum_values = Vec::new();
        let mut default_token = None;
        let mut min = None;
        let mut max = None;
        while !self.eat("}") {
            let field = self.ident()?;
            match field.as_str() {
                "default" => {
                    default_token = Some(self.scalar_token()?);
                    self.expect(";")?
                }
                "min" => {
                    min = Some(self.number_f32()?);
                    self.expect(";")?
                }
                "max" => {
                    max = Some(self.number_f32()?);
                    self.expect(";")?
                }
                _ if value_type == ControlValueType::Enum => {
                    enum_values.push(field);
                    self.eat(",");
                    self.eat(";");
                }
                _ => {
                    return Err(AuraliaError::Source {
                        code: "AUR1222",
                        message: format!("unknown control field {field}"),
                    });
                }
            }
        }
        let default = match value_type {
            ControlValueType::F32 => ControlValue::F32(
                default_token
                    .as_deref()
                    .map(parse_number_prefix)
                    .transpose()?
                    .unwrap_or(0.0),
            ),
            ControlValueType::I32 => ControlValue::I32(
                default_token
                    .as_deref()
                    .map(parse_number_prefix)
                    .transpose()?
                    .unwrap_or(0),
            ),
            ControlValueType::Bool => ControlValue::Bool(
                default_token
                    .as_deref()
                    .map_or(false, |value| value == "true"),
            ),
            ControlValueType::Enum => {
                let index = default_token
                    .as_ref()
                    .and_then(|value| enum_values.iter().position(|entry| entry == value))
                    .unwrap_or(0);
                ControlValue::Enum(index as u32)
            }
        };
        if value_type == ControlValueType::Enum && enum_values.is_empty() {
            return Err(AuraliaError::Source {
                code: "AUR1223",
                message: "enum control requires at least one value".into(),
            });
        }
        Ok((value_type, default, min, max, enum_values))
    }
    fn attenuation_body(&mut self) -> AuraliaResult<AttenuationAst> {
        self.expect("{")?;
        let mut out = AttenuationAst::default();
        while !self.eat("}") {
            let field = self.ident()?;
            match field.as_str() {
                "min_distance" => {
                    out.min_distance_mm = Some(parse_distance_mm(&self.scalar_token()?)?);
                    self.expect(";")?;
                }
                "max_distance" => {
                    out.max_distance_mm = Some(parse_distance_mm(&self.scalar_token()?)?);
                    self.expect(";")?;
                }
                "curve" => {
                    let curve_name = self.ident()?;
                    self.expect("{")?;
                    let mut interpolation = Interpolation::Linear;
                    while !self.eat("}") {
                        if self.eat("interpolation") {
                            interpolation = match self.ident()?.as_str() {
                                "Linear" => Interpolation::Linear,
                                "Step" => Interpolation::Step,
                                other => {
                                    return Err(AuraliaError::Source {
                                        code: "AUR1253",
                                        message: format!("invalid curve interpolation {other}"),
                                    });
                                }
                            };
                            self.expect(";")?;
                            continue;
                        }
                        let distance = parse_distance_mm(&self.scalar_token()?)?;
                        self.expect("=")?;
                        self.expect(">")?;
                        let value = self.scalar_token()?;
                        match curve_name.to_ascii_lowercase().as_str() {
                            "gain" => out.gain.push(CurvePointQ8 {
                                distance_mm: distance,
                                value_q8: parse_db_q8(&value)?,
                            }),
                            "lpf" | "lpf_hz" => out.lpf_hz.push((distance, parse_hz(&value)?)),
                            "hpf" | "hpf_hz" => out.hpf_hz.push((distance, parse_hz(&value)?)),
                            "spread" => out.spread.push((distance, parse_scalar(&value, "%")?)),
                            "reverbsend" | "reverb_send" => out.reverb_send.push(CurvePointQ8 {
                                distance_mm: distance,
                                value_q8: parse_db_q8(&value)?,
                            }),
                            "priorityoffset" | "priority_offset" => {
                                let parsed: f32 = parse_number_prefix(&value)?;
                                if parsed.fract() != 0.0
                                    || parsed < i16::MIN as f32
                                    || parsed > i16::MAX as f32
                                {
                                    return Err(AuraliaError::Source {
                                        code: "AUR1254",
                                        message: "priority offset curve value must be i16".into(),
                                    });
                                }
                                out.priority_offset.push((distance, parsed as i16));
                            }
                            other => {
                                return Err(AuraliaError::Source {
                                    code: "AUR1255",
                                    message: format!("unknown attenuation curve {other}"),
                                });
                            }
                        }
                        self.expect(";")?;
                    }
                    // Q8 curves carry interpolation directly; the optional scalar
                    // curves are linear in Core v1.
                    if interpolation == Interpolation::Step {
                        match curve_name.to_ascii_lowercase().as_str() {
                            "gain" | "reverbsend" | "reverb_send" => {}
                            _ => {
                                return Err(AuraliaError::Source {
                                    code: "AUR1256",
                                    message: "Step is supported only by Q8 curves".into(),
                                });
                            }
                        }
                    }
                    match curve_name.to_ascii_lowercase().as_str() {
                        "gain" => out.gain_interpolation = Some(interpolation),
                        "reverbsend" | "reverb_send" => {
                            out.reverb_interpolation = Some(interpolation)
                        }
                        _ => {}
                    }
                }
                other => {
                    return Err(AuraliaError::Source {
                        code: "AUR1257",
                        message: format!("unknown attenuation field {other}"),
                    });
                }
            }
        }
        Ok(out)
    }
    fn parse_property_into(&mut self, out: &mut PropertySet) -> AuraliaResult<()> {
        let name = self.ident()?;
        let id = PropertyRegistry::core()
            .id_by_name(&canonical_property_name(&name))
            .ok_or_else(|| AuraliaError::Source {
                code: "AUR1203",
                message: format!("unknown property {name}"),
            })?;
        let descriptor = PropertyRegistry::core().get(id).expect("registry");
        let token = self.scalar_token()?;
        let value = parse_property_value(
            descriptor.value_type.as_str(),
            descriptor.unit.as_deref(),
            &token,
        )?;
        self.expect(";")?;
        out.insert(id, PropertyRegistry::core().validate_value(id, &value)?);
        Ok(())
    }
    fn expression(&mut self) -> AuraliaResult<Expr> {
        match self.ident()?.as_str() {
            "play" => {
                let q = self.qualified()?;
                let props = if self.at("{") {
                    self.property_block()?
                } else {
                    BTreeMap::new()
                };
                Ok(Expr::Play(q, props))
            }
            "audio" => {
                let path = self.string()?;
                let props = if self.at("{") {
                    self.property_block()?
                } else {
                    BTreeMap::new()
                };
                Ok(Expr::InlineAudio(path, props))
            }
            "external" => {
                let name = self.qualified()?;
                let mut properties = BTreeMap::new();
                let mut missing_policy = MissingPolicy::FailEvent;
                let mut timeout = TimeTick(0);
                let mut fallback = None;
                if self.eat("{") {
                    while !self.eat("}") {
                        if self.eat("missing_policy") {
                            missing_policy = match self.ident()?.as_str() {
                                "FailEvent" => MissingPolicy::FailEvent,
                                "SkipSource" => MissingPolicy::SkipSource,
                                "UseFallback" => MissingPolicy::UseFallback,
                                "Wait" => MissingPolicy::Wait,
                                other => {
                                    return Err(AuraliaError::Source {
                                        code: "AUR1280",
                                        message: format!("unknown external missing policy {other}"),
                                    });
                                }
                            };
                            self.expect(";")?;
                        } else if self.eat("timeout") {
                            timeout = parse_time_tick(&self.scalar_token()?)?;
                            self.expect(";")?;
                        } else if self.eat("fallback") {
                            if fallback.is_some() {
                                return Err(AuraliaError::Source {
                                    code: "AUR1281",
                                    message: "external fallback may only be declared once".into(),
                                });
                            }
                            fallback = Some(Box::new(self.expression()?));
                            self.expect(";")?;
                        } else {
                            self.parse_property_into(&mut properties)?;
                        }
                    }
                }
                if missing_policy == MissingPolicy::Wait && timeout.0 == 0 {
                    return Err(AuraliaError::Source {
                        code: "AUR1282",
                        message: "external Wait requires a finite non-zero timeout".into(),
                    });
                }
                if missing_policy == MissingPolicy::UseFallback && fallback.is_none() {
                    return Err(AuraliaError::Source {
                        code: "AUR1283",
                        message: "external UseFallback requires a fallback expression".into(),
                    });
                }
                if missing_policy != MissingPolicy::UseFallback && fallback.is_some() {
                    return Err(AuraliaError::Source {
                        code: "AUR1284",
                        message: "external fallback requires missing_policy UseFallback".into(),
                    });
                }
                if missing_policy != MissingPolicy::Wait && timeout.0 != 0 {
                    return Err(AuraliaError::Source {
                        code: "AUR1285",
                        message: "external timeout is only valid with missing_policy Wait".into(),
                    });
                }
                Ok(Expr::External {
                    name,
                    properties,
                    missing_policy,
                    timeout,
                    fallback,
                })
            }
            "timeline" => {
                let reference = self.qualified()?;
                let properties = if self.at("{") {
                    self.property_block()?
                } else {
                    BTreeMap::new()
                };
                Ok(Expr::Timeline(reference, properties))
            }
            "scatter" => {
                self.expect("{")?;
                let mut source = None;
                let mut max_simultaneous = 1;
                while !self.eat("}") {
                    if self.eat("source") {
                        source = Some(Box::new(self.expression()?));
                        self.expect(";")?;
                    } else if self.eat("max_simultaneous") {
                        max_simultaneous = self.number_u32()?;
                        self.expect(";")?;
                    } else {
                        return Err(AuraliaError::Source {
                            code: "AUR1247",
                            message: "scatter expects source/max_simultaneous".into(),
                        });
                    }
                }
                Ok(Expr::Scatter {
                    source: source.ok_or_else(|| AuraliaError::Source {
                        code: "AUR1248",
                        message: "scatter requires source".into(),
                    })?,
                    max_simultaneous,
                })
            }
            "layer" => {
                self.expect("{")?;
                let mut v = Vec::new();
                while !self.eat("}") {
                    v.push(self.expression()?);
                    self.expect(";")?
                }
                Ok(Expr::Layer(v))
            }
            "sequence" => {
                self.expect("{")?;
                let mut v = Vec::new();
                while !self.eat("}") {
                    v.push(self.expression()?);
                    self.expect(";")?
                }
                Ok(Expr::Sequence(v))
            }
            "random" => {
                self.expect("{")?;
                let mut children = Vec::new();
                let mut avoid_last = 0;
                let mut shuffle = false;
                while !self.eat("}") {
                    if self.at("avoid_last") {
                        self.pos += 1;
                        avoid_last = self.number_u32()?;
                        self.expect(";")?
                    } else if self.at("mode") {
                        self.pos += 1;
                        shuffle = self.ident()? == "ShuffleBag";
                        self.expect(";")?
                    } else {
                        let child = self.expression()?;
                        let weight = if self.eat("weight") {
                            self.number_f32()?
                        } else {
                            1.0
                        };
                        self.expect(";")?;
                        children.push((child, weight))
                    }
                }
                Ok(Expr::Random {
                    children,
                    avoid_last,
                    shuffle,
                })
            }
            "switch" => {
                let control = self.qualified()?;
                self.expect("{")?;
                let mut cases = Vec::new();
                while !self.eat("}") {
                    let key = self.ident()?;
                    self.expect("=")?;
                    self.expect(">")?;
                    let expr = self.expression()?;
                    self.expect(";")?;
                    cases.push((key, expr))
                }
                Ok(Expr::Switch { control, cases })
            }
            "blend" => {
                let parameter = self.qualified()?;
                self.expect("{")?;
                let mut points = Vec::new();
                let mut curve = BlendCurve::Linear;
                let mut release = TimeTick(5_000_000);
                while !self.eat("}") {
                    if self.eat("curve") {
                        curve = match self.ident()?.as_str() {
                            "Linear" => BlendCurve::Linear,
                            "EqualPower" => BlendCurve::EqualPower,
                            other => {
                                return Err(AuraliaError::Source {
                                    code: "AUR1249",
                                    message: format!("invalid Blend curve {other}"),
                                });
                            }
                        };
                        self.expect(";")?
                    } else if self.eat("release") {
                        release = parse_time_tick(&self.scalar_token()?)?;
                        self.expect(";")?
                    } else {
                        let x = self.number_f32()?;
                        self.expect("=")?;
                        self.expect(">")?;
                        let expr = self.expression()?;
                        self.expect(";")?;
                        points.push((x, expr))
                    }
                }
                Ok(Expr::Blend {
                    parameter,
                    curve,
                    release,
                    points,
                })
            }
            other => Err(AuraliaError::Source {
                code: "AUR1204",
                message: format!("unsupported playable expression {other}"),
            }),
        }
    }
    fn scalar_token(&mut self) -> AuraliaResult<String> {
        let mut token = String::new();
        if self.eat("-") {
            token.push('-')
        }
        let value = self
            .peek()
            .ok_or_else(|| self.expected("value"))?
            .text
            .clone();
        self.pos += 1;
        token.push_str(&value);
        if self.eat("%") {
            token.push('%')
        }
        Ok(token)
    }
    fn number_f32(&mut self) -> AuraliaResult<f32> {
        let t = self.scalar_token()?;
        parse_number_prefix(&t)
    }
    fn number_u32(&mut self) -> AuraliaResult<u32> {
        let v = self.number_f32()?;
        if v < 0.0 || v.fract() != 0.0 {
            return Err(AuraliaError::Source {
                code: "AUR1205",
                message: "expected non-negative integer".into(),
            });
        }
        Ok(v as u32)
    }
    fn skip_balanced_statement(&mut self) -> AuraliaResult<()> {
        while !self.eof() && !self.at("{") {
            self.pos += 1
        }
        if self.eof() {
            return Err(self.expected("{"));
        }
        self.skip_declaration_tail()
    }
    fn skip_declaration_tail(&mut self) -> AuraliaResult<()> {
        if self.eat("{") {
            let mut depth = 1;
            while depth > 0 {
                let t = self.peek().ok_or_else(|| self.expected("}"))?.text.clone();
                self.pos += 1;
                if t == "{" {
                    depth += 1
                } else if t == "}" {
                    depth -= 1
                }
            }
        } else {
            while !self.eof() && !self.eat(";") {
                self.pos += 1
            }
        }
        Ok(())
    }
}
fn is_ident(s: &str) -> bool {
    let mut c = s.chars();
    c.next().is_some_and(|v| v == '_' || v.is_alphabetic())
        && c.all(|v| v == '_' || v.is_alphanumeric())
}
fn canonical_property_name(name: &str) -> String {
    name.split('_')
        .map(|s| {
            let mut c = s.chars();
            c.next().map_or(String::new(), |h| {
                h.to_uppercase().collect::<String>() + c.as_str()
            })
        })
        .collect()
}
fn parse_limit_policy(name: &str) -> AuraliaResult<LimitPolicy> {
    Ok(match name {
        "RejectNew" => LimitPolicy::RejectNew,
        "StopOldest" => LimitPolicy::StopOldest,
        "StopQuietest" => LimitPolicy::StopQuietest,
        "StopLowestPriority" => LimitPolicy::StopLowestPriority,
        "VirtualizeVictim" => LimitPolicy::VirtualizeVictim,
        "VirtualizeNew" => LimitPolicy::VirtualizeNew,
        _ => {
            return Err(AuraliaError::Source {
                code: "AUR1229",
                message: format!("unknown limit policy {name}"),
            });
        }
    })
}
fn parse_number_prefix<T: FromStr>(token: &str) -> AuraliaResult<T> {
    let end = token
        .char_indices()
        .find(|(_, c)| c.is_alphabetic() || *c == '%')
        .map_or(token.len(), |(i, _)| i);
    token[..end]
        .replace('_', "")
        .parse()
        .map_err(|_| AuraliaError::Source {
            code: "AUR1206",
            message: format!("invalid numeric literal {token}"),
        })
}
fn parse_time_tick(token: &str) -> AuraliaResult<TimeTick> {
    let value: f64 = parse_number_prefix(token)?;
    if !value.is_finite() || value < 0.0 {
        return Err(AuraliaError::Source {
            code: "AUR1250",
            message: "time value must be finite and non-negative".into(),
        });
    }
    let ticks = if token.ends_with("ms") {
        value * 1_000_000.0
    } else if token.ends_with('s') {
        value * 1_000_000_000.0
    } else {
        return Err(AuraliaError::Source {
            code: "AUR1251",
            message: "time value requires ms or s unit".into(),
        });
    };
    if ticks > u64::MAX as f64 {
        return Err(AuraliaError::Source {
            code: "AUR1252",
            message: "time value overflows TimeTick".into(),
        });
    }
    Ok(TimeTick(ticks.round() as u64))
}
fn parse_distance_mm(token: &str) -> AuraliaResult<u32> {
    let value: f64 = parse_number_prefix(token)?;
    let millimeters = if token.ends_with("mm") {
        value
    } else if token.ends_with('m') {
        value * 1000.0
    } else {
        return Err(AuraliaError::Source {
            code: "AUR1258",
            message: "distance requires m or mm unit".into(),
        });
    };
    if !millimeters.is_finite() || millimeters < 0.0 || millimeters > u32::MAX as f64 {
        return Err(AuraliaError::Source {
            code: "AUR1259",
            message: "distance is outside u32 millimeter range".into(),
        });
    }
    Ok(millimeters.round() as u32)
}
fn parse_db_q8(token: &str) -> AuraliaResult<i32> {
    if !token.to_ascii_lowercase().ends_with("db") {
        return Err(AuraliaError::Source {
            code: "AUR1260",
            message: "gain curve value requires dB unit".into(),
        });
    }
    let value: f64 = parse_number_prefix(token)?;
    let q8 = value * 256.0;
    if !q8.is_finite() || q8 < i32::MIN as f64 || q8 > i32::MAX as f64 {
        return Err(AuraliaError::Source {
            code: "AUR1261",
            message: "dB value is outside Q8 range".into(),
        });
    }
    Ok(q8.round() as i32)
}
fn parse_hz(token: &str) -> AuraliaResult<f32> {
    let value: f32 = parse_number_prefix(token)?;
    let hz = if token.to_ascii_lowercase().ends_with("khz") {
        value * 1000.0
    } else if token.to_ascii_lowercase().ends_with("hz") {
        value
    } else {
        return Err(AuraliaError::Source {
            code: "AUR1262",
            message: "filter curve value requires Hz or kHz unit".into(),
        });
    };
    if !hz.is_finite() || hz < 0.0 {
        return Err(AuraliaError::Source {
            code: "AUR1263",
            message: "frequency must be finite and non-negative".into(),
        });
    }
    Ok(hz)
}
fn parse_scalar(token: &str, suffix: &str) -> AuraliaResult<f32> {
    if !token.ends_with(suffix) {
        return Err(AuraliaError::Source {
            code: "AUR1264",
            message: format!("value requires {suffix} unit"),
        });
    }
    let value: f32 = parse_number_prefix(token)?;
    if !value.is_finite() {
        return Err(AuraliaError::Source {
            code: "AUR1265",
            message: "curve value must be finite".into(),
        });
    }
    Ok(value)
}
fn validate_scalar_curve<T>(curve: &Option<Vec<(u32, T)>>, name: &str) -> AuraliaResult<()> {
    if curve.as_ref().is_some_and(|points| {
        points.is_empty() || points.windows(2).any(|pair| pair[0].0 >= pair[1].0)
    }) {
        return Err(AuraliaError::Source {
            code: "AUR1269",
            message: format!("{name} curve distances must increase strictly"),
        });
    }
    Ok(())
}
fn parse_property_value(
    kind: &str,
    unit: Option<&str>,
    token: &str,
) -> AuraliaResult<PropertyValue> {
    Ok(match kind {
        "f32" => {
            let mut v: f32 = parse_number_prefix(token)?;
            if token.ends_with('%') && unit == Some("st") {
                let ratio = 1.0 + v / 100.0;
                v = 12.0 * ratio.log2()
            }
            PropertyValue::F32(v)
        }
        "u32" => PropertyValue::U32(parse_number_prefix(token)?),
        "i32" => PropertyValue::I32(parse_number_prefix(token)?),
        "bool" => PropertyValue::Bool(match token {
            "true" => true,
            "false" => false,
            _ => {
                return Err(AuraliaError::Source {
                    code: "AUR1207",
                    message: "invalid bool".into(),
                });
            }
        }),
        "enum" => PropertyValue::Enum(token.to_owned()),
        "TimeTick" => {
            let v: f64 = parse_number_prefix(token)?;
            let ticks = if token.ends_with("ms") {
                v * 1_000_000.0
            } else if token.ends_with('s') {
                v * 1_000_000_000.0
            } else {
                v
            };
            PropertyValue::TimeTick(TimeTick(ticks.round() as u64))
        }
        "ResourceId" => PropertyValue::ResourceId(ResourceId::from_str(token)?),
        "ResourceIdList" => PropertyValue::ResourceIdList(Vec::new()),
        _ => {
            return Err(AuraliaError::Source {
                code: "AUR1208",
                message: format!("unsupported property type {kind}"),
            });
        }
    })
}

fn lower(
    root: &Path,
    manifest: &ProjectManifest,
    namespace: ProjectNamespaceId,
    units: Vec<Unit>,
    provider: &dyn crate::source_provider::SourceProvider,
) -> AuraliaResult<CompileOutput> {
    let mut program = Program::default();
    program.presentation_metadata.title = manifest.project.name.clone();
    program.property_sets.push(BTreeMap::new());
    let mut decls: BTreeMap<String, (usize, usize)> = BTreeMap::new();
    for (ui, u) in units.iter().enumerate() {
        for (di, d) in u.declarations.iter().enumerate() {
            let name = decl_name(d);
            if !name.is_empty() {
                let q = qualify(&u.domain, &u.mount, name);
                if decls.insert(q.clone(), (ui, di)).is_some() {
                    return Err(AuraliaError::Source {
                        code: "AUR1210",
                        message: format!("duplicate symbol {q}"),
                    });
                }
            }
        }
    }
    let mut media_by_path = BTreeMap::new();
    let mut audio_nodes = BTreeMap::new();
    let mut inline_nodes = BTreeMap::new();
    let mut source_spans = BTreeMap::new();
    let mut ids = BTreeSet::new();
    let mut plugin_modules = Vec::new();
    let mut midi_streams = Vec::new();
    let mut bus_indices = BTreeMap::new();
    for unit in &units {
        for declaration in &unit.declarations {
            let Decl::Plugin {
                attrs,
                name,
                path,
                span,
            } = declaration
            else {
                continue;
            };
            let plugin_id = resource_for(namespace, ObjectKind::Plugin, attrs, name)?;
            if !ids.insert(plugin_id) {
                return Err(AuraliaError::Source {
                    code: "AUR1211",
                    message: format!("duplicate plugin identity {name}"),
                });
            }
            let bundle_path = resolve_plugin_bundle(root, manifest, path)?;
            let bundle = import_bundle(&bundle_path)?;
            let (mut plugin, module) = bundle.normalized_parts();
            plugin.resource_id = plugin_id;
            plugin.name = name.clone();
            if !plugin_modules
                .iter()
                .any(|existing: &PluginModule| existing.resource_id == module.resource_id)
            {
                plugin_modules.push(module);
            }
            program.plugins.push(plugin);
            source_spans.insert(plugin_id, span_record(unit, attrs, name, *span));
            push_presentation(&mut program, plugin_id, attrs, name);
        }
    }
    for unit in &units {
        for declaration in &unit.declarations {
            let Decl::Midi {
                attrs,
                name,
                path,
                span,
            } = declaration
            else {
                continue;
            };
            if !path.ends_with(".aem.json") {
                return Err(AuraliaError::Source {
                    code: "AURM101",
                    message: format!("midi {name} source must end with .aem.json"),
                });
            }
            let id = resource_for(namespace, ObjectKind::Midi, attrs, name)?;
            if !ids.insert(id) {
                return Err(AuraliaError::Source {
                    code: "AUR1211",
                    message: format!("duplicate MIDI identity {name}"),
                });
            }
            let source_path = manifest.resolve_media(root, path)?;
            let mut source: MidiSource = serde_json::from_slice(&provider.read(&source_path)?)?;
            source.validate_and_sort()?;
            midi_streams.push(CompiledMidiStream {
                resource_id: id,
                source_path,
                source,
            });
            source_spans.insert(id, span_record(unit, attrs, name, *span));
            push_presentation(&mut program, id, attrs, name);
        }
    }
    for unit in &units {
        for declaration in &unit.declarations {
            if let Decl::Timeline {
                attrs,
                name,
                tempo,
                span,
                ..
            } = declaration
            {
                let id = resource_for(namespace, ObjectKind::Timeline, attrs, name)?;
                if !ids.insert(id) {
                    return Err(AuraliaError::Source {
                        code: "AUR1211",
                        message: format!("duplicate timeline identity {name}"),
                    });
                }
                program.timelines.push(Timeline {
                    resource_id: id,
                    items: Vec::new(),
                    tempo: tempo.clone(),
                    flags: 0,
                });
                source_spans.insert(id, span_record(unit, attrs, name, *span));
                push_presentation(&mut program, id, attrs, name);
            }
        }
    }
    let mixers: Vec<_> = units
        .iter()
        .flat_map(|unit| {
            unit.declarations.iter().filter_map(move |declaration| {
                if let Decl::Mixer {
                    attrs,
                    name,
                    buses,
                    span,
                } = declaration
                {
                    Some((unit, attrs, name, buses, span))
                } else {
                    None
                }
            })
        })
        .collect();
    if mixers.len() > 1 {
        return Err(AuraliaError::Source {
            code: "AUR1231",
            message: "only one project Mixer declaration is allowed".into(),
        });
    }
    if let Some((unit, _attrs, _name, buses, _span)) = mixers.first() {
        for bus in *buses {
            let id = resource_for(namespace, ObjectKind::Bus, &bus.attrs, &bus.name)?;
            if !ids.insert(id) {
                return Err(AuraliaError::Source {
                    code: "AUR1211",
                    message: format!("duplicate bus identity {}", bus.name),
                });
            }
            let parent = if let Some(parent) = &bus.parent {
                *bus_indices
                    .get(parent)
                    .ok_or_else(|| AuraliaError::Source {
                        code: "AUR1232",
                        message: format!("bus parent {parent} was not lowered"),
                    })?
            } else {
                BusIndex::INVALID
            };
            let index = BusIndex(program.buses.len() as u32);
            let property_set = intern_props(&mut program, bus.properties.clone());
            program.buses.push(BusDefinition {
                resource_id: id,
                name: bus.name.clone(),
                parent,
                property_set,
                dsp_graph: DspGraphIndex::INVALID,
                sends: Vec::new(),
                is_master: bus.parent.is_none() && bus.name == "Master",
            });
            bus_indices.insert(bus.path.clone(), index);
            bus_indices.insert(qualify(&unit.domain, &unit.mount, &bus.path), index);
            push_presentation(&mut program, id, &bus.attrs, &bus.name);
        }
    } else {
        let master_id = synthetic_id(namespace, ObjectKind::Bus, "Mixer::Master");
        program.buses.push(BusDefinition {
            resource_id: master_id,
            name: "Master".into(),
            parent: BusIndex::INVALID,
            property_set: PropertySetIndex(0),
            dsp_graph: DspGraphIndex::INVALID,
            sends: vec![],
            is_master: true,
        });
        bus_indices.insert("Master".into(), BusIndex(0));
    }
    let mut category_indices = BTreeMap::new();
    for unit in &units {
        for declaration in &unit.declarations {
            if let Decl::Category {
                attrs,
                name,
                default_gain_db,
                priority_offset,
                limit,
                policy,
                span,
            } = declaration
            {
                let id = resource_for(namespace, ObjectKind::Category, attrs, name)?;
                if !ids.insert(id) {
                    return Err(AuraliaError::Source {
                        code: "AUR1211",
                        message: format!("duplicate AuthoringId/ResourceId for {name}"),
                    });
                }
                let index = CategoryIndex(program.categories.len() as u32);
                program.categories.push(CategoryDefinition {
                    resource_id: id,
                    name: name.clone(),
                    default_gain_db: *default_gain_db,
                    priority_offset: *priority_offset,
                    limit: *limit,
                    policy: *policy,
                });
                category_indices.insert(qualify(&unit.domain, &unit.mount, name), index);
                source_spans.insert(id, span_record(unit, attrs, name, *span));
                push_presentation(&mut program, id, attrs, name);
            }
        }
    }
    for unit in &units {
        for declaration in &unit.declarations {
            if let Decl::Control {
                attrs,
                name,
                kind,
                value_type,
                default,
                min,
                max,
                enum_values,
                span,
            } = declaration
            {
                let object_kind = match kind {
                    ControlKind::Parameter => ObjectKind::Parameter,
                    ControlKind::State => ObjectKind::State,
                    ControlKind::Switch => ObjectKind::Switch,
                };
                let id = resource_for(namespace, object_kind, attrs, name)?;
                if !ids.insert(id) {
                    return Err(AuraliaError::Source {
                        code: "AUR1211",
                        message: format!("duplicate AuthoringId/ResourceId for {name}"),
                    });
                }
                program.controls.push(ControlDefinition {
                    resource_id: id,
                    name: name.clone(),
                    kind: *kind,
                    value_type: *value_type,
                    default: default.clone(),
                    min: *min,
                    max: *max,
                    enum_values: enum_values.clone(),
                    flags: 0,
                });
                source_spans.insert(id, span_record(unit, attrs, name, *span));
                push_presentation(&mut program, id, attrs, name);
            }
        }
    }
    for unit in &units {
        for declaration in &unit.declarations {
            if let Decl::Attenuation {
                attrs,
                name,
                value,
                span,
            } = declaration
            {
                let id = resource_for(namespace, ObjectKind::Attenuation, attrs, name)?;
                if !ids.insert(id) {
                    return Err(AuraliaError::Source {
                        code: "AUR1211",
                        message: format!("duplicate attenuation identity {name}"),
                    });
                }
                let min_distance_mm =
                    value.min_distance_mm.ok_or_else(|| AuraliaError::Source {
                        code: "AUR1266",
                        message: format!("attenuation {name} requires min_distance"),
                    })?;
                let max_distance_mm =
                    value.max_distance_mm.ok_or_else(|| AuraliaError::Source {
                        code: "AUR1267",
                        message: format!("attenuation {name} requires max_distance"),
                    })?;
                if value.gain.is_empty() {
                    return Err(AuraliaError::Source {
                        code: "AUR1268",
                        message: format!("attenuation {name} requires a Gain curve"),
                    });
                }
                let record = AttenuationRecord {
                    resource_id: id,
                    min_distance_mm,
                    max_distance_mm,
                    gain: CurveQ8 {
                        interpolation: value.gain_interpolation.unwrap_or(Interpolation::Linear),
                        points: value.gain.clone(),
                    },
                    lpf_hz: (!value.lpf_hz.is_empty()).then(|| value.lpf_hz.clone()),
                    hpf_hz: (!value.hpf_hz.is_empty()).then(|| value.hpf_hz.clone()),
                    spread: (!value.spread.is_empty()).then(|| value.spread.clone()),
                    reverb_send_q8: (!value.reverb_send.is_empty()).then(|| CurveQ8 {
                        interpolation: value.reverb_interpolation.unwrap_or(Interpolation::Linear),
                        points: value.reverb_send.clone(),
                    }),
                    priority_offset: (!value.priority_offset.is_empty())
                        .then(|| value.priority_offset.clone()),
                    cone: None,
                };
                record.validate()?;
                validate_scalar_curve(&record.lpf_hz, "LPF")?;
                validate_scalar_curve(&record.hpf_hz, "HPF")?;
                validate_scalar_curve(&record.spread, "Spread")?;
                validate_scalar_curve(&record.priority_offset, "PriorityOffset")?;
                if let Some(curve) = &record.reverb_send_q8 {
                    curve.validate()?;
                }
                program.attenuation.push(record);
                source_spans.insert(id, span_record(unit, attrs, name, *span));
                push_presentation(&mut program, id, attrs, name);
            }
        }
    }
    for unit in &units {
        for declaration in &unit.declarations {
            if let Decl::Snapshot {
                attrs,
                name,
                priority,
                singleton,
                targets,
                span,
            } = declaration
            {
                let id = resource_for(namespace, ObjectKind::Snapshot, attrs, name)?;
                if !ids.insert(id) {
                    return Err(AuraliaError::Source {
                        code: "AUR1211",
                        message: format!("duplicate snapshot identity {name}"),
                    });
                }
                let mut modifiers = Vec::new();
                for target in targets {
                    let q = resolve_reference(unit, &units, &target.target);
                    let resource_id = if let Some(index) = bus_indices
                        .get(&q)
                        .or_else(|| bus_indices.get(&target.target))
                    {
                        program.buses[index.0 as usize].resource_id
                    } else {
                        let &(ui, di) = decls.get(&q).ok_or_else(|| AuraliaError::Source {
                            code: "AUR1240",
                            message: format!("unresolved snapshot target {q}"),
                        })?;
                        declaration_resource(namespace, &units[ui].declarations[di])?
                    };
                    modifiers.push(SnapshotTarget {
                        resource_id,
                        property_or_parameter_id: u32::from(target.property),
                        modifier: target.modifier,
                    })
                }
                modifiers
                    .sort_by_key(|target| (target.resource_id, target.property_or_parameter_id));
                program.snapshots.push(SnapshotDefinition {
                    resource_id: id,
                    name: name.clone(),
                    priority: *priority,
                    singleton: *singleton,
                    modifiers,
                });
                source_spans.insert(id, span_record(unit, attrs, name, *span));
                push_presentation(&mut program, id, attrs, name);
            }
        }
    }
    for (ui, u) in units.iter().enumerate() {
        for (di, d) in u.declarations.iter().enumerate() {
            if let Decl::Audio {
                attrs,
                name,
                path,
                properties,
                span,
            } = d
            {
                let id = resource_for(namespace, ObjectKind::Audio, attrs, name)?;
                if !ids.insert(id) {
                    return Err(AuraliaError::Source {
                        code: "AUR1211",
                        message: format!("duplicate AuthoringId/ResourceId for {name}"),
                    });
                }
                let media_index = load_media(
                    root,
                    manifest,
                    path,
                    &mut program,
                    &mut media_by_path,
                    provider,
                )?;
                let prop = intern_props(&mut program, properties.clone());
                let idx = NodeIndex(program.nodes.len() as u32);
                program.nodes.push(Node {
                    kind: NodeKind::AudioSource,
                    flags: 0,
                    resource_index: ResourceIndex::INVALID,
                    stable_identity: id.0,
                    property_set: prop,
                    payload: NodePayload::AudioSource {
                        media: MediaDescriptorIndex(media_index as u32),
                        start_source_sample: 0,
                        end_source_sample: None,
                        loop_start: None,
                        loop_end: None,
                    },
                });
                audio_nodes.insert((ui, di), idx);
                source_spans.insert(id, span_record(u, attrs, name, *span));
                push_presentation(&mut program, id, attrs, name);
            }
        }
    }
    for unit in &units {
        for declaration in &unit.declarations {
            if let Decl::Localization {
                attrs,
                name,
                locale,
                entries,
                fallback,
                span,
            } = declaration
            {
                let id = resource_for(namespace, ObjectKind::Localization, attrs, name)?;
                if !ids.insert(id) {
                    return Err(AuraliaError::Source {
                        code: "AUR1211",
                        message: format!("duplicate localization identity {name}"),
                    });
                }
                let resolve_audio = |reference: &str| -> AuraliaResult<ResourceId> {
                    let qualified = resolve_reference(unit, &units, reference);
                    let &(unit_index, declaration_index) =
                        decls.get(&qualified).ok_or_else(|| AuraliaError::Source {
                            code: "AUR1244",
                            message: format!("unresolved localized Audio {qualified}"),
                        })?;
                    if !matches!(
                        units[unit_index].declarations[declaration_index],
                        Decl::Audio { .. }
                    ) {
                        return Err(AuraliaError::Source {
                            code: "AUR1245",
                            message: format!("localization target is not Audio: {qualified}"),
                        });
                    }
                    let node =
                        &program.nodes[audio_nodes[&(unit_index, declaration_index)].0 as usize];
                    let NodePayload::AudioSource { media, .. } = &node.payload else {
                        unreachable!("Audio declaration lowering")
                    };
                    Ok(program.media[media.0 as usize].resource_id)
                };
                let mut resolved = entries
                    .iter()
                    .map(|(logical, media)| Ok((resolve_audio(logical)?, resolve_audio(media)?)))
                    .collect::<AuraliaResult<Vec<_>>>()?;
                resolved.sort_by_key(|entry| entry.0);
                if resolved.windows(2).any(|pair| pair[0].0 == pair[1].0) {
                    return Err(AuraliaError::Source {
                        code: "AUR1246",
                        message: format!("duplicate localization entry in {name}"),
                    });
                }
                program.localization.push(LocalizationDefinition {
                    resource_id: id,
                    locale: locale.clone(),
                    entries: resolved,
                    fallback: fallback.clone(),
                });
                source_spans.insert(id, span_record(unit, attrs, name, *span));
                push_presentation(&mut program, id, attrs, name);
            }
            let expressions: Vec<&Expr> = match declaration {
                Decl::Event { root, .. } | Decl::Playable { root, .. } => vec![root],
                Decl::Timeline { items, .. } => items
                    .iter()
                    .filter_map(|item| match &item.kind {
                        TimelineItemAstKind::Play(expression) => Some(expression),
                        _ => None,
                    })
                    .collect(),
                _ => Vec::new(),
            };
            for expression in expressions {
                let mut inline = Vec::new();
                collect_inline_audio(expression, &mut inline);
                for (path, properties) in inline {
                    let key = inline_key(path, properties)?;
                    if inline_nodes.contains_key(&key) {
                        continue;
                    }
                    let media_index = load_media(
                        root,
                        manifest,
                        path,
                        &mut program,
                        &mut media_by_path,
                        provider,
                    )?;
                    let property_set = intern_props(&mut program, properties.clone());
                    let id = synthetic_id(namespace, ObjectKind::Audio, &format!("inline:{key}"));
                    let node = NodeIndex(program.nodes.len() as u32);
                    program.nodes.push(Node {
                        kind: NodeKind::AudioSource,
                        flags: 0,
                        resource_index: ResourceIndex::INVALID,
                        stable_identity: id.0,
                        property_set,
                        payload: NodePayload::AudioSource {
                            media: MediaDescriptorIndex(media_index as u32),
                            start_source_sample: 0,
                            end_source_sample: None,
                            loop_start: None,
                            loop_end: None,
                        },
                    });
                    inline_nodes.insert(key, node);
                }
            }
        }
    }
    for unit in &units {
        for declaration in &unit.declarations {
            let Decl::Timeline {
                attrs, name, items, ..
            } = declaration
            else {
                continue;
            };
            let id = resource_for(namespace, ObjectKind::Timeline, attrs, name)?;
            let timeline_index = program
                .timelines
                .iter()
                .position(|timeline| timeline.resource_id == id)
                .expect("timeline reserved");
            let mut lowered = Vec::with_capacity(items.len());
            for item in items {
                let kind = match &item.kind {
                    TimelineItemAstKind::Play(expression) => TimelineItemKind::Play(lower_expr(
                        expression,
                        unit,
                        &units,
                        &decls,
                        &audio_nodes,
                        &inline_nodes,
                        &mut program,
                        namespace,
                        0,
                    )?),
                    TimelineItemAstKind::PlayEvent(reference) => {
                        let qualified = resolve_reference(unit, &units, reference);
                        let &(target_unit, target_declaration) =
                            decls.get(&qualified).ok_or_else(|| AuraliaError::Source {
                                code: "AUR1298",
                                message: format!("unresolved Timeline Play event {qualified}"),
                            })?;
                        let declaration = &units[target_unit].declarations[target_declaration];
                        let Decl::Event { attrs, name, .. } = declaration else {
                            return Err(AuraliaError::Source {
                                code: "AUR1299",
                                message: format!(
                                    "Timeline Play action target is not an Event: {qualified}"
                                ),
                            });
                        };
                        TimelineItemKind::Action(Action::Play(resource_for(
                            namespace,
                            ObjectKind::Event,
                            attrs,
                            name,
                        )?))
                    }
                    TimelineItemAstKind::Marker(id) => TimelineItemKind::Marker(*id),
                    TimelineItemAstKind::Action(action) => TimelineItemKind::Action(
                        lower_action_ast(action, unit, &units, &decls, namespace)?,
                    ),
                };
                lowered.push(TimelineItem {
                    start: item.start,
                    duration: item.duration,
                    track: item.track,
                    kind,
                    insertion_serial: item.insertion_serial,
                });
            }
            program.timelines[timeline_index].items = lowered;
        }
    }
    for u in &units {
        for d in &u.declarations {
            if let Decl::Event {
                attrs,
                name,
                root: expr,
                properties,
                span,
                categories,
                output,
            }
            | Decl::Playable {
                attrs,
                name,
                root: expr,
                properties,
                span,
                categories,
                output,
            } = d
            {
                let kind = if matches!(d, Decl::Event { .. }) {
                    ObjectKind::Event
                } else {
                    ObjectKind::Playable
                };
                let id = resource_for(namespace, kind, attrs, name)?;
                let root_node = lower_expr(
                    expr,
                    u,
                    &units,
                    &decls,
                    &audio_nodes,
                    &inline_nodes,
                    &mut program,
                    namespace,
                    0,
                )?;
                let props = intern_props(&mut program, properties.clone());
                source_spans.insert(id, span_record(u, attrs, name, *span));
                push_presentation(&mut program, id, attrs, name);
                let mut resolved_categories = Vec::new();
                for category in categories {
                    let q = resolve_reference(u, &units, category);
                    resolved_categories.push(*category_indices.get(&q).ok_or_else(|| {
                        AuraliaError::Source {
                            code: "AUR1230",
                            message: format!("unresolved category {q}"),
                        }
                    })?)
                }
                resolved_categories.sort();
                resolved_categories.dedup();
                let output_bus = if let Some(output) = output {
                    let q = resolve_reference(u, &units, output);
                    bus_indices
                        .get(&q)
                        .or_else(|| bus_indices.get(output))
                        .copied()
                        .ok_or_else(|| AuraliaError::Source {
                            code: "AUR1233",
                            message: format!("unresolved output bus {output}"),
                        })?
                } else {
                    program
                        .buses
                        .iter()
                        .position(|bus| bus.is_master)
                        .map(|index| BusIndex(index as u32))
                        .ok_or_else(|| AuraliaError::Source {
                            code: "AUR1234",
                            message: "Mixer has no Master bus".into(),
                        })?
                };
                program.events.push(EventDefinition {
                    resource_id: id,
                    name: name.clone(),
                    root: root_node,
                    categories: resolved_categories,
                    output_bus,
                    property_set: props,
                    flags: u32::from(matches!(d, Decl::Playable { .. })),
                });
                if matches!(d, Decl::Event { .. }) {
                    program
                        .exports
                        .insert(qualify(&u.domain, &u.mount, name), id);
                    if program.default_entry.is_none() {
                        program.default_entry = Some(id)
                    }
                }
            }
        }
    }
    let mut media_payloads = Vec::with_capacity(program.media.len());
    for descriptor in &program.media {
        let path = media_by_path
            .iter()
            .find(|(_, i)| **i == media_payloads.len())
            .map(|(p, _)| p)
            .ok_or_else(|| AuraliaError::Internal("media map".into()))?;
        media_payloads.push(read_wav(path, descriptor.resource_id, provider)?)
    }
    program.validate()?;
    let banks = compile_banks(namespace, &units, &decls, &program)?;
    Ok(CompileOutput {
        program,
        media: media_payloads,
        plugin_modules,
        source_spans,
        diagnostics: Vec::new(),
        banks,
        midi_streams,
    })
}

fn resolve_plugin_bundle(
    project_root: &Path,
    manifest: &ProjectManifest,
    authored: &str,
) -> AuraliaResult<PathBuf> {
    if manifest.plugins.roots.is_empty() {
        return Err(AuraliaError::Source {
            code: "AURW104",
            message: "plugin declarations require at least one [plugins].roots entry".into(),
        });
    }
    let (named_root, authored_path) = if let Some(explicit) = authored.strip_prefix('@') {
        let (name, rest) = explicit
            .split_once('/')
            .ok_or_else(|| AuraliaError::Source {
                code: "AURW105",
                message: "named plugin path must use @root/path".into(),
            })?;
        (Some(name), rest)
    } else {
        (None, authored)
    };
    let relative = Path::new(authored_path);
    if relative.is_absolute()
        || relative.components().any(|part| {
            matches!(
                part,
                std::path::Component::ParentDir | std::path::Component::Prefix(_)
            )
        })
    {
        return Err(AuraliaError::Source {
            code: "AURW105",
            message: format!("plugin path must be relative and may not traverse: {authored}"),
        });
    }
    let configured_roots: Vec<&PathBuf> = if let Some(name) = named_root {
        vec![
            manifest
                .plugins
                .roots
                .named(name)
                .ok_or_else(|| AuraliaError::Source {
                    code: "AURW106",
                    message: format!("unknown plugin root @{name}"),
                })?,
        ]
    } else {
        manifest.plugins.roots.values().collect()
    };
    for configured in configured_roots {
        let allowed = project_root
            .join(configured)
            .canonicalize()
            .map_err(|error| AuraliaError::Source {
                code: "AURW106",
                message: format!(
                    "plugin root {} is unavailable: {error}",
                    configured.display()
                ),
            })?;
        let candidates = if named_root.is_some() {
            [allowed.join(relative), allowed.join(relative)]
        } else {
            [project_root.join(relative), allowed.join(relative)]
        };
        for candidate in candidates {
            let Ok(canonical) = candidate.canonicalize() else {
                continue;
            };
            if canonical.starts_with(&allowed) {
                return Ok(canonical);
            }
        }
    }
    Err(AuraliaError::Source {
        code: "AURW107",
        message: format!("plugin bundle is outside configured roots or missing: {authored}"),
    })
}

fn compile_banks(
    namespace: ProjectNamespaceId,
    units: &[Unit],
    declarations: &BTreeMap<String, (usize, usize)>,
    program: &Program,
) -> AuraliaResult<Vec<CompiledBank>> {
    let mut output = Vec::new();
    let mut names = BTreeSet::new();
    for unit in units {
        for declaration in &unit.declarations {
            let Decl::Bank {
                name,
                exports,
                default,
                span,
            } = declaration
            else {
                continue;
            };
            if !names.insert(name.clone()) {
                return Err(AuraliaError::Source {
                    code: "AURW108",
                    message: format!("duplicate bank {name}"),
                });
            }
            let resolve = |reference: &str| -> AuraliaResult<(String, ResourceId, &Decl)> {
                let qualified = resolve_reference(unit, units, reference);
                let &(unit_index, declaration_index) =
                    declarations
                        .get(&qualified)
                        .ok_or_else(|| AuraliaError::Source {
                            code: "AURW109",
                            message: format!(
                                "unresolved bank entry {qualified} at {}..{}",
                                span.0, span.1
                            ),
                        })?;
                let declaration = &units[unit_index].declarations[declaration_index];
                Ok((
                    qualified,
                    declaration_resource(namespace, declaration)?,
                    declaration,
                ))
            };
            let mut selected = BTreeMap::new();
            for export in exports {
                let (qualified, id, _) = resolve(export)?;
                selected.insert(qualified, id);
            }
            let default_entry = if let Some(default) = default {
                let (qualified, id, declaration) = resolve(default)?;
                if !matches!(declaration, Decl::Event { .. } | Decl::Playable { .. }) {
                    return Err(AuraliaError::Source {
                        code: "AURW110",
                        message: format!("bank {name} default must reference an Event or Playable"),
                    });
                }
                if selected.get(&qualified) != Some(&id) {
                    return Err(AuraliaError::Source {
                        code: "AURW112",
                        message: format!(
                            "bank {name} default {qualified} must also appear in exports"
                        ),
                    });
                }
                Some(id)
            } else {
                selected.values().find_map(|id| {
                    program
                        .events
                        .iter()
                        .any(|event| event.resource_id == *id)
                        .then_some(*id)
                })
            };
            if selected.is_empty() {
                return Err(AuraliaError::Source {
                    code: "AURW111",
                    message: format!("bank {name} requires at least one export/default"),
                });
            }
            output.push(CompiledBank {
                name: name.clone(),
                exports: selected,
                default_entry,
            });
        }
    }
    Ok(output)
}

fn decl_name(d: &Decl) -> &str {
    match d {
        Decl::Plugin { name, .. }
        | Decl::Bank { name, .. }
        | Decl::Audio { name, .. }
        | Decl::Midi { name, .. }
        | Decl::Event { name, .. }
        | Decl::Playable { name, .. }
        | Decl::Control { name, .. }
        | Decl::Category { name, .. }
        | Decl::Mixer { name, .. }
        | Decl::Snapshot { name, .. }
        | Decl::Attenuation { name, .. }
        | Decl::Localization { name, .. }
        | Decl::Timeline { name, .. }
        | Decl::Unknown { name, .. } => name,
    }
}
fn qualify(domain: &str, mount: &str, name: &str) -> String {
    let mount = mount.trim_matches('/').replace('/', "::");
    if mount.is_empty() {
        format!("{domain}::{name}")
    } else {
        format!("{domain}::{mount}::{name}")
    }
}
fn resolve_reference(unit: &Unit, units: &[Unit], name: &str) -> String {
    let absolute = units
        .iter()
        .any(|candidate| name.starts_with(&format!("{}::", candidate.domain)));
    if absolute {
        name.to_owned()
    } else {
        qualify(&unit.domain, &unit.mount, name)
    }
}
fn resource_for(
    ns: ProjectNamespaceId,
    kind: ObjectKind,
    attrs: &Attrs,
    name: &str,
) -> AuraliaResult<ResourceId> {
    let author = attrs.id.ok_or_else(|| AuraliaError::Source {
        code: "AUR1212",
        message: format!("{name} requires @id(UUIDv7)"),
    })?;
    Ok(ResourceId::derive(ns, kind as u16, author))
}
fn declaration_resource(
    namespace: ProjectNamespaceId,
    declaration: &Decl,
) -> AuraliaResult<ResourceId> {
    match declaration {
        Decl::Audio { attrs, name, .. } => resource_for(namespace, ObjectKind::Audio, attrs, name),
        Decl::Midi { attrs, name, .. } => resource_for(namespace, ObjectKind::Midi, attrs, name),
        Decl::Event { attrs, name, .. } => resource_for(namespace, ObjectKind::Event, attrs, name),
        Decl::Playable { attrs, name, .. } => {
            resource_for(namespace, ObjectKind::Playable, attrs, name)
        }
        Decl::Control {
            attrs, name, kind, ..
        } => resource_for(
            namespace,
            match kind {
                ControlKind::Parameter => ObjectKind::Parameter,
                ControlKind::State => ObjectKind::State,
                ControlKind::Switch => ObjectKind::Switch,
            },
            attrs,
            name,
        ),
        Decl::Category { attrs, name, .. } => {
            resource_for(namespace, ObjectKind::Category, attrs, name)
        }
        Decl::Snapshot { attrs, name, .. } => {
            resource_for(namespace, ObjectKind::Snapshot, attrs, name)
        }
        Decl::Localization { attrs, name, .. } => {
            resource_for(namespace, ObjectKind::Localization, attrs, name)
        }
        Decl::Attenuation { attrs, name, .. } => {
            resource_for(namespace, ObjectKind::Attenuation, attrs, name)
        }
        Decl::Timeline { attrs, name, .. } => {
            resource_for(namespace, ObjectKind::Timeline, attrs, name)
        }
        Decl::Plugin { attrs, name, .. } => {
            resource_for(namespace, ObjectKind::Plugin, attrs, name)
        }
        _ => Err(AuraliaError::Source {
            code: "AUR1241",
            message: "declaration is not a snapshot target".into(),
        }),
    }
}

fn lower_action_ast(
    action: &ActionAst,
    unit: &Unit,
    units: &[Unit],
    declarations: &BTreeMap<String, (usize, usize)>,
    namespace: ProjectNamespaceId,
) -> AuraliaResult<Action> {
    let resolve = |reference: &str| -> AuraliaResult<&Decl> {
        let qualified = resolve_reference(unit, units, reference);
        let &(unit_index, declaration_index) =
            declarations
                .get(&qualified)
                .ok_or_else(|| AuraliaError::Source {
                    code: "AUR1300",
                    message: format!("unresolved Action target {qualified}"),
                })?;
        Ok(&units[unit_index].declarations[declaration_index])
    };
    let event_id = |reference: &str| -> AuraliaResult<ResourceId> {
        let declaration = resolve(reference)?;
        if !matches!(declaration, Decl::Event { .. }) {
            return Err(AuraliaError::Source {
                code: "AUR1301",
                message: format!("Action target {reference} is not an Event"),
            });
        }
        declaration_resource(namespace, declaration)
    };
    let control = |reference: &str,
                   expected: ControlKind|
     -> AuraliaResult<(ResourceId, ControlDefinitionSource)> {
        let declaration = resolve(reference)?;
        let Decl::Control {
            kind,
            enum_values,
            min,
            max,
            ..
        } = declaration
        else {
            return Err(AuraliaError::Source {
                code: "AUR1302",
                message: format!("Action target {reference} is not a control"),
            });
        };
        if *kind != expected {
            return Err(AuraliaError::Source {
                code: "AUR1303",
                message: format!("Action control {reference} has the wrong kind"),
            });
        }
        let source = ControlDefinitionSource {
            enum_values: enum_values.clone(),
            min: *min,
            max: *max,
        };
        Ok((declaration_resource(namespace, declaration)?, source))
    };
    let enum_value = |reference: &str,
                      value: &str,
                      expected: ControlKind|
     -> AuraliaResult<(ResourceId, u32)> {
        let (id, source) = control(reference, expected)?;
        let authored_value = value;
        let value = authored_value.parse::<u32>().ok().or_else(|| {
            source
                .enum_values
                .iter()
                .position(|candidate| candidate == authored_value)
                .map(|index| index as u32)
        });
        let value = value.ok_or_else(|| AuraliaError::Source {
            code: "AUR1304",
            message: format!("unknown Action control value {authored_value} for {reference}"),
        })?;
        if value as usize >= source.enum_values.len() {
            return Err(AuraliaError::Source {
                code: "AUR1304",
                message: format!("Action control value {value} is out of range for {reference}"),
            });
        }
        Ok((id, value))
    };
    Ok(match action {
        ActionAst::Stop { target, fade } => Action::Stop {
            target: event_id(target)?,
            fade: *fade,
        },
        ActionAst::Pause(target) => Action::Pause(event_id(target)?),
        ActionAst::Resume(target) => Action::Resume(event_id(target)?),
        ActionAst::SetParameter { target, value } => {
            let (target, source) = control(target, ControlKind::Parameter)?;
            if !value.is_finite()
                || source.min.is_some_and(|minimum| *value < minimum)
                || source.max.is_some_and(|maximum| *value > maximum)
            {
                return Err(AuraliaError::Source {
                    code: "AUR1305",
                    message: "Action parameter value is non-finite or out of range".into(),
                });
            }
            Action::SetParameter {
                target,
                value: *value,
            }
        }
        ActionAst::RampParameter {
            target,
            value,
            duration,
        } => {
            let (target, source) = control(target, ControlKind::Parameter)?;
            if !value.is_finite()
                || duration.0 == 0
                || source.min.is_some_and(|minimum| *value < minimum)
                || source.max.is_some_and(|maximum| *value > maximum)
            {
                return Err(AuraliaError::Source {
                    code: "AUR1306",
                    message: "Action ramp value/duration is invalid".into(),
                });
            }
            Action::RampParameter {
                target,
                value: *value,
                duration: *duration,
            }
        }
        ActionAst::SetState { target, value } => {
            let (target, value) = enum_value(target, value, ControlKind::State)?;
            Action::SetState { target, value }
        }
        ActionAst::SetSwitch { target, value } => {
            let (target, value) = enum_value(target, value, ControlKind::Switch)?;
            Action::SetSwitch { target, value }
        }
        ActionAst::ApplySnapshot {
            target,
            weight,
            fade,
        } => {
            let declaration = resolve(target)?;
            if !matches!(declaration, Decl::Snapshot { .. })
                || !weight.is_finite()
                || !(0.0..=1.0).contains(weight)
            {
                return Err(AuraliaError::Source {
                    code: "AUR1307",
                    message: "ApplySnapshot target/weight is invalid".into(),
                });
            }
            Action::ApplySnapshot {
                target: declaration_resource(namespace, declaration)?,
                weight: *weight,
                fade: *fade,
            }
        }
        ActionAst::ReleaseSnapshot { target, fade } => {
            let declaration = resolve(target)?;
            if !matches!(declaration, Decl::Snapshot { .. }) {
                return Err(AuraliaError::Source {
                    code: "AUR1308",
                    message: "ReleaseSnapshot target is not a Snapshot".into(),
                });
            }
            Action::ReleaseSnapshot {
                target: declaration_resource(namespace, declaration)?,
                fade: *fade,
            }
        }
        ActionAst::EmitCallback(id) => Action::EmitCallback(*id),
        ActionAst::Trigger(id) => Action::Trigger(*id),
    })
}

#[derive(Debug)]
struct ControlDefinitionSource {
    enum_values: Vec<String>,
    min: Option<f32>,
    max: Option<f32>,
}

fn synthetic_id(ns: ProjectNamespaceId, kind: ObjectKind, name: &str) -> ResourceId {
    let digest = Sha256::digest(name.as_bytes());
    let mut bytes = [0; 16];
    bytes.copy_from_slice(&digest[..16]);
    ResourceId::derive(ns, kind as u16, AuthoringId::from_bytes(bytes))
}
fn span_record(u: &Unit, a: &Attrs, name: &str, span: (usize, usize)) -> SourceSpan {
    SourceSpan {
        path: u.path.clone(),
        start: span.0,
        end: span.1,
        authoring_id: a.id.expect("validated"),
        symbol: name.into(),
        display: a.display.clone().unwrap_or_else(|| name.into()),
        workunit: u.name.clone(),
    }
}
fn push_presentation(program: &mut Program, id: ResourceId, attrs: &Attrs, name: &str) {
    program.presentation.push(PresentationEntry {
        resource_id: id,
        display_name: attrs.display.clone().unwrap_or_else(|| name.into()),
        group_path: attrs.group.clone().unwrap_or_default(),
        order: attrs.order.clone().unwrap_or_default(),
        widget_hint: WidgetHint::Auto,
        unit_text: String::new(),
        skew: WidgetSkew::Linear,
        tooltip: attrs.tooltip.clone().unwrap_or_default(),
        localized_names: BTreeMap::new(),
    })
}
fn intern_props(program: &mut Program, props: PropertySet) -> PropertySetIndex {
    if let Some(i) = program.property_sets.iter().position(|p| p == &props) {
        PropertySetIndex(i as u32)
    } else {
        let i = program.property_sets.len();
        program.property_sets.push(props);
        PropertySetIndex(i as u32)
    }
}
fn load_media(
    root: &Path,
    manifest: &ProjectManifest,
    path: &str,
    program: &mut Program,
    map: &mut BTreeMap<PathBuf, usize>,
    provider: &dyn crate::source_provider::SourceProvider,
) -> AuraliaResult<usize> {
    let full = manifest.resolve_media(root, path)?;
    if let Some(i) = map.get(&full) {
        return Ok(*i);
    }
    let bytes = provider.read(&full)?;
    let reader = hound::WavReader::new(std::io::Cursor::new(bytes.clone())).map_err(|e| {
        AuraliaError::Source {
            code: "AUR1213",
            message: e.to_string(),
        }
    })?;
    let spec = reader.spec();
    let frames = reader.len() as u64 / spec.channels as u64;
    let hash: [u8; 32] = Sha256::digest(&bytes).into();
    let id = ResourceId(hash[..16].try_into().expect("length"));
    let i = program.media.len();
    program.media.push(MediaDescriptor {
        resource_id: id,
        sample_rate: spec.sample_rate,
        channels: spec.channels,
        decoded_frames: frames,
        loop_start: None,
        loop_end: None,
        class: MediaClass::Generic,
        residency: MediaResidency::Resident,
        prefetch: TimeTick(0),
        encoding: MediaEncoding::PcmF32,
        source_sha256: hash,
    });
    map.insert(full, i);
    Ok(i)
}
fn read_wav(
    path: &Path,
    id: ResourceId,
    provider: &dyn crate::source_provider::SourceProvider,
) -> AuraliaResult<PcmMedia> {
    let mut r = hound::WavReader::new(std::io::Cursor::new(provider.read(path)?)).map_err(|e| {
        AuraliaError::Source {
            code: "AUR1214",
            message: e.to_string(),
        }
    })?;
    let s = r.spec();
    let frames: Vec<f32> = match s.sample_format {
        hound::SampleFormat::Float => r
            .samples::<f32>()
            .map(|v| {
                v.map_err(|e| AuraliaError::Source {
                    code: "AUR1215",
                    message: e.to_string(),
                })
            })
            .collect::<AuraliaResult<_>>()?,
        hound::SampleFormat::Int => {
            let scale = (1u64 << (s.bits_per_sample - 1)) as f32;
            r.samples::<i32>()
                .map(|v| {
                    v.map(|x| x as f32 / scale)
                        .map_err(|e| AuraliaError::Source {
                            code: "AUR1215",
                            message: e.to_string(),
                        })
                })
                .collect::<AuraliaResult<_>>()?
        }
    };
    Ok(PcmMedia {
        resource_id: id,
        sample_rate: s.sample_rate,
        channels: s.channels,
        frames: Arc::from(frames),
    })
}
fn collect_inline_audio<'a>(expr: &'a Expr, out: &mut Vec<(&'a str, &'a PropertySet)>) {
    match expr {
        Expr::InlineAudio(path, properties) => out.push((path, properties)),
        Expr::Random { children, .. } => {
            for (child, _) in children {
                collect_inline_audio(child, out)
            }
        }
        Expr::Sequence(children) | Expr::Layer(children) => {
            for child in children {
                collect_inline_audio(child, out)
            }
        }
        Expr::Switch { cases, .. } => {
            for (_, child) in cases {
                collect_inline_audio(child, out)
            }
        }
        Expr::Blend { points, .. } => {
            for (_, child) in points {
                collect_inline_audio(child, out)
            }
        }
        Expr::External { fallback, .. } => {
            if let Some(fallback) = fallback {
                collect_inline_audio(fallback, out)
            }
        }
        Expr::Timeline(..) => {}
        Expr::Scatter { source, .. } => collect_inline_audio(source, out),
        _ => {}
    }
}
fn inline_key(path: &str, properties: &PropertySet) -> AuraliaResult<String> {
    Ok(format!("{}\0{}", path, serde_json::to_string(properties)?))
}
#[allow(clippy::too_many_arguments)]
fn lower_expr(
    expr: &Expr,
    unit: &Unit,
    units: &[Unit],
    decls: &BTreeMap<String, (usize, usize)>,
    audio_nodes: &BTreeMap<(usize, usize), NodeIndex>,
    inline_nodes: &BTreeMap<String, NodeIndex>,
    program: &mut Program,
    namespace: ProjectNamespaceId,
    depth: u32,
) -> AuraliaResult<NodeIndex> {
    if depth > 256 {
        return Err(AuraliaError::Source {
            code: "AUR1216",
            message: "playable nesting too deep".into(),
        });
    }
    match expr {
        Expr::Processor {
            plugin,
            kind,
            properties,
        } => {
            let qualified = resolve_reference(unit, units, plugin);
            let &(unit_index, declaration_index) =
                decls.get(&qualified).ok_or_else(|| AuraliaError::Source {
                    code: "AURW112",
                    message: format!("unresolved plugin {qualified}"),
                })?;
            let Decl::Plugin { attrs, name, .. } =
                &units[unit_index].declarations[declaration_index]
            else {
                return Err(AuraliaError::Source {
                    code: "AURW113",
                    message: format!("processor {qualified} is not a plugin declaration"),
                });
            };
            let plugin_id = resource_for(namespace, ObjectKind::Plugin, attrs, name)?;
            let imported = program
                .plugins
                .iter()
                .find(|plugin| plugin.resource_id == plugin_id)
                .ok_or_else(|| AuraliaError::Internal("plugin was not imported".into()))?;
            if imported.kind != *kind {
                return Err(AuraliaError::Source {
                    code: "AURW114",
                    message: format!(
                        "plugin {qualified} has kind {:?}, but the declaration requires {:?}",
                        imported.kind, kind
                    ),
                });
            }
            let index = NodeIndex(program.nodes.len() as u32);
            let property_set = intern_props(program, properties.clone());
            program.nodes.push(Node {
                kind: if *kind == PluginKind::Instrument {
                    NodeKind::Instrument
                } else {
                    NodeKind::Generator
                },
                flags: 0,
                resource_index: ResourceIndex::INVALID,
                stable_identity: plugin_id.0,
                property_set,
                payload: if *kind == PluginKind::Instrument {
                    NodePayload::Instrument { plugin: plugin_id }
                } else {
                    NodePayload::Generator { plugin: plugin_id }
                },
            });
            Ok(index)
        }
        Expr::Play(name, props) => {
            let q = resolve_reference(unit, units, name);
            let &(ui, di) = decls.get(&q).ok_or_else(|| AuraliaError::Source {
                code: "AUR1217",
                message: format!("unresolved reference {q}"),
            })?;
            match &units[ui].declarations[di] {
                Decl::Audio { .. } if props.is_empty() => Ok(audio_nodes[&(ui, di)]),
                Decl::Audio { .. } => {
                    let original = &program.nodes[audio_nodes[&(ui, di)].0 as usize];
                    let mut node = original.clone();
                    node.property_set = intern_props(program, props.clone());
                    let i = NodeIndex(program.nodes.len() as u32);
                    program.nodes.push(node);
                    Ok(i)
                }
                Decl::Playable { root, .. } => lower_expr(
                    root,
                    &units[ui],
                    units,
                    decls,
                    audio_nodes,
                    inline_nodes,
                    program,
                    namespace,
                    depth + 1,
                ),
                _ => Err(AuraliaError::Source {
                    code: "AUR1218",
                    message: format!("{q} is not Playable"),
                }),
            }
        }
        Expr::InlineAudio(path, props) => inline_nodes
            .get(&inline_key(path, props)?)
            .copied()
            .ok_or_else(|| AuraliaError::Internal("inline audio was not interned".into())),
        Expr::Timeline(reference, properties) => {
            let qualified = resolve_reference(unit, units, reference);
            let &(unit_index, declaration_index) =
                decls.get(&qualified).ok_or_else(|| AuraliaError::Source {
                    code: "AUR1296",
                    message: format!("unresolved Timeline {qualified}"),
                })?;
            let declaration = &units[unit_index].declarations[declaration_index];
            let Decl::Timeline { attrs, name, .. } = declaration else {
                return Err(AuraliaError::Source {
                    code: "AUR1297",
                    message: format!("{qualified} is not a Timeline"),
                });
            };
            let resource_id = resource_for(namespace, ObjectKind::Timeline, attrs, name)?;
            let timeline = program
                .timelines
                .iter()
                .position(|timeline| timeline.resource_id == resource_id)
                .ok_or_else(|| AuraliaError::Internal("Timeline was not reserved".into()))?;
            let property_set = intern_props(program, properties.clone());
            let index = NodeIndex(program.nodes.len() as u32);
            program.nodes.push(Node {
                kind: NodeKind::Timeline,
                flags: 0,
                resource_index: ResourceIndex::INVALID,
                stable_identity: resource_id.0,
                property_set,
                payload: NodePayload::Timeline {
                    timeline: TimelineIndex(timeline as u32),
                },
            });
            Ok(index)
        }
        Expr::External {
            name,
            properties,
            missing_policy,
            timeout,
            fallback,
        } => {
            let fallback = if let Some(fallback) = fallback {
                lower_expr(
                    fallback,
                    unit,
                    units,
                    decls,
                    audio_nodes,
                    inline_nodes,
                    program,
                    namespace,
                    depth + 1,
                )?
            } else {
                NodeIndex::INVALID
            };
            let id = synthetic_id(namespace, ObjectKind::Audio, name);
            let p = intern_props(program, properties.clone());
            let i = NodeIndex(program.nodes.len() as u32);
            program.nodes.push(Node {
                kind: NodeKind::ExternalSource,
                flags: 0,
                resource_index: ResourceIndex::INVALID,
                stable_identity: id.0,
                property_set: p,
                payload: NodePayload::ExternalSource {
                    slot: id,
                    missing_policy: *missing_policy,
                    timeout: *timeout,
                    fallback,
                },
            });
            Ok(i)
        }
        Expr::Layer(children) | Expr::Sequence(children) => {
            let mut ids = Vec::new();
            for c in children {
                ids.push(lower_expr(
                    c,
                    unit,
                    units,
                    decls,
                    audio_nodes,
                    inline_nodes,
                    program,
                    namespace,
                    depth + 1,
                )?)
            }
            let payload = if matches!(expr, Expr::Layer(_)) {
                NodePayload::Layer { children: ids }
            } else {
                NodePayload::Sequence { children: ids }
            };
            push_anon(program, payload)
        }
        Expr::Random {
            children,
            avoid_last,
            shuffle,
        } => {
            let mut ids = Vec::new();
            let mut weights = Vec::new();
            for (c, w) in children {
                ids.push(lower_expr(
                    c,
                    unit,
                    units,
                    decls,
                    audio_nodes,
                    inline_nodes,
                    program,
                    namespace,
                    depth + 1,
                )?);
                weights.push(*w)
            }
            push_anon(
                program,
                NodePayload::Random {
                    mode: if *shuffle {
                        RandomMode::ShuffleBag
                    } else {
                        RandomMode::Weighted
                    },
                    children: ids,
                    weights,
                    avoid_last: *avoid_last,
                },
            )
        }
        Expr::Switch { control, cases } => {
            let q = resolve_reference(unit, units, control);
            let &(ui, di) = decls.get(&q).ok_or_else(|| AuraliaError::Source {
                code: "AUR1217",
                message: format!("unresolved control {q}"),
            })?;
            let (control, enum_values) = match &units[ui].declarations[di] {
                Decl::Control {
                    attrs,
                    name,
                    kind: ControlKind::Switch | ControlKind::State,
                    enum_values,
                    ..
                } => (
                    resource_for(
                        namespace,
                        if matches!(
                            &units[ui].declarations[di],
                            Decl::Control {
                                kind: ControlKind::State,
                                ..
                            }
                        ) {
                            ObjectKind::State
                        } else {
                            ObjectKind::Switch
                        },
                        attrs,
                        name,
                    )?,
                    enum_values,
                ),
                _ => {
                    return Err(AuraliaError::Source {
                        code: "AUR1224",
                        message: format!("{q} is not a State/Switch control"),
                    });
                }
            };
            let mut lowered = Vec::new();
            for (name, e) in cases {
                let value = enum_values
                    .iter()
                    .position(|entry| entry == name)
                    .ok_or_else(|| AuraliaError::Source {
                        code: "AUR1225",
                        message: format!("unknown case {name} for {q}"),
                    })? as u32;
                lowered.push((
                    value,
                    lower_expr(
                        e,
                        unit,
                        units,
                        decls,
                        audio_nodes,
                        inline_nodes,
                        program,
                        namespace,
                        depth + 1,
                    )?,
                ))
            }
            let default = lowered.first().map_or(NodeIndex::INVALID, |v| v.1);
            push_anon(
                program,
                NodePayload::Switch {
                    control,
                    cases: lowered,
                    default,
                },
            )
        }
        Expr::Blend {
            parameter,
            curve,
            release,
            points,
        } => {
            let q = resolve_reference(unit, units, parameter);
            let &(ui, di) = decls.get(&q).ok_or_else(|| AuraliaError::Source {
                code: "AUR1217",
                message: format!("unresolved parameter {q}"),
            })?;
            let parameter = match &units[ui].declarations[di] {
                Decl::Control {
                    attrs,
                    name,
                    kind: ControlKind::Parameter,
                    ..
                } => resource_for(namespace, ObjectKind::Parameter, attrs, name)?,
                _ => {
                    return Err(AuraliaError::Source {
                        code: "AUR1226",
                        message: format!("{q} is not a Parameter"),
                    });
                }
            };
            let mut out = Vec::new();
            for (x, e) in points {
                out.push((
                    *x,
                    lower_expr(
                        e,
                        unit,
                        units,
                        decls,
                        audio_nodes,
                        inline_nodes,
                        program,
                        namespace,
                        depth + 1,
                    )?,
                ))
            }
            push_anon(
                program,
                NodePayload::Blend1D {
                    parameter,
                    curve: *curve,
                    release: *release,
                    points: out,
                },
            )
        }
        Expr::Scatter {
            source,
            max_simultaneous,
        } => {
            let source = lower_expr(
                source,
                unit,
                units,
                decls,
                audio_nodes,
                inline_nodes,
                program,
                namespace,
                depth + 1,
            )?;
            push_anon(
                program,
                NodePayload::Scatter {
                    source,
                    max_simultaneous: *max_simultaneous,
                },
            )
        }
    }
}
fn push_anon(program: &mut Program, payload: NodePayload) -> AuraliaResult<NodeIndex> {
    let i = NodeIndex(program.nodes.len() as u32);
    let digest = Sha256::digest(i.0.to_le_bytes());
    let mut stable = [0; 16];
    stable.copy_from_slice(&digest[..16]);
    let kind = match &payload {
        NodePayload::Random { .. } => NodeKind::Random,
        NodePayload::Sequence { .. } => NodeKind::Sequence,
        NodePayload::Layer { .. } => NodeKind::Layer,
        NodePayload::Switch { .. } => NodeKind::Switch,
        NodePayload::Blend1D { .. } => NodeKind::Blend1D,
        NodePayload::Scatter { .. } => NodeKind::Scatter,
        _ => {
            return Err(AuraliaError::Internal(
                "unexpected anonymous payload".into(),
            ));
        }
    };
    program.nodes.push(Node {
        kind,
        flags: 0,
        resource_index: ResourceIndex::INVALID,
        stable_identity: stable,
        property_set: PropertySetIndex(0),
        payload,
    });
    Ok(i)
}

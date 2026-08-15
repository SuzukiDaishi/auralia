//! Loopback-only Editor Host shared by Tauri and browser automation.

use crate::{
    compiler::CompileOutput,
    editor::EditorProject,
    editor_preview::PreviewService,
    editor_revision::{
        AssetCatalogRevision, AuthoringRevision, BuildInputRevision, PreviewGeneration,
        RevisionVector,
    },
    editor_session::EditorSession,
    error::{AuraliaError, AuraliaResult},
    ids::{BusIndex, NodeIndex, ResourceId, TimelineIndex},
    ir::{Action, ControlKind, NodePayload, Program, TimelineItemKind},
    lsp::{LspDiagnostic, SourceLocation},
    midi::{MidiEvent, MidiEventKind, MidiSource},
    project::project_revision as hash_project_revision,
    semantic::{SemanticOperation, SemanticSourceDiff, SemanticTransaction},
    webclap::{WebClapBundle, WebClapDialect, WebClapPluginKind, discover_bundles},
    webclap_runtime::{WebClapInstance, WebClapKind},
};
use axum::{
    Json, Router,
    body::Body,
    extract::Request,
    extract::{DefaultBodyLimit, Path as AxumPath, Query, State, WebSocketUpgrade, ws::Message},
    http::{HeaderMap, HeaderValue, StatusCode, header},
    middleware::{self, Next},
    response::{IntoResponse, Response},
    routing::{get, post},
};
use base64::{Engine as _, engine::general_purpose::URL_SAFE_NO_PAD};
use notify::{RecursiveMode, Watcher};
use rand::RngCore;
use schemars::JsonSchema;
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use sha2::{Digest, Sha256};
use std::{
    collections::{BTreeMap, BTreeSet, VecDeque},
    fs,
    net::{IpAddr, Ipv4Addr, SocketAddr},
    path::{Component, Path, PathBuf},
    sync::{
        Arc, Mutex, RwLock,
        atomic::{AtomicBool, AtomicU64, Ordering},
    },
    time::{Duration, Instant, SystemTime, UNIX_EPOCH},
};
use tokio::{net::TcpListener, sync::broadcast};
use tower::limit::ConcurrencyLimitLayer;
use ts_rs::TS;
use uuid::Uuid;

pub const EDITOR_API_VERSION: &str = "auralia.editor-automation/v1";

#[derive(Debug, Clone, Serialize, Deserialize, JsonSchema, TS)]
pub struct ResourceSummary {
    pub id: String,
    pub name: String,
    pub kind: String,
    pub path: String,
    pub children: Vec<ResourceSummary>,
}

#[derive(Debug, Clone, Serialize, Deserialize, JsonSchema, TS)]
pub struct AuthoringNodeSummary {
    pub id: String,
    pub kind: String,
    pub label: String,
    pub detail: Option<String>,
    pub weight: Option<f32>,
    pub children: Vec<AuthoringNodeSummary>,
}

#[derive(Debug, Clone, Serialize, Deserialize, JsonSchema, TS)]
pub struct AuthoringDocument {
    pub resource_id: String,
    pub name: String,
    pub kind: String,
    pub source_path: String,
    pub route: Vec<String>,
    pub nodes: Vec<AuthoringNodeSummary>,
    pub references: Vec<String>,
    pub metadata: BTreeMap<String, Value>,
    pub capability_message: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize, JsonSchema, TS)]
pub struct MidiNote {
    pub id: String,
    pub start_tick: u64,
    pub duration_tick: u64,
    pub channel: u8,
    pub key: u8,
    pub velocity: u8,
}

#[derive(Debug, Clone, Serialize, Deserialize, JsonSchema, TS)]
pub struct PreviewState {
    pub playing: bool,
    pub position_samples: u64,
    pub audition_mode: String,
    pub context: String,
    pub no_audio: bool,
    pub device_state: String,
    #[ts(type = "number")]
    pub generation: PreviewGeneration,
    pub stale: bool,
    pub duration_samples: Option<u64>,
    pub loop_enabled: bool,
    pub loop_start_samples: u64,
    pub loop_end_samples: u64,
}

#[derive(Debug, Clone, Serialize, Deserialize, JsonSchema, TS)]
pub struct ProfilerFrame {
    pub sequence: u64,
    pub cpu_percent: f32,
    pub voices: u32,
    pub physical_voices: u32,
    pub xruns: u32,
    pub master_peak_db: f32,
}

#[derive(Debug, Clone, Serialize, Deserialize, JsonSchema, TS)]
pub struct PluginDescriptor {
    pub id: String,
    pub name: String,
    pub vendor: String,
    pub version: String,
    pub license: String,
    pub kind: String,
    pub has_ui: bool,
    pub ui_url: Option<String>,
    pub file_count: usize,
    pub module_sha256: String,
    pub parameters: Vec<PluginParameterDescriptor>,
    pub parameter_diagnostic: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize, JsonSchema, TS)]
pub struct PluginParameterDescriptor {
    pub id: u32,
    pub name: String,
    pub module: String,
    pub min: f64,
    pub max: f64,
    pub default: f64,
}

#[derive(Debug, Clone, Serialize, Deserialize, JsonSchema, TS)]
pub struct LocalizationDescriptor {
    pub resource_id: String,
    pub locale: String,
    pub fallback: Option<String>,
    pub entries: BTreeMap<String, String>,
}

#[derive(Debug, Clone, Serialize, Deserialize, JsonSchema, TS)]
pub struct CapabilityDescriptor {
    #[ts(type = "\"REAL\" | \"PARTIAL\" | \"STUB\" | \"FUTURE\"")]
    pub status: String,
    pub disabled_reason: Option<String>,
    pub spec_reference: String,
    pub backend_contract: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize, JsonSchema, TS)]
pub struct BuildJob {
    pub id: String,
    pub status: String,
    pub profile: String,
    pub bank: Option<String>,
    pub progress: f32,
    pub message: String,
    pub output: Option<String>,
    pub artifact_sha256: Option<String>,
    pub artifact_bytes: Option<u64>,
    pub resource_count: Option<usize>,
    pub cancel_requested: bool,
    #[ts(type = "number")]
    pub input_revision: BuildInputRevision,
    pub artifact: Option<ArtifactEvidence>,
}

#[derive(Debug, Clone, Serialize, Deserialize, JsonSchema, TS)]
pub struct ArtifactEvidence {
    pub bank_id: String,
    pub bank_name: String,
    pub build_target: String,
    pub build_profile: String,
    pub exports: BTreeMap<String, String>,
    pub default_entry: Option<String>,
    pub resources: Vec<ArtifactResourceEvidence>,
    pub self_playable: bool,
    pub presentation_table: Option<String>,
    pub patchability: String,
    pub build_diff: Vec<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize, JsonSchema, TS)]
pub struct ArtifactResourceEvidence {
    pub resource_id: String,
    pub resource_type: String,
    pub stored_bytes: u64,
    pub decoded_bytes: u64,
    pub why_included: String,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize, JsonSchema, TS)]
pub struct BuildRequest {
    #[ts(optional)]
    pub profile: Option<String>,
    #[ts(optional)]
    pub target: Option<String>,
    #[ts(optional)]
    pub bank: Option<String>,
    #[ts(optional)]
    pub expected_revisions: Option<RevisionVector>,
}

#[derive(Debug, Clone, Serialize, Deserialize, JsonSchema, TS)]
pub struct EditorSnapshot {
    pub api_version: String,
    pub project_name: String,
    pub project_root: String,
    pub revisions: RevisionVector,
    pub theme: String,
    pub selected_resource: Option<String>,
    pub resources: Vec<ResourceSummary>,
    pub diagnostics: Vec<LspDiagnostic>,
    pub plugins: Vec<PluginDescriptor>,
    pub midi_notes: Vec<MidiNote>,
    pub midi_document: Option<String>,
    pub localization: Vec<LocalizationDescriptor>,
    pub properties: BTreeMap<String, Value>,
    pub authoring_document: Option<AuthoringDocument>,
    pub preview: PreviewState,
    pub profiler: ProfilerFrame,
    pub build_jobs: Vec<BuildJob>,
    pub p4_available: bool,
    pub pending_work_units: Vec<String>,
    pub feature_status: BTreeMap<String, String>,
    pub capabilities: BTreeMap<String, CapabilityDescriptor>,
}

#[derive(Debug, Clone, Serialize, Deserialize, JsonSchema, TS)]
#[serde(tag = "type", rename_all = "snake_case")]
pub enum EditorCommand {
    SelectResource {
        resource_id: String,
    },
    SetProperty {
        resource_id: String,
        property: String,
        value: Value,
    },
    SetProperties {
        resource_id: String,
        properties: BTreeMap<String, Value>,
    },
    AddMidiNote {
        note: MidiNote,
    },
    MoveMidiNote {
        note_id: String,
        start_tick: u64,
        key: u8,
    },
    ResizeMidiNote {
        note_id: String,
        duration_tick: u64,
    },
    DeleteMidiNote {
        note_id: String,
    },
    QuantizeMidi {
        grid_ticks: u64,
    },
    TransposeMidi {
        semitones: i8,
    },
    SetMidiNote {
        note_id: String,
        velocity: Option<u8>,
        channel: Option<u8>,
    },
    AddMidiCc {
        tick: u64,
        channel: u8,
        controller: u8,
        value: u8,
    },
    AddMidiPitchBend {
        tick: u64,
        channel: u8,
        value: i16,
    },
    DeleteMidiEvent {
        insertion_serial: u64,
    },
    HumanizeMidi {
        timing_ticks: i32,
        velocity: u8,
        seed: u64,
    },
    SetMidiLoop {
        enabled: bool,
        start_tick: u64,
        end_tick: u64,
    },
    SetMidiRouting {
        instrument: String,
    },
    SetTransport {
        playing: bool,
        #[ts(optional)]
        position_samples: Option<u64>,
    },
    SetLoop {
        enabled: bool,
        start_samples: u64,
        end_samples: u64,
    },
    SetAudition {
        mode: String,
        context: String,
    },
    SetTheme {
        theme: String,
    },
    Undo,
    Redo,
}

#[derive(Debug, Clone, Serialize, Deserialize, JsonSchema, TS)]
pub struct TransactionRequest {
    pub command_id: String,
    pub expected_revisions: RevisionVector,
    #[serde(default)]
    pub preview: bool,
    #[serde(default)]
    pub preview_id: Option<String>,
    #[serde(default)]
    pub preview_hash: Option<String>,
    #[serde(default)]
    pub p4_checkout: bool,
    pub command: EditorCommand,
}

#[derive(Debug, Clone, Serialize, Deserialize, JsonSchema, TS)]
pub struct CommandResult {
    pub command_id: String,
    pub accepted: bool,
    pub preview: bool,
    pub revisions: RevisionVector,
    pub affected_work_units: Vec<String>,
    pub diagnostics: Vec<String>,
    pub touched_hashes: BTreeMap<String, String>,
    pub preview_id: Option<String>,
    pub preview_hash: Option<String>,
    pub source_diffs: Vec<SemanticSourceDiff>,
    pub snapshot: EditorSnapshot,
}

#[derive(Debug, Clone, Serialize, Deserialize, JsonSchema, TS)]
pub struct AutomationSessionFile {
    pub schema: String,
    pub url: String,
    pub plugin_ui_origin: String,
    pub token: String,
    pub pid: u32,
    pub issued_at: String,
    pub expires_at: String,
}

#[derive(Debug, Clone, Serialize, Deserialize, JsonSchema, TS)]
pub struct OpenProjectRequest {
    pub path: PathBuf,
}

#[derive(Debug, Clone, Serialize, Deserialize, JsonSchema, TS)]
pub struct CreateProjectRequest {
    pub parent: PathBuf,
    pub name: String,
}

#[derive(Debug, Clone, Serialize, Deserialize, JsonSchema, TS)]
pub struct ProjectLifecycleResponse {
    pub open: bool,
    pub snapshot: EditorSnapshot,
    pub recent_projects: Vec<PathBuf>,
}

#[derive(Debug, Clone)]
pub struct EditorHostOptions {
    pub project: PathBuf,
    pub automation: bool,
    pub no_audio: bool,
    pub profile: Option<String>,
}

#[derive(Debug, Clone)]
pub struct RunningEditorHost {
    pub url: String,
    pub plugin_ui_origin: String,
    pub token: String,
    pub session_file: Option<PathBuf>,
}

#[derive(Clone)]
struct AppState {
    inner: Arc<RwLock<HostState>>,
    ui_token: Arc<str>,
    automation_token: Option<Arc<str>>,
    automation_expires_unix: Option<u64>,
    events: broadcast::Sender<String>,
    event_sequence: Arc<AtomicU64>,
    ui_root: Arc<PathBuf>,
    ui_origin: Arc<str>,
    plugin_ui_origin: Arc<str>,
    request_times: Arc<Mutex<VecDeque<Instant>>>,
    _watcher: Arc<Mutex<notify::RecommendedWatcher>>,
}

struct HostState {
    project: EditorProject,
    project_open: bool,
    recent_projects: VecDeque<PathBuf>,
    session: EditorSession,
    snapshot: EditorSnapshot,
    bundles: BTreeMap<String, WebClapBundle>,
    profile: Option<String>,
    command_cache: BTreeMap<String, ([u8; 32], CommandResult)>,
    pending_previews: BTreeMap<String, PendingPreview>,
    build_cancellations: BTreeMap<String, Arc<AtomicBool>>,
    building: bool,
    plugin_ui_origin: String,
    ui_session_id: String,
    no_audio: bool,
    preview_service: Option<Arc<PreviewService>>,
}

#[derive(Debug, Clone)]
struct PendingPreview {
    command: EditorCommand,
    expected_revision: AuthoringRevision,
    preview_hash: String,
    created_at: Instant,
}

pub async fn run_editor_host(options: EditorHostOptions) -> AuraliaResult<RunningEditorHost> {
    if options.project.is_dir() {
        crate::authoring_fs::recover_pending_transactions(&options.project)?;
    }
    let project = EditorProject::open(&options.project)?;
    let preview_service = project
        .check()
        .ok()
        .and_then(|checked| PreviewService::start(&checked, options.no_audio).ok());
    let mut bundles = BTreeMap::new();
    for bundle in discover_bundles(project.root(), project.manifest())? {
        bundles.insert(bundle.manifest.id.clone(), bundle);
    }

    let ui_token = random_token();
    let automation_token = options.automation.then(random_token);
    let automation_issued_unix = unix_seconds();
    let automation_expires_unix = options
        .automation
        .then_some(automation_issued_unix + 8 * 60 * 60);
    let ui_listener = TcpListener::bind(SocketAddr::new(IpAddr::V4(Ipv4Addr::LOCALHOST), 0))
        .await
        .map_err(AuraliaError::Io)?;
    let plugin_listener = TcpListener::bind(SocketAddr::new(IpAddr::V4(Ipv4Addr::LOCALHOST), 0))
        .await
        .map_err(AuraliaError::Io)?;
    let ui_address = ui_listener.local_addr().map_err(AuraliaError::Io)?;
    let plugin_address = plugin_listener.local_addr().map_err(AuraliaError::Io)?;
    let base_url = format!("http://{ui_address}");
    let plugin_ui_origin = format!("http://{plugin_address}");
    let url = format!("{base_url}/#token={ui_token}");
    let (events, _) = broadcast::channel(512);
    let (watch_sender, mut watch_receiver) = tokio::sync::mpsc::unbounded_channel();
    let mut watcher = notify::recommended_watcher(move |event| {
        let _ = watch_sender.send(event);
    })
    .map_err(|error| AuraliaError::InvalidArgument(format!("file watcher: {error}")))?;
    watcher
        .watch(project.root(), RecursiveMode::Recursive)
        .map_err(|error| AuraliaError::InvalidArgument(format!("file watcher: {error}")))?;
    let ui_session_id = Uuid::now_v7().to_string();
    let session = EditorSession::load(project.root())?;
    let mut snapshot = build_snapshot(
        &project,
        &bundles,
        &plugin_ui_origin,
        &ui_session_id,
        options.no_audio,
    )?;
    apply_session_to_snapshot(&session, &mut snapshot);
    hydrate_selected_resource(&project, &mut snapshot);
    if let Some(preview) = &preview_service {
        if snapshot.preview.loop_enabled {
            preview.set_loop(
                true,
                snapshot.preview.loop_start_samples,
                snapshot.preview.loop_end_samples,
            )?;
        }
        let telemetry = preview.telemetry();
        snapshot.preview.device_state = telemetry.device_state;
        let generation = PreviewGeneration(preview.generation());
        snapshot.preview.generation = generation;
        snapshot.revisions.preview_generation = generation;
        if let Some(capability) = snapshot.capabilities.get_mut("preview.transport") {
            capability.status = "REAL".into();
            capability.disabled_reason = None;
            capability.backend_contract = Some("/v1/transactions:set_transport".into());
        }
    }
    let ui_root = Path::new(env!("CARGO_MANIFEST_DIR")).join("editor/ui/dist");
    let state = AppState {
        inner: Arc::new(RwLock::new(HostState {
            project,
            project_open: true,
            recent_projects: VecDeque::from([options.project.canonicalize()?]),
            session,
            snapshot,
            bundles,
            profile: options.profile,
            command_cache: BTreeMap::new(),
            pending_previews: BTreeMap::new(),
            build_cancellations: BTreeMap::new(),
            building: false,
            plugin_ui_origin: plugin_ui_origin.clone(),
            ui_session_id,
            no_audio: options.no_audio,
            preview_service,
        })),
        ui_token: Arc::from(ui_token.clone()),
        automation_token: automation_token.clone().map(Arc::from),
        automation_expires_unix,
        events,
        event_sequence: Arc::new(AtomicU64::new(0)),
        ui_root: Arc::new(ui_root),
        ui_origin: Arc::from(base_url.clone()),
        plugin_ui_origin: Arc::from(plugin_ui_origin.clone()),
        request_times: Arc::new(Mutex::new(VecDeque::with_capacity(121))),
        _watcher: Arc::new(Mutex::new(watcher)),
    };
    let watcher_state = state.clone();
    tokio::spawn(async move {
        while let Some(event) = watch_receiver.recv().await {
            if let Ok(event) = event
                && event.paths.iter().any(|path| relevant_project_change(path))
            {
                tokio::time::sleep(Duration::from_millis(200)).await;
                while watch_receiver.try_recv().is_ok() {}
                handle_external_change(&watcher_state);
            }
        }
    });
    let telemetry_state = state.clone();
    tokio::spawn(async move {
        let mut interval = tokio::time::interval(Duration::from_millis(50));
        loop {
            interval.tick().await;
            let preview = telemetry_state
                .inner
                .read()
                .ok()
                .and_then(|host| host.preview_service.clone());
            let Some(preview) = preview else {
                continue;
            };
            let telemetry = preview.telemetry();
            let (revisions, position_samples, duration_samples) =
                if let Ok(mut host) = telemetry_state.inner.write() {
                    let _ = preview.maintain_loop();
                    host.snapshot.preview.position_samples = preview.transport_position();
                    host.snapshot.preview.duration_samples = preview.transport_duration();
                    host.snapshot.preview.device_state = telemetry.device_state.clone();
                    let generation = PreviewGeneration(preview.generation());
                    host.snapshot.preview.generation = generation;
                    host.snapshot.revisions.preview_generation = generation;
                    host.snapshot.preview.stale = false;
                    host.snapshot.profiler = ProfilerFrame {
                        sequence: telemetry.sequence,
                        cpu_percent: telemetry.cpu_percent,
                        voices: telemetry.logical_voices,
                        physical_voices: telemetry.physical_voices,
                        xruns: telemetry.xruns,
                        master_peak_db: telemetry.peak_db,
                    };
                    (
                        host.snapshot.revisions,
                        host.snapshot.preview.position_samples,
                        host.snapshot.preview.duration_samples,
                    )
                } else {
                    continue;
                };
            emit_event(
                &telemetry_state,
                json!({
                    "type":"meter_frame",
                    "runtime_sequence":telemetry.sequence,
                    "position_samples":position_samples,
                    "duration_samples":duration_samples,
                    "peak_db":telemetry.peak_db,
                    "rms_db":telemetry.rms_db,
                    "cpu_percent":telemetry.cpu_percent,
                    "logical_voices":telemetry.logical_voices,
                    "physical_voices":telemetry.physical_voices,
                    "xruns":telemetry.xruns,
                    "device_state":telemetry.device_state
                    ,"revisions":revisions
                }),
            );
        }
    });

    let app = Router::new()
        .route("/v1/bootstrap", get(bootstrap))
        .route("/v1/projects/open", post(open_project))
        .route("/v1/projects/create", post(create_project))
        .route("/v1/projects/close", post(close_project))
        .route("/v1/projects/recent", get(recent_projects))
        .route("/v1/transactions", post(transaction))
        .route("/v1/build-jobs", post(build))
        .route("/v1/build-jobs/{id}", get(get_build).delete(cancel_build))
        .route("/v1/events", get(websocket))
        .route("/v1/session", get(session_status))
        .route("/", get(frontend_index))
        .route("/{*path}", get(frontend_asset))
        .layer(DefaultBodyLimit::max(8 * 1024 * 1024))
        .layer(ConcurrencyLimitLayer::new(16))
        .layer(middleware::from_fn_with_state(state.clone(), rate_limit))
        .layer(middleware::from_fn_with_state(
            state.clone(),
            security_boundary,
        ))
        .with_state(state.clone());
    let plugin_app = Router::new()
        .route("/plugin/{id}/{*path}", get(plugin_asset))
        .layer(middleware::from_fn_with_state(
            state.clone(),
            plugin_security_boundary,
        ))
        .with_state(state);
    tokio::spawn(async move {
        if let Err(error) = axum::serve(ui_listener, app).await {
            eprintln!("Auralia Editor Host stopped: {error}");
        }
    });
    tokio::spawn(async move {
        if let Err(error) = axum::serve(plugin_listener, plugin_app).await {
            eprintln!("Auralia WebCLAP UI Host stopped: {error}");
        }
    });

    let session_file = if options.automation {
        let session_dir = options.project.join(".auralia/session");
        fs::create_dir_all(&session_dir)?;
        let path = session_dir.join("automation.json");
        let session = AutomationSessionFile {
            schema: EDITOR_API_VERSION.into(),
            url: base_url.clone(),
            plugin_ui_origin: plugin_ui_origin.clone(),
            token: automation_token.clone().expect("automation token"),
            pid: std::process::id(),
            issued_at: iso8601_utc(automation_issued_unix),
            expires_at: iso8601_utc(automation_expires_unix.expect("automation expiry")),
        };
        write_private_session(&path, &serde_json::to_vec_pretty(&session)?)?;
        Some(path)
    } else {
        None
    };
    Ok(RunningEditorHost {
        url,
        plugin_ui_origin,
        token: automation_token.unwrap_or(ui_token),
        session_file,
    })
}

fn build_snapshot(
    project: &EditorProject,
    bundles: &BTreeMap<String, WebClapBundle>,
    plugin_ui_origin: &str,
    ui_session_id: &str,
    no_audio: bool,
) -> AuraliaResult<EditorSnapshot> {
    let mut source_children = Vec::new();
    for symbol in project.language_service().symbols() {
        let relative = relative(
            project.root(),
            &project.root().join(&symbol.definition.path),
        );
        source_children.push(ResourceSummary {
            id: symbol.authoring_id.as_deref().map_or_else(
                || format!("symbol:{relative}#{}:{}", symbol.kind, symbol.name),
                |id| format!("resource:{id}"),
            ),
            name: symbol.name,
            kind: symbol.kind,
            path: relative,
            children: Vec::new(),
        });
    }
    source_children.sort_by(|left, right| {
        (&left.path, &left.kind, &left.name).cmp(&(&right.path, &right.kind, &right.name))
    });
    let media_children = project
        .media_files()
        .iter()
        .map(|path| ResourceSummary {
            id: format!("media:{}", relative(project.root(), path)),
            name: path
                .file_name()
                .unwrap_or_default()
                .to_string_lossy()
                .into_owned(),
            kind: "Audio".into(),
            path: relative(project.root(), path),
            children: Vec::new(),
        })
        .collect();
    let plugins = bundles
        .values()
        .map(|bundle| {
            let module = bundle
                .files
                .iter()
                .find(|file| file.path == "module.wasm")
                .map(|file| file.sha256.clone())
                .unwrap_or_default();
            let kind = match bundle.manifest.plugin_kind {
                Some(WebClapPluginKind::Instrument) => WebClapKind::Instrument,
                Some(WebClapPluginKind::AudioGenerator | WebClapPluginKind::NoteGenerator) => {
                    WebClapKind::Generator
                }
                _ if bundle.manifest.features.iter().any(|value| value == "instrument") => {
                    WebClapKind::Instrument
                }
                _ if bundle.manifest.features.iter().any(|value| value == "generator") => {
                    WebClapKind::Generator
                }
                _ => WebClapKind::Effect,
            };
            let (parameters, parameter_diagnostic) =
                match WebClapInstance::new(bundle.module(), kind, 48_000, 1024, 50_000_000) {
                    Ok(instance) => (
                        instance
                            .parameters()
                            .iter()
                            .map(|parameter| PluginParameterDescriptor {
                                id: parameter.id,
                                name: parameter.name.clone(),
                                module: parameter.module.clone(),
                                min: parameter.min,
                                max: parameter.max,
                                default: parameter.default,
                            })
                            .collect(),
                        None,
                    ),
                    Err(error) => (
                        Vec::new(),
                        Some(format!("AUR-WEBCLAP-PARAM-0001: {error}")),
                    ),
                };
            PluginDescriptor {
                id: bundle.manifest.id.clone(),
                name: bundle.manifest.name.clone(),
                vendor: bundle.manifest.vendor.clone(),
                version: bundle.manifest.version.clone(),
                license: bundle.manifest.license.clone(),
                kind: if bundle
                    .manifest
                    .features
                    .iter()
                    .any(|value| value == "instrument")
                {
                    "Instrument"
                } else {
                    "Audio Effect"
                }
                .into(),
                has_ui: bundle.manifest.has_ui,
                ui_url: bundle.manifest.has_ui.then(|| {
                    let entry = bundle
                        .manifest
                        .ui
                        .as_ref()
                        .and_then(|ui| ui.entry.as_deref())
                        .unwrap_or("ui/index.html");
                    format!(
                        "{plugin_ui_origin}/plugin/{}/{entry}?session_id={ui_session_id}&bundle_hash={}",
                        bundle.manifest.id, bundle.bundle_sha256
                    )
                }),
                file_count: bundle.files.len(),
                module_sha256: module,
                parameters,
                parameter_diagnostic,
            }
        })
        .collect();
    let mut diagnostics = project.language_service().diagnostics().to_vec();
    let (midi_document, midi_notes) = match load_midi_document(project.root()) {
        Ok(value) => value,
        Err(error) => {
            diagnostics.push(LspDiagnostic {
                code: "AUR-MIDI-EDITOR-0001".into(),
                message: error.to_string(),
                location: SourceLocation {
                    path: PathBuf::from("media/midi"),
                    start: 0,
                    end: 0,
                },
            });
            (None, Vec::new())
        }
    };
    let p4_available = std::process::Command::new("p4")
        .arg("-V")
        .output()
        .is_ok_and(|output| output.status.success());
    let revisions = editor_revision_vector(project, bundles, PreviewGeneration(0))?;
    let localization = project
        .check()
        .ok()
        .map(|checked| {
            checked
                .compiled
                .program
                .localization
                .into_iter()
                .map(|table| LocalizationDescriptor {
                    resource_id: table.resource_id.to_string(),
                    locale: table.locale,
                    fallback: table.fallback,
                    entries: table
                        .entries
                        .into_iter()
                        .map(|(logical, localized)| (logical.to_string(), localized.to_string()))
                        .collect(),
                })
                .collect()
        })
        .unwrap_or_default();
    let mut snapshot = EditorSnapshot {
        api_version: EDITOR_API_VERSION.into(),
        project_name: project.manifest().project.name.clone(),
        project_root: project.root().to_string_lossy().into_owned(),
        revisions,
        theme: "dark".into(),
        selected_resource: source_children.first().map(|resource| resource.id.clone()),
        resources: vec![
            ResourceSummary {
                id: "nav:content".into(),
                name: "Content".into(),
                kind: "Section".into(),
                path: "audio".into(),
                children: source_children,
            },
            ResourceSummary {
                id: "nav:media".into(),
                name: "Media".into(),
                kind: "Section".into(),
                path: "media".into(),
                children: media_children,
            },
        ],
        diagnostics,
        plugins,
        midi_notes,
        midi_document,
        localization,
        properties: BTreeMap::new(),
        authoring_document: None,
        preview: PreviewState {
            playing: false,
            position_samples: 0,
            audition_mode: "Isolated".into(),
            context: "A".into(),
            no_audio,
            device_state: if no_audio {
                "no-audio-offline".into()
            } else {
                "unavailable".into()
            },
            generation: PreviewGeneration(0),
            stale: true,
            duration_samples: None,
            loop_enabled: false,
            loop_start_samples: 0,
            loop_end_samples: 0,
        },
        profiler: ProfilerFrame {
            sequence: 0,
            cpu_percent: 0.0,
            voices: 0,
            physical_voices: 0,
            xruns: 0,
            master_peak_db: -120.0,
        },
        build_jobs: Vec::new(),
        p4_available,
        pending_work_units: Vec::new(),
        feature_status: BTreeMap::from([
            ("rooms_portals".into(), "FUTURE — spec 30/53".into()),
            (
                "destructive_waveform".into(),
                "Disabled — metadata edits only".into(),
            ),
            (
                "ai_provider".into(),
                "External VS Code/Codex workflow".into(),
            ),
            ("mcp".into(), "Future extension point".into()),
        ]),
        capabilities: capability_manifest(),
    };
    hydrate_selected_resource(project, &mut snapshot);
    Ok(snapshot)
}

async fn bootstrap(State(state): State<AppState>, headers: HeaderMap) -> Response {
    if !authorized(&state, &headers) {
        return (StatusCode::UNAUTHORIZED, "UI or automation token required").into_response();
    }
    match state.inner.read() {
        Ok(host) => Json(host.snapshot.clone()).into_response(),
        Err(_) => internal_error("Editor state lock poisoned"),
    }
}

async fn open_project(
    State(state): State<AppState>,
    headers: HeaderMap,
    Json(request): Json<OpenProjectRequest>,
) -> Response {
    if !authorized(&state, &headers) {
        return (StatusCode::UNAUTHORIZED, "UI or automation token required").into_response();
    }
    match switch_active_project(&state, &request.path) {
        Ok(response) => Json(response).into_response(),
        Err(error) => project_lifecycle_error(error),
    }
}

async fn create_project(
    State(state): State<AppState>,
    headers: HeaderMap,
    Json(request): Json<CreateProjectRequest>,
) -> Response {
    if !authorized(&state, &headers) {
        return (StatusCode::UNAUTHORIZED, "UI or automation token required").into_response();
    }
    let created = match crate::scaffold::create_project(&request.parent, &request.name) {
        Ok(created) => created,
        Err(error) => return project_lifecycle_error(error),
    };
    match switch_active_project(&state, &created.root) {
        Ok(response) => Json(response).into_response(),
        Err(error) => project_lifecycle_error(error),
    }
}

async fn close_project(State(state): State<AppState>, headers: HeaderMap) -> Response {
    if !authorized(&state, &headers) {
        return (StatusCode::UNAUTHORIZED, "UI or automation token required").into_response();
    }
    let mut host = match state.inner.write() {
        Ok(host) => host,
        Err(_) => return internal_error("Editor state lock poisoned"),
    };
    if host.building || !host.pending_previews.is_empty() {
        return (
            StatusCode::CONFLICT,
            Json(json!({"error":"PROJECT_SWITCH_UNSAFE","message":"Apply or clear pending work and wait for the build before closing"})),
        )
            .into_response();
    }
    if !host.project_open {
        return Json(project_lifecycle_response(&host)).into_response();
    }
    let old_root = host.project.root().to_path_buf();
    if let Err(error) = host.session.save(&old_root) {
        return project_lifecycle_error(error);
    }
    if let Ok(mut watcher) = state._watcher.lock() {
        let _ = watcher.unwatch(&old_root);
    }
    host.project_open = false;
    host.preview_service = None;
    host.pending_previews.clear();
    host.command_cache.clear();
    host.snapshot.project_name = "No Project".into();
    host.snapshot.project_root.clear();
    host.snapshot.revisions = RevisionVector::default();
    host.snapshot.selected_resource = None;
    host.snapshot.resources.clear();
    host.snapshot.diagnostics.clear();
    host.snapshot.plugins.clear();
    host.snapshot.midi_notes.clear();
    host.snapshot.midi_document = None;
    host.snapshot.localization.clear();
    host.snapshot.properties.clear();
    host.snapshot.authoring_document = None;
    host.snapshot.build_jobs.clear();
    host.snapshot.preview.playing = false;
    host.snapshot.preview.stale = true;
    host.snapshot
        .feature_status
        .insert("project_state".into(), "closed".into());
    let response = project_lifecycle_response(&host);
    emit_event(
        &state,
        json!({"type":"project_closed","revisions":host.snapshot.revisions}),
    );
    Json(response).into_response()
}

async fn recent_projects(State(state): State<AppState>, headers: HeaderMap) -> Response {
    if !authorized(&state, &headers) {
        return (StatusCode::UNAUTHORIZED, "UI or automation token required").into_response();
    }
    match state.inner.read() {
        Ok(host) => Json(json!({"recent_projects":host.recent_projects})).into_response(),
        Err(_) => internal_error("Editor state lock poisoned"),
    }
}

fn switch_active_project(
    state: &AppState,
    selected: &Path,
) -> AuraliaResult<ProjectLifecycleResponse> {
    if selected.is_dir() {
        crate::authoring_fs::recover_pending_transactions(selected)?;
    }
    let project = EditorProject::open(selected)?;
    let root = project.root().to_path_buf();
    let mut host = state
        .inner
        .write()
        .map_err(|_| AuraliaError::Internal("Editor state lock poisoned".into()))?;
    if host.building || !host.pending_previews.is_empty() {
        return Err(AuraliaError::InvalidArgument(
            "PROJECT_SWITCH_UNSAFE: apply or clear pending work and wait for the build".into(),
        ));
    }

    let mut bundles = BTreeMap::new();
    for bundle in discover_bundles(project.root(), project.manifest())? {
        bundles.insert(bundle.manifest.id.clone(), bundle);
    }
    let preview_service = project
        .check()
        .ok()
        .and_then(|checked| PreviewService::start(&checked, host.no_audio).ok());
    let session = EditorSession::load(project.root())?;
    let mut snapshot = build_snapshot(
        &project,
        &bundles,
        &host.plugin_ui_origin,
        &host.ui_session_id,
        host.no_audio,
    )?;
    apply_session_to_snapshot(&session, &mut snapshot);
    hydrate_selected_resource(&project, &mut snapshot);
    if let Some(preview) = &preview_service {
        if snapshot.preview.loop_enabled {
            preview.set_loop(
                true,
                snapshot.preview.loop_start_samples,
                snapshot.preview.loop_end_samples,
            )?;
        }
        let telemetry = preview.telemetry();
        snapshot.preview.device_state = telemetry.device_state;
        let generation = PreviewGeneration(preview.generation());
        snapshot.preview.generation = generation;
        snapshot.revisions.preview_generation = generation;
        if let Some(capability) = snapshot.capabilities.get_mut("preview.transport") {
            capability.status = "REAL".into();
            capability.disabled_reason = None;
            capability.backend_contract = Some("/v1/transactions:set_transport".into());
        }
    }

    if let Ok(mut watcher) = state._watcher.lock() {
        let previous = host.project_open.then(|| host.project.root().to_path_buf());
        if let Some(previous) = &previous {
            let _ = watcher.unwatch(previous);
        }
        if let Err(error) = watcher.watch(&root, RecursiveMode::Recursive) {
            if let Some(previous) = previous {
                let _ = watcher.watch(&previous, RecursiveMode::Recursive);
            }
            return Err(AuraliaError::InvalidArgument(format!(
                "file watcher could not switch project: {error}"
            )));
        }
    }

    host.project = project;
    host.project_open = true;
    host.session = session;
    host.snapshot = snapshot;
    host.bundles = bundles;
    host.preview_service = preview_service;
    host.command_cache.clear();
    host.pending_previews.clear();
    host.build_cancellations.clear();
    host.recent_projects.retain(|path| path != &root);
    host.recent_projects.push_front(root);
    host.recent_projects.truncate(20);
    let response = project_lifecycle_response(&host);
    emit_event(
        state,
        json!({"type":"project_opened","revisions":host.snapshot.revisions,"project_root":host.snapshot.project_root}),
    );
    Ok(response)
}

fn project_lifecycle_response(host: &HostState) -> ProjectLifecycleResponse {
    ProjectLifecycleResponse {
        open: host.project_open,
        snapshot: host.snapshot.clone(),
        recent_projects: host.recent_projects.iter().cloned().collect(),
    }
}

fn project_lifecycle_error(error: AuraliaError) -> Response {
    let status = if error.to_string().contains("PROJECT_SWITCH_UNSAFE") {
        StatusCode::CONFLICT
    } else {
        StatusCode::BAD_REQUEST
    };
    (
        status,
        Json(json!({"error":"PROJECT_LIFECYCLE_FAILED","message":error.to_string()})),
    )
        .into_response()
}

async fn plugin_security_boundary(
    State(state): State<AppState>,
    request: Request,
    next: Next,
) -> Response {
    let expected_host = state
        .plugin_ui_origin
        .strip_prefix("http://")
        .unwrap_or(state.plugin_ui_origin.as_ref());
    let host_ok = request
        .headers()
        .get(header::HOST)
        .and_then(|value| value.to_str().ok())
        .is_some_and(|value| value.eq_ignore_ascii_case(expected_host));
    if !host_ok {
        return (StatusCode::BAD_REQUEST, "invalid plugin Host header").into_response();
    }
    let origin_ok = request
        .headers()
        .get(header::ORIGIN)
        .and_then(|value| value.to_str().ok())
        .is_none_or(|value| {
            value == state.ui_origin.as_ref() || value == state.plugin_ui_origin.as_ref()
        });
    if !origin_ok {
        return (StatusCode::FORBIDDEN, "plugin origin is not allowed").into_response();
    }
    next.run(request).await
}

async fn rate_limit(State(state): State<AppState>, request: Request, next: Next) -> Response {
    let now = Instant::now();
    let accepted = state.request_times.lock().is_ok_and(|mut samples| {
        while samples
            .front()
            .is_some_and(|sample| now.duration_since(*sample) >= Duration::from_secs(1))
        {
            samples.pop_front();
        }
        if samples.len() >= 120 {
            false
        } else {
            samples.push_back(now);
            true
        }
    });
    if !accepted {
        return (StatusCode::TOO_MANY_REQUESTS, "session rate limit exceeded").into_response();
    }
    next.run(request).await
}

async fn security_boundary(
    State(state): State<AppState>,
    request: Request,
    next: Next,
) -> Response {
    let expected_host = state
        .ui_origin
        .strip_prefix("http://")
        .unwrap_or(state.ui_origin.as_ref());
    let host_ok = request
        .headers()
        .get(header::HOST)
        .and_then(|value| value.to_str().ok())
        .is_some_and(|value| value.eq_ignore_ascii_case(expected_host));
    if !host_ok {
        return (StatusCode::BAD_REQUEST, "invalid Host header").into_response();
    }
    let origin_ok = request
        .headers()
        .get(header::ORIGIN)
        .and_then(|value| value.to_str().ok())
        .is_none_or(|value| value == state.ui_origin.as_ref());
    if !origin_ok {
        return (StatusCode::FORBIDDEN, "origin is not allowed").into_response();
    }
    next.run(request).await
}

async fn transaction(
    State(state): State<AppState>,
    headers: HeaderMap,
    Json(request): Json<TransactionRequest>,
) -> Response {
    if !authorized(&state, &headers) {
        return (StatusCode::UNAUTHORIZED, "automation token required").into_response();
    }
    if Uuid::parse_str(&request.command_id).is_err() {
        return (StatusCode::BAD_REQUEST, "command_id must be a UUID").into_response();
    }
    let operation_count = match &request.command {
        EditorCommand::SetProperties { properties, .. } => properties.len(),
        _ => 1,
    };
    if operation_count > 10_000 {
        return (
            StatusCode::PAYLOAD_TOO_LARGE,
            "semantic transaction exceeds 10,000 operations",
        )
            .into_response();
    }
    let mut host = match state.inner.write() {
        Ok(host) => host,
        Err(_) => return internal_error("Editor state lock poisoned"),
    };
    if !host.project_open {
        return (
            StatusCode::CONFLICT,
            Json(json!({"error":"PROJECT_CLOSED"})),
        )
            .into_response();
    }
    host.pending_previews
        .retain(|_, preview| preview.created_at.elapsed() < Duration::from_secs(15 * 60));
    let request_hash: [u8; 32] =
        Sha256::digest(serde_json::to_vec(&request).unwrap_or_default()).into();
    if let Some((previous_hash, result)) = host.command_cache.get(&request.command_id) {
        return if previous_hash == &request_hash {
            Json(result.clone()).into_response()
        } else {
            (
                StatusCode::CONFLICT,
                Json(json!({"error":"COMMAND_ID_REUSE","command_id":request.command_id})),
            )
                .into_response()
        };
    }
    if request.expected_revisions.authoring != host.snapshot.revisions.authoring
        || request.expected_revisions.asset_catalog != host.snapshot.revisions.asset_catalog
        || request.expected_revisions.build_input != host.snapshot.revisions.build_input
    {
        return (
            StatusCode::CONFLICT,
            Json(json!({
                "error": "REVISION_CONFLICT",
                "expected_revisions": request.expected_revisions,
                "current_revisions": host.snapshot.revisions,
            })),
        )
            .into_response();
    }
    if request.command_id.trim().is_empty() {
        return (StatusCode::BAD_REQUEST, "command_id is required").into_response();
    }
    if matches!(request.command, EditorCommand::Undo | EditorCommand::Redo) {
        if request.preview {
            return (StatusCode::BAD_REQUEST, "Undo/Redo cannot be previewed").into_response();
        }
        let operation = if matches!(request.command, EditorCommand::Undo) {
            crate::editor_undo::undo(host.project.root())
        } else {
            crate::editor_undo::redo(host.project.root())
        };
        let changed = match operation {
            Ok(Some(id)) => id,
            Ok(None) => {
                return (
                    StatusCode::CONFLICT,
                    Json(json!({"error":"UNDO_REDO_EMPTY"})),
                )
                    .into_response();
            }
            Err(error) => return semantic_error_response(error),
        };
        if let Err(error) = rebuild_after_authoring_commit(&mut host) {
            return semantic_error_response(error);
        }
        let result = CommandResult {
            command_id: request.command_id.clone(),
            accepted: true,
            preview: false,
            revisions: host.snapshot.revisions,
            affected_work_units: Vec::new(),
            diagnostics: vec![format!("restored undo journal entry {changed}")],
            touched_hashes: BTreeMap::new(),
            preview_id: None,
            preview_hash: None,
            source_diffs: Vec::new(),
            snapshot: host.snapshot.clone(),
        };
        host.command_cache
            .insert(request.command_id, (request_hash, result.clone()));
        emit_event(
            &state,
            json!({"type":"project_changed","revisions":result.revisions,"undo_redo":true}),
        );
        return Json(result).into_response();
    }
    let before = host.snapshot.clone();
    let affected = affected_work_units(&host, &request.command);
    let mut next = before.clone();
    let persistent = is_persistent_command(&request.command);
    let mut source_diffs = Vec::new();
    let mut semantic_diagnostics = Vec::new();
    let diagnostics = if persistent {
        let semantic = match lower_semantic_transaction(&host, &request.command) {
            Ok(transaction) => transaction,
            Err(error) => return (StatusCode::BAD_REQUEST, error.to_string()).into_response(),
        };
        let prepared = match semantic.prepare(host.project.root()) {
            Ok(prepared) => prepared,
            Err(error) => return semantic_error_response(error),
        };
        source_diffs = match prepared.source_diffs() {
            Ok(diffs) => diffs,
            Err(error) => return semantic_error_response(error),
        };
        let read_only_files = source_diffs
            .iter()
            .filter(|diff| {
                fs::metadata(&diff.path).is_ok_and(|metadata| metadata.permissions().readonly())
            })
            .map(|diff| relative(host.project.root(), &diff.path))
            .collect::<Vec<_>>();
        if request.preview && !read_only_files.is_empty() {
            semantic_diagnostics.push(format!(
                "P4_CONFIRMATION_REQUIRED: {}",
                read_only_files.join(", ")
            ));
        }
        if !request.preview {
            let Some(preview_id) = request.preview_id.as_deref() else {
                return (
                    StatusCode::PRECONDITION_REQUIRED,
                    Json(json!({"error":"PREVIEW_REQUIRED"})),
                )
                    .into_response();
            };
            let Some(pending) = host.pending_previews.remove(preview_id) else {
                return (
                    StatusCode::CONFLICT,
                    Json(json!({"error":"PREVIEW_EXPIRED","preview_id":preview_id})),
                )
                    .into_response();
            };
            let command_matches = serde_json::to_vec(&pending.command).ok()
                == serde_json::to_vec(&request.command).ok();
            if !command_matches
                || pending.expected_revision != request.expected_revisions.authoring
                || request.preview_hash.as_deref() != Some(pending.preview_hash.as_str())
            {
                return (
                    StatusCode::CONFLICT,
                    Json(json!({"error":"PREVIEW_MISMATCH","preview_id":preview_id})),
                )
                    .into_response();
            }
            if !read_only_files.is_empty() {
                if !request.p4_checkout {
                    return (
                        StatusCode::PRECONDITION_REQUIRED,
                        Json(json!({
                            "error":"P4_CONFIRMATION_REQUIRED",
                            "files":read_only_files,
                        })),
                    )
                        .into_response();
                }
                if let Err(error) = p4_checkout_existing(host.project.root(), &source_diffs) {
                    return (
                        StatusCode::CONFLICT,
                        Json(json!({"error":"P4_CHECKOUT_FAILED","message":error.to_string()})),
                    )
                        .into_response();
                }
            }
            if let Err(error) = prepared.commit() {
                return semantic_error_response(error);
            }
            let journal_warning = crate::editor_undo::record(
                host.project.root(),
                &request.command_id,
                "Semantic Transaction",
                &source_diffs,
            )
            .err()
            .map(|error| format!("AUR-EDITOR-UNDO-0001: {error}"));
            if let Err(error) = rebuild_after_authoring_commit(&mut host) {
                return semantic_error_response(error);
            }
            next = host.snapshot.clone();
            if let Some(warning) = journal_warning {
                semantic_diagnostics.push(warning);
            }
        }
        semantic_diagnostics
    } else {
        match apply_command(&mut next, &request.command).and_then(|diagnostics| {
            apply_preview_command(&host, &request.command)?;
            Ok(diagnostics)
        }) {
            Ok(diagnostics) => diagnostics,
            Err(error) => return (StatusCode::BAD_REQUEST, error.to_string()).into_response(),
        }
    };
    next.pending_work_units = affected.clone();
    let (preview_id, preview_hash) = if request.preview && persistent {
        let preview_id = Uuid::now_v7().to_string();
        let preview_hash = format!(
            "{:x}",
            Sha256::digest(
                serde_json::to_vec(&(request.expected_revisions, &request.command, &source_diffs))
                    .unwrap_or_default()
            )
        );
        host.pending_previews.insert(
            preview_id.clone(),
            PendingPreview {
                command: request.command.clone(),
                expected_revision: request.expected_revisions.authoring,
                preview_hash: preview_hash.clone(),
                created_at: Instant::now(),
            },
        );
        (Some(preview_id), Some(preview_hash))
    } else {
        (None, None)
    };
    if !request.preview && !persistent {
        host.snapshot = next.clone();
        let mut refreshed = host.snapshot.clone();
        if matches!(&request.command, EditorCommand::SelectResource { .. }) {
            hydrate_selected_resource(&host.project, &mut refreshed);
        }
        host.snapshot = refreshed.clone();
        next = refreshed;
        update_session_from_snapshot(&mut host);
        if let Err(error) = host.session.save(host.project.root()) {
            return semantic_error_response(error);
        }
        emit_event(
            &state,
            json!({"type":"snapshot","revisions":next.revisions,"command_id":request.command_id}),
        );
    } else if !request.preview {
        emit_event(
            &state,
            json!({"type":"project_changed","revisions":next.revisions,"command_id":request.command_id}),
        );
    }
    let touched_hashes = touched_file_hashes(&host, &affected);
    let api_source_diffs = source_diffs
        .iter()
        .cloned()
        .map(|mut diff| {
            if let Ok(relative) = diff.path.strip_prefix(host.project.root()) {
                diff.path = relative.to_path_buf();
            }
            diff
        })
        .collect();
    let result = CommandResult {
        command_id: request.command_id,
        accepted: true,
        preview: request.preview,
        revisions: next.revisions,
        affected_work_units: affected,
        diagnostics,
        touched_hashes,
        preview_id,
        preview_hash,
        source_diffs: api_source_diffs,
        snapshot: next,
    };
    host.command_cache
        .insert(result.command_id.clone(), (request_hash, result.clone()));
    Json(result).into_response()
}

async fn build(
    State(state): State<AppState>,
    headers: HeaderMap,
    request: Option<Json<BuildRequest>>,
) -> Response {
    if !authorized(&state, &headers) {
        return (StatusCode::UNAUTHORIZED, "automation token required").into_response();
    }
    let request = request.map(|Json(request)| request).unwrap_or_default();
    let (root, profile, target, bank, id, cancellation) = {
        let mut host = match state.inner.write() {
            Ok(host) => host,
            Err(_) => return internal_error("Editor state lock poisoned"),
        };
        if !host.project_open {
            return (
                StatusCode::CONFLICT,
                Json(json!({"error":"PROJECT_CLOSED"})),
            )
                .into_response();
        }
        if host.building {
            return (
                StatusCode::CONFLICT,
                "only one Bank build may run per Editor session",
            )
                .into_response();
        }
        if request.expected_revisions.is_some_and(|expected| {
            expected.authoring != host.snapshot.revisions.authoring
                || expected.asset_catalog != host.snapshot.revisions.asset_catalog
                || expected.build_input != host.snapshot.revisions.build_input
        }) {
            return (
                StatusCode::CONFLICT,
                Json(json!({
                    "error":"BUILD_INPUT_REVISION_CONFLICT",
                    "current_revisions":host.snapshot.revisions,
                })),
            )
                .into_response();
        }
        host.building = true;
        let id = Uuid::now_v7().to_string();
        let profile = request
            .profile
            .or_else(|| host.profile.clone())
            .unwrap_or_else(|| host.project.manifest().build.default_profile.clone());
        let target = request.target;
        let bank = request.bank;
        let cancellation = Arc::new(AtomicBool::new(false));
        host.build_cancellations
            .insert(id.clone(), cancellation.clone());
        let input_revision = host.snapshot.revisions.build_input;
        host.snapshot.build_jobs.push(BuildJob {
            id: id.clone(),
            status: "running".into(),
            profile: profile.clone(),
            bank: bank.clone(),
            progress: 0.05,
            message: "Build queued".into(),
            output: None,
            artifact_sha256: None,
            artifact_bytes: None,
            resource_count: None,
            cancel_requested: false,
            input_revision,
            artifact: None,
        });
        (
            host.project.root().to_path_buf(),
            profile,
            target,
            bank,
            id,
            cancellation,
        )
    };
    let state_for_job = state.clone();
    let id_for_job = id.clone();
    tokio::spawn(async move {
        update_build_stage(&state_for_job, &id_for_job, 0.15, "Compiler started");
        let cancel_for_job = cancellation.clone();
        let staging = root.join(".auralia/session/builds").join(&id_for_job);
        let result = tokio::task::spawn_blocking(move || {
            if cancel_for_job.load(Ordering::Acquire) {
                return Err(AuraliaError::InvalidArgument("build cancelled".into()));
            }
            fs::create_dir_all(&staging)?;
            let published = (|| {
                let staged_bank = staging.join("artifact.abank");
                let staged = crate::toolchain::build_project_named(
                    &root,
                    Some(&profile),
                    target.as_deref(),
                    Some(&staged_bank),
                    bank.as_deref(),
                )?;
                if cancel_for_job.load(Ordering::Acquire) {
                    return Err(AuraliaError::InvalidArgument("build cancelled".into()));
                }
                crate::toolchain::publish_staged_build(&root, &staged)
            })();
            let _ = fs::remove_dir_all(&staging);
            published
        })
        .await;
        match result {
            Ok(Ok(result)) => finish_build(&state_for_job, &id_for_job, Some(result), None),
            Ok(Err(error)) => {
                finish_build(&state_for_job, &id_for_job, None, Some(error.to_string()))
            }
            Err(error) => finish_build(&state_for_job, &id_for_job, None, Some(error.to_string())),
        }
    });
    get_build(State(state), headers, AxumPath(id)).await
}

fn update_build_stage(state: &AppState, id: &str, progress: f32, message: &str) {
    if let Ok(mut host) = state.inner.write() {
        let revisions = host.snapshot.revisions;
        if let Some(job) = host.snapshot.build_jobs.iter_mut().find(|job| job.id == id) {
            job.progress = progress;
            job.message = message.into();
        }
        emit_event(
            state,
            json!({"type":"build_stage","id":id,"progress":progress,"message":message,"revisions":revisions}),
        );
    }
}

fn finish_build(
    state: &AppState,
    id: &str,
    result: Option<crate::toolchain::BuildResult>,
    error: Option<String>,
) {
    if let Ok(mut host) = state.inner.write() {
        host.building = false;
        let cancelled = host
            .build_cancellations
            .remove(id)
            .is_some_and(|token| token.load(Ordering::Acquire));
        let revisions = host.snapshot.revisions;
        if let Some(job) = host.snapshot.build_jobs.iter_mut().find(|job| job.id == id) {
            job.progress = 1.0;
            if cancelled {
                job.status = "cancelled".into();
                job.message = "Build cancelled; last-good artifact retained".into();
            } else if let Some(result) = result {
                job.status = "succeeded".into();
                job.message = "Bank build complete and artifact re-opened".into();
                job.output = Some(result.bank_path.to_string_lossy().into_owned());
                job.artifact_bytes = Some(result.bank_size as u64);
                job.resource_count = Some(result.resource_count);
                job.artifact_sha256 = fs::read(&result.bank_path)
                    .ok()
                    .map(|bytes| format!("{:x}", Sha256::digest(bytes)));
                match artifact_evidence(&result) {
                    Ok(evidence) => job.artifact = Some(evidence),
                    Err(error) => {
                        job.status = "failed".into();
                        job.message = format!("Artifact readback failed: {error}");
                    }
                }
            } else {
                job.status = "failed".into();
                job.message = error.unwrap_or_else(|| "Bank build failed".into());
            }
            let status = job.status.clone();
            emit_event(
                state,
                json!({"type":"build_completed","id":id,"status":status,"progress":1.0,"revisions":revisions}),
            );
        }
    }
}

fn artifact_evidence(result: &crate::toolchain::BuildResult) -> AuraliaResult<ArtifactEvidence> {
    use crate::bank::{Bank, BankFlags, ResourceType, core_supported_features};
    let bytes: Arc<[u8]> = fs::read(&result.bank_path)?.into();
    let bank = Bank::parse(bytes, &core_supported_features())?;
    bank.verify_all_payloads()?;
    let resources = bank
        .entries
        .iter()
        .map(|entry| ArtifactResourceEvidence {
            resource_id: entry.resource_id.to_string(),
            resource_type: format!("{:?}", entry.resource_type),
            stored_bytes: entry.stored_size,
            decoded_bytes: entry.decoded_size,
            why_included: match entry.resource_type {
                ResourceType::Manifest => "Bank root manifest".into(),
                ResourceType::Media => "Reachable media from an exported/default event".into(),
                ResourceType::WasmModule | ResourceType::PluginManifest => {
                    "Reachable WebCLAP processor or playable".into()
                }
                _ => "Required runtime table in the compiler closure".into(),
            },
        })
        .collect::<Vec<_>>();
    let current_ids = resources
        .iter()
        .map(|resource| resource.resource_id.clone())
        .collect::<std::collections::BTreeSet<_>>();
    let previous_ids = result
        .previous_resource_ids
        .iter()
        .cloned()
        .collect::<std::collections::BTreeSet<_>>();
    let added = current_ids.difference(&previous_ids).count();
    let removed = previous_ids.difference(&current_ids).count();
    let current_sha = format!("{:x}", Sha256::digest(fs::read(&result.bank_path)?));
    let (patchability, build_diff) = if let Some(previous_sha) = &result.previous_artifact_sha256 {
        if previous_sha == &current_sha {
            (
                "Patchable: artifact is byte-identical".into(),
                vec!["No artifact changes".into()],
            )
        } else if removed == 0 {
            (
                "Patchable: retained resource closure with additive/payload changes".into(),
                vec![
                    format!("{added} resource(s) added"),
                    "Payload bytes changed".into(),
                ],
            )
        } else {
            (
                format!("Not Patchable: {removed} resource(s) were removed from the closure"),
                vec![
                    format!("{added} resource(s) added"),
                    format!("{removed} resource(s) removed"),
                ],
            )
        }
    } else {
        (
            "Baseline artifact; no prior build to compare".into(),
            vec!["Initial published build".into()],
        )
    };
    Ok(ArtifactEvidence {
        bank_id: bank.bank_id.to_string(),
        bank_name: bank.manifest.name.clone(),
        build_target: bank.manifest.build_target.clone(),
        build_profile: bank.manifest.build_profile.clone(),
        exports: bank
            .manifest
            .exports
            .iter()
            .map(|(name, id)| (name.clone(), id.to_string()))
            .collect(),
        default_entry: bank.manifest.default_entry.map(|id| id.to_string()),
        resources,
        self_playable: bank.flags.contains(BankFlags::SELF_PLAYABLE),
        presentation_table: bank.manifest.presentation_table.map(|id| id.to_string()),
        patchability,
        build_diff,
    })
}

async fn get_build(
    State(state): State<AppState>,
    headers: HeaderMap,
    AxumPath(id): AxumPath<String>,
) -> Response {
    if !authorized(&state, &headers) {
        return (StatusCode::UNAUTHORIZED, "automation token required").into_response();
    }
    match state.inner.read() {
        Ok(host) => host
            .snapshot
            .build_jobs
            .iter()
            .find(|job| job.id == id)
            .cloned()
            .map(Json)
            .map(IntoResponse::into_response)
            .unwrap_or_else(|| (StatusCode::NOT_FOUND, "build job not found").into_response()),
        Err(_) => internal_error("Editor state lock poisoned"),
    }
}

async fn cancel_build(
    State(state): State<AppState>,
    headers: HeaderMap,
    AxumPath(id): AxumPath<String>,
) -> Response {
    if !authorized(&state, &headers) {
        return (StatusCode::UNAUTHORIZED, "automation token required").into_response();
    }
    if let Ok(mut host) = state.inner.write() {
        let cancellation = host.build_cancellations.get(&id).cloned();
        if let Some(cancellation) = cancellation {
            cancellation.store(true, Ordering::Release);
            if let Some(job) = host.snapshot.build_jobs.iter_mut().find(|job| job.id == id) {
                job.cancel_requested = true;
                job.message = "Cancellation requested".into();
                return Json(job.clone()).into_response();
            }
        }
        return (StatusCode::NOT_FOUND, "running build job not found").into_response();
    }
    internal_error("Editor state lock poisoned")
}

async fn websocket(State(state): State<AppState>, ws: WebSocketUpgrade) -> Response {
    ws.on_upgrade(move |mut socket| async move {
        let authenticated = tokio::time::timeout(Duration::from_secs(5), socket.recv())
            .await
            .ok()
            .flatten()
            .and_then(Result::ok)
            .and_then(|message| match message {
                Message::Text(text) => serde_json::from_str::<Value>(&text).ok(),
                _ => None,
            })
            .is_some_and(|value| {
                value.get("type").and_then(Value::as_str) == Some("authenticate")
                    && value
                        .get("token")
                        .and_then(Value::as_str)
                        .is_some_and(|token| authorized_token(&state, token))
            });
        if !authenticated {
            let _ = socket.send(Message::Close(None)).await;
            return;
        }
        if socket
            .send(Message::Text(
                json!({"type":"authenticated","protocol":EDITOR_API_VERSION})
                    .to_string()
                    .into(),
            ))
            .await
            .is_err()
        {
            return;
        }
        let mut events = state.events.subscribe();
        loop {
            match events.recv().await {
                Ok(event) => {
                    if socket.send(Message::Text(event.into())).await.is_err() {
                        break;
                    }
                }
                Err(broadcast::error::RecvError::Lagged(skipped)) => {
                    let event = json!({
                        "type":"resync_required",
                        "sequence":state.event_sequence.load(Ordering::Acquire),
                        "skipped":skipped,
                        "snapshot":"/v1/bootstrap"
                    });
                    if socket
                        .send(Message::Text(event.to_string().into()))
                        .await
                        .is_err()
                    {
                        break;
                    }
                }
                Err(broadcast::error::RecvError::Closed) => break,
            }
        }
    })
}

async fn session_status(State(state): State<AppState>, headers: HeaderMap) -> Response {
    if !authorized(&state, &headers) {
        return (StatusCode::UNAUTHORIZED, "UI or automation token required").into_response();
    }
    let session = state
        .inner
        .read()
        .ok()
        .map(|host| host.session.clone())
        .unwrap_or_default();
    Json(json!({
        "version": EDITOR_API_VERSION,
        "plugin_ui_origin": state.plugin_ui_origin.as_ref(),
        "pid": std::process::id(),
        "session": session,
    }))
    .into_response()
}

async fn frontend_index(State(state): State<AppState>) -> Response {
    serve_frontend(&state, "index.html")
}

async fn frontend_asset(
    State(state): State<AppState>,
    AxumPath(path): AxumPath<String>,
) -> Response {
    serve_frontend(&state, &path)
}

fn serve_frontend(state: &AppState, requested: &str) -> Response {
    let requested = safe_relative(requested).unwrap_or_else(|| PathBuf::from("index.html"));
    let path = state.ui_root.join(&requested);
    let path = if path.is_file() {
        path
    } else {
        state.ui_root.join("index.html")
    };
    match fs::read(&path) {
        Ok(bytes) => response_with_headers(
            bytes,
            content_type(&path),
            "default-src 'self'; img-src 'self' data:; style-src 'self' 'unsafe-inline'; script-src 'self'; connect-src 'self' ws:; frame-src http://127.0.0.1:*",
        ),
        Err(_) => (
            StatusCode::SERVICE_UNAVAILABLE,
            "Editor UI is not built. Run pnpm --dir editor/ui build.",
        )
            .into_response(),
    }
}

async fn plugin_asset(
    State(state): State<AppState>,
    AxumPath((id, path)): AxumPath<(String, String)>,
    Query(query): Query<PluginAssetQuery>,
    headers: HeaderMap,
) -> Response {
    let path = match safe_relative(&path) {
        Some(path) => path.to_string_lossy().replace('\\', "/"),
        None => return (StatusCode::BAD_REQUEST, "invalid plugin asset path").into_response(),
    };
    if Path::new(&path)
        .extension()
        .is_some_and(|extension| extension.eq_ignore_ascii_case("svg"))
    {
        return (
            StatusCode::UNSUPPORTED_MEDIA_TYPE,
            "SVG UI assets are disabled",
        )
            .into_response();
    }
    let host = match state.inner.read() {
        Ok(host) => host,
        Err(_) => return internal_error("Editor state lock poisoned"),
    };
    let Some(bundle) = host.bundles.get(&id) else {
        return (StatusCode::NOT_FOUND, "plugin not found").into_response();
    };
    let expected_credential = format!("{}.{}", host.ui_session_id, bundle.bundle_sha256);
    let query_credential = query
        .session_id
        .as_deref()
        .zip(query.bundle_hash.as_deref())
        .map(|(session, hash)| format!("{session}.{hash}"));
    let cookie_credential = headers
        .get(header::COOKIE)
        .and_then(|value| value.to_str().ok())
        .and_then(|cookies| {
            cookies.split(';').find_map(|cookie| {
                let (name, value) = cookie.trim().split_once('=')?;
                (name == "auralia_plugin_session").then_some(value.to_owned())
            })
        });
    let supplied = query_credential.as_deref().or(cookie_credential.as_deref());
    if !supplied
        .is_some_and(|value| constant_time_eq(value.as_bytes(), expected_credential.as_bytes()))
    {
        return (StatusCode::UNAUTHORIZED, "invalid WebCLAP UI session").into_response();
    }
    let Some(bytes) = bundle.ui_asset(&path) else {
        return (StatusCode::NOT_FOUND, "plugin asset not found").into_response();
    };
    let csp = if bundle.dialect == WebClapDialect::CanonicalV1 {
        "default-src 'none'; script-src 'self'; style-src 'self'; img-src 'self' data:; font-src 'self'; media-src 'none'; object-src 'none'; frame-src 'none'; base-uri 'none'; form-action 'none'; navigate-to 'none'; connect-src 'none'; frame-ancestors http://127.0.0.1:*"
    } else {
        "default-src 'none'; script-src 'self'; style-src 'self' 'unsafe-inline'; img-src 'self' data:; font-src 'self'; media-src 'none'; object-src 'none'; frame-src 'none'; base-uri 'none'; form-action 'none'; navigate-to 'none'; connect-src 'none'; frame-ancestors http://127.0.0.1:*"
    };
    let mut response = response_with_headers(bytes.to_vec(), content_type(Path::new(&path)), csp);
    if query_credential.is_some() {
        let cookie = format!(
            "auralia_plugin_session={expected_credential}; HttpOnly; SameSite=Strict; Path=/plugin/{id}/"
        );
        if let Ok(value) = HeaderValue::from_str(&cookie) {
            response.headers_mut().insert(header::SET_COOKIE, value);
        }
    }
    response
}

#[derive(Debug, Default, Deserialize)]
struct PluginAssetQuery {
    session_id: Option<String>,
    bundle_hash: Option<String>,
}

fn is_persistent_command(command: &EditorCommand) -> bool {
    matches!(
        command,
        EditorCommand::SetProperty { .. }
            | EditorCommand::SetProperties { .. }
            | EditorCommand::AddMidiNote { .. }
            | EditorCommand::MoveMidiNote { .. }
            | EditorCommand::ResizeMidiNote { .. }
            | EditorCommand::DeleteMidiNote { .. }
            | EditorCommand::QuantizeMidi { .. }
            | EditorCommand::TransposeMidi { .. }
            | EditorCommand::SetMidiNote { .. }
            | EditorCommand::AddMidiCc { .. }
            | EditorCommand::AddMidiPitchBend { .. }
            | EditorCommand::DeleteMidiEvent { .. }
            | EditorCommand::HumanizeMidi { .. }
            | EditorCommand::SetMidiLoop { .. }
            | EditorCommand::SetMidiRouting { .. }
    )
}

fn apply_preview_command(host: &HostState, command: &EditorCommand) -> AuraliaResult<()> {
    if !matches!(
        command,
        EditorCommand::SetTransport { .. } | EditorCommand::SetLoop { .. }
    ) {
        return Ok(());
    }
    let preview = host
        .preview_service
        .as_ref()
        .ok_or_else(|| AuraliaError::InvalidArgument("Preview Runtime is unavailable".into()))?;
    match command {
        EditorCommand::SetTransport {
            playing,
            position_samples,
        } => {
            if !playing && position_samples == &Some(0) {
                return preview.stop();
            }
            if let Some(position) = position_samples {
                preview.seek_samples(*position)?;
            }
            if *playing {
                let selected = host
                    .snapshot
                    .selected_resource
                    .as_deref()
                    .and_then(|id| find_resource(&host.snapshot.resources, id))
                    .ok_or_else(|| {
                        AuraliaError::InvalidArgument("no preview resource selected".into())
                    })?;
                preview.play_or_resume(&selected.name)?;
            } else {
                preview.set_playing(false)?;
            }
        }
        EditorCommand::SetLoop {
            enabled,
            start_samples,
            end_samples,
        } => preview.set_loop(*enabled, *start_samples, *end_samples)?,
        _ => return Ok(()),
    }
    Ok(())
}

fn lower_semantic_transaction(
    host: &HostState,
    command: &EditorCommand,
) -> AuraliaResult<SemanticTransaction> {
    if is_midi_command(command) {
        return lower_midi_transaction(host, command);
    }
    let (resource_id, properties) = match command {
        EditorCommand::SetProperty {
            resource_id,
            property,
            value,
        } => (
            resource_id,
            BTreeMap::from([(property.clone(), value.clone())]),
        ),
        EditorCommand::SetProperties {
            resource_id,
            properties,
        } => (resource_id, properties.clone()),
        _ => {
            return Err(AuraliaError::InvalidArgument(
                "command is not a persistent semantic edit".into(),
            ));
        }
    };
    if properties.is_empty() || properties.len() > 10_000 {
        return Err(AuraliaError::InvalidArgument(
            "property transaction must contain 1..=10000 operations".into(),
        ));
    }
    let resource = find_resource(&host.snapshot.resources, resource_id).ok_or_else(|| {
        AuraliaError::InvalidArgument(format!("resource not found: {resource_id}"))
    })?;
    if matches!(resource.kind.as_str(), "Section" | "Audio") {
        return Err(AuraliaError::InvalidArgument(format!(
            "{} does not support semantic properties",
            resource.kind
        )));
    }
    let relative = PathBuf::from(&resource.path);
    let full = host.project.root().join(&relative);
    let mut operations = Vec::with_capacity(properties.len());
    for (property, value) in properties {
        if !valid_property_name(&property) {
            return Err(AuraliaError::InvalidArgument(format!(
                "invalid property name {property}"
            )));
        }
        operations.push(SemanticOperation::SetProperty {
            path: relative.clone(),
            symbol: resource.name.clone(),
            property: property.clone(),
            value: property_value_to_source(&property, &value)?,
        });
    }
    Ok(SemanticTransaction {
        base_revision: host.snapshot.revisions.authoring.0.to_string(),
        touched_file_hashes: BTreeMap::from([(
            relative,
            format!("{:x}", Sha256::digest(fs::read(full)?)),
        )]),
        operations,
        author: "Auralia Studio".into(),
        reason: "Inspector property edit".into(),
    })
}

fn is_midi_command(command: &EditorCommand) -> bool {
    matches!(
        command,
        EditorCommand::AddMidiNote { .. }
            | EditorCommand::MoveMidiNote { .. }
            | EditorCommand::ResizeMidiNote { .. }
            | EditorCommand::DeleteMidiNote { .. }
            | EditorCommand::QuantizeMidi { .. }
            | EditorCommand::TransposeMidi { .. }
            | EditorCommand::SetMidiNote { .. }
            | EditorCommand::AddMidiCc { .. }
            | EditorCommand::AddMidiPitchBend { .. }
            | EditorCommand::DeleteMidiEvent { .. }
            | EditorCommand::HumanizeMidi { .. }
            | EditorCommand::SetMidiLoop { .. }
            | EditorCommand::SetMidiRouting { .. }
    )
}

fn lower_midi_transaction(
    host: &HostState,
    command: &EditorCommand,
) -> AuraliaResult<SemanticTransaction> {
    let relative = host
        .snapshot
        .midi_document
        .as_deref()
        .map(PathBuf::from)
        .ok_or_else(|| {
            AuraliaError::InvalidArgument(
                "No .aem.json MIDI document is available; create/import one first".into(),
            )
        })?;
    let full = host.project.root().join(&relative);
    let mut source: MidiSource = serde_json::from_slice(&fs::read(&full)?)?;
    source.validate_and_sort()?;
    match command {
        EditorCommand::AddMidiNote { note } => {
            validate_note(note)?;
            let note_id = midi_note_id(&note.id);
            if source.events.iter().any(|event| event.note_id == note_id) {
                return Err(AuraliaError::InvalidArgument(format!(
                    "MIDI NoteId {note_id} already exists"
                )));
            }
            let serial = next_midi_serial(&source);
            source.events.push(MidiEvent {
                tick: note.start_tick,
                kind: MidiEventKind::NoteOn,
                channel: note.channel,
                flags: 0,
                id_or_note: u32::from(note.key),
                value0: i32::from(note.velocity),
                value1: 0,
                insertion_serial: serial,
                note_id,
                extensions: BTreeMap::new(),
            });
            source.events.push(MidiEvent {
                tick: note.start_tick.saturating_add(note.duration_tick),
                kind: MidiEventKind::NoteOff,
                channel: note.channel,
                flags: 0,
                id_or_note: u32::from(note.key),
                value0: 0,
                value1: 0,
                insertion_serial: serial.saturating_add(1),
                note_id,
                extensions: BTreeMap::new(),
            });
        }
        EditorCommand::MoveMidiNote {
            note_id,
            start_tick,
            key,
        } => {
            let (on, off) = midi_pair_indices(&source, midi_note_id(note_id))?;
            let duration = source.events[off].tick - source.events[on].tick;
            source.events[on].tick = *start_tick;
            source.events[off].tick = start_tick.saturating_add(duration);
            source.events[on].id_or_note = u32::from(*key);
            source.events[off].id_or_note = u32::from(*key);
        }
        EditorCommand::ResizeMidiNote {
            note_id,
            duration_tick,
        } => {
            if *duration_tick == 0 {
                return Err(AuraliaError::InvalidArgument(
                    "MIDI note duration must be positive".into(),
                ));
            }
            let (on, off) = midi_pair_indices(&source, midi_note_id(note_id))?;
            source.events[off].tick = source.events[on].tick.saturating_add(*duration_tick);
        }
        EditorCommand::DeleteMidiNote { note_id } => {
            let id = midi_note_id(note_id);
            let before = source.events.len();
            source.events.retain(|event| event.note_id != id);
            if source.events.len() + 2 != before {
                return Err(AuraliaError::InvalidArgument("MIDI note not found".into()));
            }
        }
        EditorCommand::QuantizeMidi { grid_ticks } => {
            if *grid_ticks == 0 {
                return Err(AuraliaError::InvalidArgument(
                    "quantize grid is zero".into(),
                ));
            }
            for id in midi_note_ids(&source) {
                let (on, off) = midi_pair_indices(&source, id)?;
                let duration = source.events[off].tick - source.events[on].tick;
                let start = ((source.events[on].tick + grid_ticks / 2) / grid_ticks) * grid_ticks;
                source.events[on].tick = start;
                source.events[off].tick = start.saturating_add(duration);
            }
        }
        EditorCommand::TransposeMidi { semitones } => {
            for event in &mut source.events {
                if matches!(event.kind, MidiEventKind::NoteOn | MidiEventKind::NoteOff) {
                    event.id_or_note =
                        (event.id_or_note as i32 + i32::from(*semitones)).clamp(0, 127) as u32;
                }
            }
        }
        EditorCommand::SetMidiNote {
            note_id,
            velocity,
            channel,
        } => {
            let (on, off) = midi_pair_indices(&source, midi_note_id(note_id))?;
            if let Some(velocity) = velocity {
                source.events[on].value0 = i32::from(*velocity);
            }
            if let Some(channel) = channel {
                if *channel > 15 {
                    return Err(AuraliaError::InvalidArgument(
                        "MIDI channel must be 0..15".into(),
                    ));
                }
                source.events[on].channel = *channel;
                source.events[off].channel = *channel;
            }
        }
        EditorCommand::AddMidiCc {
            tick,
            channel,
            controller,
            value,
        } => {
            let insertion_serial = next_midi_serial(&source);
            source.events.push(MidiEvent {
                tick: *tick,
                kind: MidiEventKind::Cc,
                channel: *channel,
                flags: 0,
                id_or_note: u32::from(*controller),
                value0: i32::from(*value),
                value1: 0,
                insertion_serial,
                note_id: 0,
                extensions: BTreeMap::new(),
            });
        }
        EditorCommand::AddMidiPitchBend {
            tick,
            channel,
            value,
        } => {
            let insertion_serial = next_midi_serial(&source);
            source.events.push(MidiEvent {
                tick: *tick,
                kind: MidiEventKind::PitchBend,
                channel: *channel,
                flags: 0,
                id_or_note: 0,
                value0: i32::from(*value),
                value1: 0,
                insertion_serial,
                note_id: 0,
                extensions: BTreeMap::new(),
            });
        }
        EditorCommand::DeleteMidiEvent { insertion_serial } => {
            let before = source.events.len();
            source.events.retain(|event| {
                event.insertion_serial != *insertion_serial
                    || matches!(event.kind, MidiEventKind::NoteOn | MidiEventKind::NoteOff)
            });
            if source.events.len() == before {
                return Err(AuraliaError::InvalidArgument(
                    "MIDI automation event not found (notes must be deleted as pairs)".into(),
                ));
            }
        }
        EditorCommand::HumanizeMidi {
            timing_ticks,
            velocity,
            seed,
        } => {
            if *timing_ticks < 0 || *velocity > 127 {
                return Err(AuraliaError::InvalidArgument(
                    "invalid Humanize range".into(),
                ));
            }
            for id in midi_note_ids(&source) {
                let (on, off) = midi_pair_indices(&source, id)?;
                let timing = deterministic_signed(*seed, id, 0, *timing_ticks);
                let velocity_delta = deterministic_signed(*seed, id, 1, i32::from(*velocity));
                source.events[on].tick =
                    (source.events[on].tick as i128 + i128::from(timing)).max(0) as u64;
                source.events[off].tick =
                    (source.events[off].tick as i128 + i128::from(timing)).max(1) as u64;
                source.events[on].value0 =
                    (source.events[on].value0 + velocity_delta).clamp(1, 127);
            }
        }
        EditorCommand::SetMidiLoop {
            enabled,
            start_tick,
            end_tick,
        } => {
            if *enabled && start_tick >= end_tick {
                return Err(AuraliaError::InvalidArgument(
                    "MIDI loop must use a non-empty half-open range".into(),
                ));
            }
            source
                .extensions
                .insert("loop_enabled".into(), Value::Bool(*enabled));
            source
                .extensions
                .insert("loop_start_tick".into(), Value::from(*start_tick));
            source
                .extensions
                .insert("loop_end_tick".into(), Value::from(*end_tick));
        }
        EditorCommand::SetMidiRouting { instrument } => {
            if instrument.is_empty()
                || !instrument
                    .bytes()
                    .all(|byte| byte.is_ascii_alphanumeric() || matches!(byte, b'_' | b'.' | b':'))
            {
                return Err(AuraliaError::InvalidArgument(
                    "invalid MIDI instrument routing symbol".into(),
                ));
            }
            source
                .extensions
                .insert("instrument".into(), Value::String(instrument.clone()));
        }
        _ => return Err(AuraliaError::InvalidArgument("not a MIDI command".into())),
    }
    source.validate_and_sort()?;
    Ok(SemanticTransaction {
        base_revision: host.snapshot.revisions.authoring.0.to_string(),
        touched_file_hashes: BTreeMap::from([(
            relative.clone(),
            format!("{:x}", Sha256::digest(fs::read(&full)?)),
        )]),
        operations: vec![SemanticOperation::ReplaceMidiSource {
            path: relative,
            source,
        }],
        author: "Auralia Studio".into(),
        reason: "MIDI batch edit".into(),
    })
}

fn midi_note_id(value: &str) -> u64 {
    value
        .parse::<u64>()
        .ok()
        .filter(|id| *id != 0)
        .unwrap_or_else(|| {
            let digest = Sha256::digest(value.as_bytes());
            u64::from_be_bytes(digest[..8].try_into().expect("eight bytes")).max(1)
        })
}

fn next_midi_serial(source: &MidiSource) -> u64 {
    source
        .events
        .iter()
        .map(|event| event.insertion_serial)
        .max()
        .unwrap_or(0)
        .saturating_add(1)
}

fn midi_note_ids(source: &MidiSource) -> Vec<u64> {
    let mut ids = source
        .events
        .iter()
        .filter_map(|event| (event.note_id != 0).then_some(event.note_id))
        .collect::<Vec<_>>();
    ids.sort_unstable();
    ids.dedup();
    ids
}

fn midi_pair_indices(source: &MidiSource, note_id: u64) -> AuraliaResult<(usize, usize)> {
    let on = source
        .events
        .iter()
        .position(|event| event.note_id == note_id && event.kind == MidiEventKind::NoteOn);
    let off = source
        .events
        .iter()
        .position(|event| event.note_id == note_id && event.kind == MidiEventKind::NoteOff);
    on.zip(off)
        .filter(|(on, off)| source.events[*off].tick > source.events[*on].tick)
        .ok_or_else(|| AuraliaError::InvalidArgument(format!("MIDI NoteId {note_id} not found")))
}

fn deterministic_signed(seed: u64, id: u64, lane: u8, range: i32) -> i32 {
    if range == 0 {
        return 0;
    }
    let mut hash = Sha256::new();
    hash.update(seed.to_le_bytes());
    hash.update(id.to_le_bytes());
    hash.update([lane]);
    let digest = hash.finalize();
    let width = u64::try_from(range)
        .unwrap_or(0)
        .saturating_mul(2)
        .saturating_add(1);
    i32::try_from(u64::from_le_bytes(digest[..8].try_into().unwrap()) % width).unwrap_or(0) - range
}

fn valid_property_name(value: &str) -> bool {
    !value.is_empty()
        && value
            .bytes()
            .all(|byte| byte.is_ascii_alphanumeric() || byte == b'_')
        && value.as_bytes()[0].is_ascii_alphabetic()
}

fn property_value_to_source(property: &str, value: &Value) -> AuraliaResult<String> {
    match value {
        Value::Bool(value) => Ok(value.to_string()),
        Value::Number(value) => {
            let number = value.to_string();
            Ok(match property {
                "gain_db" | "virtualization_threshold_db" => format!("{number}dB"),
                "pitch_semitone" => format!("{number}st"),
                _ => number,
            })
        }
        Value::String(value)
            if !value.is_empty()
                && value.bytes().all(|byte| {
                    byte.is_ascii_alphanumeric() || matches!(byte, b'_' | b':' | b'.')
                }) =>
        {
            Ok(value.clone())
        }
        Value::String(value) => serde_json::to_string(value).map_err(Into::into),
        Value::Null => Err(AuraliaError::InvalidArgument(
            "use an explicit unset operation instead of null".into(),
        )),
        Value::Array(_) | Value::Object(_) => Err(AuraliaError::InvalidArgument(
            "structured property values require a typed operation".into(),
        )),
    }
}

fn find_resource<'a>(resources: &'a [ResourceSummary], id: &str) -> Option<&'a ResourceSummary> {
    resources.iter().find_map(|resource| {
        (resource.id == id)
            .then_some(resource)
            .or_else(|| find_resource(&resource.children, id))
    })
}

fn rebuild_after_authoring_commit(host: &mut HostState) -> AuraliaResult<()> {
    let root = host.project.root().to_path_buf();
    let previous = host.snapshot.clone();
    let project = EditorProject::open(&root)?;
    let mut bundles = BTreeMap::new();
    for bundle in discover_bundles(project.root(), project.manifest())? {
        bundles.insert(bundle.manifest.id.clone(), bundle);
    }
    let mut snapshot = build_snapshot(
        &project,
        &bundles,
        &host.plugin_ui_origin,
        &host.ui_session_id,
        host.no_audio,
    )?;
    snapshot.theme = previous.theme;
    snapshot.selected_resource = previous.selected_resource;
    snapshot.preview = previous.preview;
    snapshot.build_jobs = previous.build_jobs;
    if let Some(preview) = &host.preview_service {
        match project.check().and_then(|checked| preview.reload(&checked)) {
            Ok(generation) => {
                let generation = PreviewGeneration(generation);
                snapshot.preview.generation = generation;
                snapshot.revisions.preview_generation = generation;
                snapshot.preview.stale = false;
                if let Some(capability) = snapshot.capabilities.get_mut("preview.transport") {
                    capability.status = "REAL".into();
                    capability.disabled_reason = None;
                    capability.backend_contract = Some("/v1/transactions:set_transport".into());
                }
            }
            Err(_) => snapshot.preview.stale = true,
        }
    }
    hydrate_selected_resource(&project, &mut snapshot);
    host.project = project;
    host.bundles = bundles;
    host.snapshot = snapshot;
    Ok(())
}

fn apply_session_to_snapshot(session: &EditorSession, snapshot: &mut EditorSnapshot) {
    snapshot.theme = session.theme.clone();
    snapshot.preview.audition_mode = session.audition_mode.clone();
    snapshot.preview.context = session.audition_context.clone();
    snapshot.preview.loop_enabled = session.loop_enabled;
    snapshot.preview.loop_start_samples = session.loop_start_samples;
    snapshot.preview.loop_end_samples = session.loop_end_samples;
    if let Some(selected) = session
        .selected_resource
        .as_deref()
        .filter(|id| find_resource(&snapshot.resources, id).is_some())
    {
        snapshot.selected_resource = Some(selected.to_owned());
    }
}

fn update_session_from_snapshot(host: &mut HostState) {
    host.session.theme = host.snapshot.theme.clone();
    host.session.selected_resource = host.snapshot.selected_resource.clone();
    host.session.audition_mode = host.snapshot.preview.audition_mode.clone();
    host.session.audition_context = host.snapshot.preview.context.clone();
    host.session.loop_enabled = host.snapshot.preview.loop_enabled;
    host.session.loop_start_samples = host.snapshot.preview.loop_start_samples;
    host.session.loop_end_samples = host.snapshot.preview.loop_end_samples;
}

fn hydrate_selected_resource(project: &EditorProject, snapshot: &mut EditorSnapshot) {
    hydrate_selected_properties(project, snapshot);
    hydrate_authoring_document(project, snapshot);
}

fn hydrate_selected_properties(project: &EditorProject, snapshot: &mut EditorSnapshot) {
    snapshot.properties.clear();
    let Some(selected) = snapshot.selected_resource.as_deref() else {
        return;
    };
    let Some(resource) = find_resource(&snapshot.resources, selected) else {
        return;
    };
    let relative = Path::new(&resource.path);
    let Some(source) = project.language_service().source_text(relative) else {
        return;
    };
    snapshot.properties = extract_local_properties(source, &resource.kind, &resource.name);
}

fn hydrate_authoring_document(project: &EditorProject, snapshot: &mut EditorSnapshot) {
    snapshot.authoring_document = None;
    let Some(selected) = snapshot.selected_resource.as_deref() else {
        return;
    };
    let Some(resource) = find_resource(&snapshot.resources, selected).cloned() else {
        return;
    };
    let kind = resource.kind.to_ascii_lowercase();
    if !matches!(kind.as_str(), "event" | "playable" | "audio" | "timeline") {
        return;
    }
    snapshot.authoring_document = Some(match project.check() {
        Ok(checked) => project_authoring_document(project, &checked.compiled, &resource)
            .unwrap_or_else(|error| {
                unavailable_authoring_document(
                    &resource,
                    format!("Compiled authoring projection is unavailable: {error}"),
                )
            }),
        Err(error) => unavailable_authoring_document(
            &resource,
            format!("Compiled authoring projection is unavailable: {error}"),
        ),
    });
}

fn unavailable_authoring_document(
    resource: &ResourceSummary,
    message: impl Into<String>,
) -> AuthoringDocument {
    AuthoringDocument {
        resource_id: resource.id.clone(),
        name: resource.name.clone(),
        kind: resource.kind.clone(),
        source_path: resource.path.clone(),
        route: Vec::new(),
        nodes: Vec::new(),
        references: Vec::new(),
        metadata: BTreeMap::new(),
        capability_message: Some(message.into()),
    }
}

fn project_authoring_document(
    project: &EditorProject,
    compiled: &CompileOutput,
    resource: &ResourceSummary,
) -> AuraliaResult<AuthoringDocument> {
    let kind = resource.kind.to_ascii_lowercase();
    if kind == "audio" && resource.id.starts_with("media:") {
        return project_media_asset_document(project, compiled, resource);
    }
    let resource_id = compiled_resource_id(project, compiled, resource).ok_or_else(|| {
        AuraliaError::InvalidArgument(format!(
            "Compiled ResourceId was not found for {} {}",
            resource.kind, resource.name
        ))
    })?;
    match kind.as_str() {
        "event" | "playable" => project_event_document(compiled, resource, resource_id),
        "audio" => project_audio_document(compiled, resource, resource_id),
        "timeline" => project_timeline_document(compiled, resource, resource_id),
        _ => Err(AuraliaError::InvalidArgument(format!(
            "{} has no authoring document projection",
            resource.kind
        ))),
    }
}

fn compiled_resource_id(
    project: &EditorProject,
    compiled: &CompileOutput,
    resource: &ResourceSummary,
) -> Option<ResourceId> {
    let authoring_id = resource.id.strip_prefix("resource:");
    compiled.source_spans.iter().find_map(|(resource_id, span)| {
        let path = relative(project.root(), &span.path);
        let symbol_matches = span.symbol.rsplit("::").next() == Some(resource.name.as_str());
        let matches = authoring_id.map_or(symbol_matches && path == resource.path, |id| {
            span.authoring_id.to_string().eq_ignore_ascii_case(id)
        });
        matches.then_some(*resource_id)
    })
}

fn project_event_document(
    compiled: &CompileOutput,
    resource: &ResourceSummary,
    resource_id: ResourceId,
) -> AuraliaResult<AuthoringDocument> {
    let event = compiled
        .program
        .events
        .iter()
        .find(|event| event.resource_id == resource_id)
        .ok_or_else(|| {
            AuraliaError::InvalidArgument(format!("Event IR was not found for {}", resource.name))
        })?;
    let mut references = Vec::new();
    let mut stack = BTreeSet::new();
    let root = project_node_summary(
        compiled,
        event.root,
        None,
        &mut stack,
        &mut references,
    );
    let route = bus_route(&compiled.program, event.output_bus);
    if let Some(bus) = compiled
        .program
        .buses
        .get(event.output_bus.as_usize().unwrap_or(usize::MAX))
    {
        references.push(resource_reference(compiled, bus.resource_id));
    }
    let categories = event
        .categories
        .iter()
        .filter_map(|index| {
            compiled
                .program
                .categories
                .get(index.as_usize()?)
                .map(|category| {
                    references.push(resource_reference(compiled, category.resource_id));
                    category.name.clone()
                })
        })
        .collect::<Vec<_>>();
    sort_references(&mut references);
    let mut metadata = BTreeMap::new();
    metadata.insert("output_bus".into(), json!(route.last()));
    metadata.insert("categories".into(), json!(categories));
    metadata.insert("flags".into(), Value::from(event.flags));
    metadata.insert(
        "playable".into(),
        Value::Bool(resource.kind.eq_ignore_ascii_case("playable")),
    );
    metadata.insert(
        "projected_node_count".into(),
        Value::from(count_projected_nodes(&root) as u64),
    );
    Ok(AuthoringDocument {
        resource_id: resource_id.to_string(),
        name: resource.name.clone(),
        kind: resource.kind.clone(),
        source_path: resource.path.clone(),
        route,
        nodes: vec![root],
        references,
        metadata,
        capability_message: Some(
            "Compiled Event projection is read-only; typed structural mutations are not connected"
                .into(),
        ),
    })
}

fn project_audio_document(
    compiled: &CompileOutput,
    resource: &ResourceSummary,
    resource_id: ResourceId,
) -> AuraliaResult<AuthoringDocument> {
    let node_index = compiled
        .program
        .nodes
        .iter()
        .position(|node| {
            node.stable_identity == resource_id.0
                && matches!(&node.payload, NodePayload::AudioSource { .. })
        })
        .map(|index| NodeIndex(index as u32))
        .ok_or_else(|| {
            AuraliaError::InvalidArgument(format!("Audio IR was not found for {}", resource.name))
        })?;
    let media = node_media_descriptor(&compiled.program, node_index).ok_or_else(|| {
        AuraliaError::InvalidArgument(format!("Media IR was not found for {}", resource.name))
    })?;
    let mut references = Vec::new();
    let mut stack = BTreeSet::new();
    let node = project_node_summary(
        compiled,
        node_index,
        None,
        &mut stack,
        &mut references,
    );
    let self_reference = resource_reference(compiled, resource_id);
    references.retain(|reference| reference != &self_reference);
    sort_references(&mut references);
    Ok(AuthoringDocument {
        resource_id: resource_id.to_string(),
        name: resource.name.clone(),
        kind: resource.kind.clone(),
        source_path: resource.path.clone(),
        route: Vec::new(),
        nodes: vec![node],
        references,
        metadata: media_metadata(media),
        capability_message: Some(
            "Compiled Audio metadata is read-only; waveform peaks and non-destructive edits are not connected"
                .into(),
        ),
    })
}

fn project_media_asset_document(
    project: &EditorProject,
    compiled: &CompileOutput,
    resource: &ResourceSummary,
) -> AuraliaResult<AuthoringDocument> {
    let bytes = fs::read(project.root().join(&resource.path))?;
    let source_sha256: [u8; 32] = Sha256::digest(bytes).into();
    let media = compiled
        .program
        .media
        .iter()
        .find(|media| media.source_sha256 == source_sha256)
        .ok_or_else(|| {
            AuraliaError::InvalidArgument(format!(
                "{} is not in the compiled media closure",
                resource.path
            ))
        })?;
    let detail = media_detail(media);
    Ok(AuthoringDocument {
        resource_id: media.resource_id.to_string(),
        name: resource.name.clone(),
        kind: "audio_asset".into(),
        source_path: resource.path.clone(),
        route: Vec::new(),
        nodes: vec![AuthoringNodeSummary {
            id: format!("media:{}", media.resource_id),
            kind: "AudioSource".into(),
            label: resource.name.clone(),
            detail: Some(detail),
            weight: None,
            children: Vec::new(),
        }],
        references: Vec::new(),
        metadata: media_metadata(media),
        capability_message: Some(
            "Compiled Asset metadata is read-only; waveform peaks and import operations are not connected"
                .into(),
        ),
    })
}

fn project_timeline_document(
    compiled: &CompileOutput,
    resource: &ResourceSummary,
    resource_id: ResourceId,
) -> AuraliaResult<AuthoringDocument> {
    let timeline_index = compiled
        .program
        .timelines
        .iter()
        .position(|timeline| timeline.resource_id == resource_id)
        .map(|index| TimelineIndex(index as u32))
        .ok_or_else(|| {
            AuraliaError::InvalidArgument(format!(
                "Timeline IR was not found for {}",
                resource.name
            ))
        })?;
    let timeline = &compiled.program.timelines[timeline_index.0 as usize];
    let mut references = Vec::new();
    let mut stack = BTreeSet::new();
    let root = project_timeline_summary(
        compiled,
        timeline_index,
        None,
        &mut stack,
        &mut references,
    );
    sort_references(&mut references);
    Ok(AuthoringDocument {
        resource_id: resource_id.to_string(),
        name: resource.name.clone(),
        kind: resource.kind.clone(),
        source_path: resource.path.clone(),
        route: Vec::new(),
        nodes: vec![root],
        references,
        metadata: timeline_metadata(timeline),
        capability_message: Some(
            "Compiled Timeline projection is read-only; typed Timeline mutations are not connected"
                .into(),
        ),
    })
}

fn project_node_summary(
    compiled: &CompileOutput,
    index: NodeIndex,
    weight: Option<f32>,
    stack: &mut BTreeSet<u32>,
    references: &mut Vec<String>,
) -> AuthoringNodeSummary {
    let Some(node_offset) = index.as_usize() else {
        return missing_node_summary(index, weight, "Invalid node reference");
    };
    let Some(node) = compiled.program.nodes.get(node_offset) else {
        return missing_node_summary(index, weight, "Node index is outside the compiled IR");
    };
    let id = format!(
        "node:{}:{}",
        index.0,
        encode_hex_bytes(&node.stable_identity)
    );
    if !stack.insert(index.0) {
        return AuthoringNodeSummary {
            id,
            kind: "Cycle".into(),
            label: "Cyclic node reference".into(),
            detail: Some(format!("NodeIndex {} was visited recursively", index.0)),
            weight,
            children: Vec::new(),
        };
    }
    let mut children = Vec::new();
    let (label, detail) = match &node.payload {
        NodePayload::AudioSource {
            media,
            start_source_sample,
            end_source_sample,
            loop_start,
            loop_end,
        } => {
            let authored_id = ResourceId(node.stable_identity);
            let label = resource_label(compiled, authored_id);
            references.push(resource_reference(compiled, authored_id));
            let detail = compiled
                .program
                .media
                .get(media.as_usize().unwrap_or(usize::MAX))
                .map(|descriptor| {
                    references.push(resource_reference(compiled, descriptor.resource_id));
                    format!(
                        "{} · source {}..{} · loop {}..{}",
                        media_detail(descriptor),
                        start_source_sample,
                        end_source_sample.map_or_else(|| "end".into(), |value| value.to_string()),
                        loop_start.map_or_else(|| "none".into(), |value| value.to_string()),
                        loop_end.map_or_else(|| "none".into(), |value| value.to_string())
                    )
                })
                .unwrap_or_else(|| format!("Missing MediaDescriptorIndex {}", media.0));
            (label, Some(detail))
        }
        NodePayload::ExternalSource {
            slot,
            missing_policy,
            timeout,
            fallback,
        } => {
            references.push(resource_reference(compiled, *slot));
            if fallback.is_valid() {
                children.push(project_node_summary(
                    compiled, *fallback, None, stack, references,
                ));
            }
            (
                resource_label(compiled, *slot),
                Some(format!(
                    "External source · {:?} · timeout {} ticks",
                    missing_policy, timeout.0
                )),
            )
        }
        NodePayload::Random {
            mode,
            children: child_indices,
            weights,
            avoid_last,
        } => {
            let total_weight = weights.iter().copied().sum::<f32>();
            for (child_offset, child) in child_indices.iter().enumerate() {
                let normalized_weight = weights.get(child_offset).copied().map(|weight| {
                    if total_weight > 0.0 {
                        weight / total_weight
                    } else {
                        0.0
                    }
                });
                let mut child_summary = project_node_summary(
                    compiled,
                    *child,
                    normalized_weight,
                    stack,
                    references,
                );
                child_summary.id = format!("{id}:choice:{child_offset}:{}", child_summary.id);
                children.push(child_summary);
            }
            (
                "Random".into(),
                Some(format!(
                    "{:?} · {} choices · avoid last {}",
                    mode,
                    child_indices.len(),
                    avoid_last
                )),
            )
        }
        NodePayload::Sequence {
            children: child_indices,
        } => {
            for (child_offset, child) in child_indices.iter().enumerate() {
                let mut child_summary = project_node_summary(
                    compiled, *child, None, stack, references,
                );
                child_summary.id = format!("{id}:step:{child_offset}:{}", child_summary.id);
                children.push(child_summary);
            }
            (
                "Sequence".into(),
                Some(format!("{} ordered children", child_indices.len())),
            )
        }
        NodePayload::Layer {
            children: child_indices,
        } => {
            for (child_offset, child) in child_indices.iter().enumerate() {
                let mut child_summary = project_node_summary(
                    compiled, *child, None, stack, references,
                );
                child_summary.id = format!("{id}:layer:{child_offset}:{}", child_summary.id);
                children.push(child_summary);
            }
            (
                "Layer".into(),
                Some(format!("{} simultaneous children", child_indices.len())),
            )
        }
        NodePayload::Switch {
            control,
            cases,
            default,
        } => {
            references.push(resource_reference(compiled, *control));
            let control_definition = compiled
                .program
                .controls
                .iter()
                .find(|definition| definition.resource_id == *control);
            for (case_offset, (case_value, child)) in cases.iter().enumerate() {
                let case_label = control_definition
                    .and_then(|definition| definition.enum_values.get(*case_value as usize))
                    .cloned()
                    .unwrap_or_else(|| case_value.to_string());
                children.push(AuthoringNodeSummary {
                    id: format!("{id}:case:{case_offset}:{case_value}"),
                    kind: "SwitchCase".into(),
                    label: case_label,
                    detail: Some(format!("Enum value {case_value}")),
                    weight: None,
                    children: vec![project_node_summary(
                        compiled, *child, None, stack, references,
                    )],
                });
            }
            if default.is_valid() && !cases.iter().any(|(_, child)| child == default) {
                children.push(AuthoringNodeSummary {
                    id: format!("{id}:default"),
                    kind: "SwitchDefault".into(),
                    label: "Default".into(),
                    detail: None,
                    weight: None,
                    children: vec![project_node_summary(
                        compiled, *default, None, stack, references,
                    )],
                });
            }
            (
                format!("Switch · {}", resource_label(compiled, *control)),
                Some(format!("{} cases", cases.len())),
            )
        }
        NodePayload::Blend1D {
            parameter,
            curve,
            release,
            points,
        } => {
            references.push(resource_reference(compiled, *parameter));
            for (point, child) in points {
                children.push(AuthoringNodeSummary {
                    id: format!("{id}:point:{}", point.to_bits()),
                    kind: "BlendPoint".into(),
                    label: format!("Input {point}"),
                    detail: None,
                    weight: None,
                    children: vec![project_node_summary(
                        compiled, *child, None, stack, references,
                    )],
                });
            }
            (
                format!("Blend · {}", resource_label(compiled, *parameter)),
                Some(format!(
                    "{:?} · release {} ticks · {} points",
                    curve,
                    release.0,
                    points.len()
                )),
            )
        }
        NodePayload::Timeline { timeline } => {
            if timeline.is_valid() {
                children.push(project_timeline_summary(
                    compiled, *timeline, None, stack, references,
                ));
            }
            let label = compiled
                .program
                .timelines
                .get(timeline.as_usize().unwrap_or(usize::MAX))
                .map(|value| resource_label(compiled, value.resource_id))
                .unwrap_or_else(|| format!("TimelineIndex {}", timeline.0));
            if let Some(value) = compiled
                .program
                .timelines
                .get(timeline.as_usize().unwrap_or(usize::MAX))
            {
                references.push(resource_reference(compiled, value.resource_id));
            }
            (label, Some("Timeline playback".into()))
        }
        NodePayload::Instrument { plugin } => {
            references.push(resource_reference(compiled, *plugin));
            (
                resource_label(compiled, *plugin),
                Some("WebCLAP instrument".into()),
            )
        }
        NodePayload::Generator { plugin } => {
            references.push(resource_reference(compiled, *plugin));
            (
                resource_label(compiled, *plugin),
                Some("WebCLAP generator".into()),
            )
        }
        NodePayload::Reference { target } => {
            references.push(resource_reference(compiled, *target));
            let target_node = compiled
                .program
                .events
                .iter()
                .find(|event| event.resource_id == *target)
                .map(|event| event.root)
                .or_else(|| {
                    compiled
                        .program
                        .nodes
                        .iter()
                        .position(|node| node.stable_identity == (*target).0)
                        .map(|offset| NodeIndex(offset as u32))
                });
            if let Some(target_node) = target_node.filter(|target_node| *target_node != index) {
                children.push(project_node_summary(
                    compiled,
                    target_node,
                    None,
                    stack,
                    references,
                ));
            }
            (
                resource_label(compiled, *target),
                Some("Resource reference".into()),
            )
        }
        NodePayload::Scatter {
            source,
            max_simultaneous,
        } => {
            children.push(project_node_summary(
                compiled, *source, None, stack, references,
            ));
            (
                "Scatter".into(),
                Some(format!("Maximum {} simultaneous voices", max_simultaneous)),
            )
        }
    };
    stack.remove(&index.0);
    AuthoringNodeSummary {
        id,
        kind: format!("{:?}", node.kind),
        label,
        detail,
        weight,
        children,
    }
}

fn missing_node_summary(
    index: NodeIndex,
    weight: Option<f32>,
    detail: impl Into<String>,
) -> AuthoringNodeSummary {
    AuthoringNodeSummary {
        id: format!("node:{}", index.0),
        kind: "Missing".into(),
        label: "Missing compiled node".into(),
        detail: Some(detail.into()),
        weight,
        children: Vec::new(),
    }
}

fn project_timeline_summary(
    compiled: &CompileOutput,
    timeline_index: TimelineIndex,
    weight: Option<f32>,
    stack: &mut BTreeSet<u32>,
    references: &mut Vec<String>,
) -> AuthoringNodeSummary {
    let Some(timeline) = compiled
        .program
        .timelines
        .get(timeline_index.as_usize().unwrap_or(usize::MAX))
    else {
        return AuthoringNodeSummary {
            id: format!("timeline:{}", timeline_index.0),
            kind: "Missing".into(),
            label: "Missing Timeline".into(),
            detail: Some("Timeline index is outside the compiled IR".into()),
            weight,
            children: Vec::new(),
        };
    };
    let id = format!("timeline:{}", timeline.resource_id);
    let mut children = timeline
        .tempo
        .iter()
        .enumerate()
        .map(|(index, tempo)| AuthoringNodeSummary {
            id: format!("{id}:tempo:{index}"),
            kind: "TempoSegment".into(),
            label: format!("{} BPM", tempo.bpm),
            detail: Some(format!(
                "Start {} ticks · {}/{}",
                tempo.start.0, tempo.numerator, tempo.denominator
            )),
            weight: None,
            children: Vec::new(),
        })
        .collect::<Vec<_>>();
    for item in &timeline.items {
        let item_id = format!("{id}:item:{}", item.insertion_serial);
        let item_detail = format!(
            "Track {} · start {} ticks · duration {} ticks",
            item.track, item.start.0, item.duration.0
        );
        children.push(match &item.kind {
            TimelineItemKind::Play(node) => AuthoringNodeSummary {
                id: item_id,
                kind: "TimelinePlay".into(),
                label: "Play".into(),
                detail: Some(item_detail),
                weight: None,
                children: vec![project_node_summary(
                    compiled, *node, None, stack, references,
                )],
            },
            TimelineItemKind::Marker(marker) => AuthoringNodeSummary {
                id: item_id,
                kind: "Marker".into(),
                label: format!("Marker {marker}"),
                detail: Some(item_detail),
                weight: None,
                children: Vec::new(),
            },
            TimelineItemKind::Action(action) => {
                let (label, action_detail) = action_summary(compiled, action, references);
                AuthoringNodeSummary {
                    id: item_id,
                    kind: "Action".into(),
                    label,
                    detail: Some(format!("{item_detail} · {action_detail}")),
                    weight: None,
                    children: Vec::new(),
                }
            }
        });
    }
    AuthoringNodeSummary {
        id,
        kind: "Timeline".into(),
        label: resource_label(compiled, timeline.resource_id),
        detail: Some(format!(
            "{} items · {} tempo segments",
            timeline.items.len(),
            timeline.tempo.len()
        )),
        weight,
        children,
    }
}

fn action_summary(
    compiled: &CompileOutput,
    action: &Action,
    references: &mut Vec<String>,
) -> (String, String) {
    match action {
        Action::Play(target) => {
            references.push(resource_reference(compiled, *target));
            (
                format!("Play {}", resource_label(compiled, *target)),
                "Event action".into(),
            )
        }
        Action::Stop { target, fade } => {
            references.push(resource_reference(compiled, *target));
            (
                format!("Stop {}", resource_label(compiled, *target)),
                format!("Fade {} ticks", fade.0),
            )
        }
        Action::Pause(target) => {
            references.push(resource_reference(compiled, *target));
            (
                format!("Pause {}", resource_label(compiled, *target)),
                "Event action".into(),
            )
        }
        Action::Resume(target) => {
            references.push(resource_reference(compiled, *target));
            (
                format!("Resume {}", resource_label(compiled, *target)),
                "Event action".into(),
            )
        }
        Action::SetParameter { target, value } => {
            references.push(resource_reference(compiled, *target));
            (
                format!("Set {}", resource_label(compiled, *target)),
                format!("Value {value}"),
            )
        }
        Action::RampParameter {
            target,
            value,
            duration,
        } => {
            references.push(resource_reference(compiled, *target));
            (
                format!("Ramp {}", resource_label(compiled, *target)),
                format!("Value {value} over {} ticks", duration.0),
            )
        }
        Action::SetState { target, value } => {
            references.push(resource_reference(compiled, *target));
            (
                format!("Set State {}", resource_label(compiled, *target)),
                format!("Enum value {value}"),
            )
        }
        Action::SetSwitch { target, value } => {
            references.push(resource_reference(compiled, *target));
            (
                format!("Set Switch {}", resource_label(compiled, *target)),
                format!("Enum value {value}"),
            )
        }
        Action::ApplySnapshot {
            target,
            weight,
            fade,
        } => {
            references.push(resource_reference(compiled, *target));
            (
                format!("Apply {}", resource_label(compiled, *target)),
                format!("Weight {weight} · fade {} ticks", fade.0),
            )
        }
        Action::ReleaseSnapshot { target, fade } => {
            references.push(resource_reference(compiled, *target));
            (
                format!("Release {}", resource_label(compiled, *target)),
                format!("Fade {} ticks", fade.0),
            )
        }
        Action::EmitCallback(callback) => {
            (format!("Callback {callback}"), "Emit callback".into())
        }
        Action::Trigger(trigger) => (format!("Trigger {trigger}"), "Emit trigger".into()),
    }
}

fn node_media_descriptor(
    program: &Program,
    node_index: NodeIndex,
) -> Option<&crate::ir::MediaDescriptor> {
    let node = program.nodes.get(node_index.as_usize()?)?;
    let NodePayload::AudioSource { media, .. } = &node.payload else {
        return None;
    };
    program.media.get(media.as_usize()?)
}

fn media_metadata(media: &crate::ir::MediaDescriptor) -> BTreeMap<String, Value> {
    let mut metadata = BTreeMap::new();
    metadata.insert("sample_rate".into(), Value::from(media.sample_rate));
    metadata.insert("channels".into(), Value::from(media.channels));
    metadata.insert("frame_count".into(), Value::from(media.decoded_frames));
    metadata.insert("decoded_frames".into(), Value::from(media.decoded_frames));
    metadata.insert(
        "duration_samples".into(),
        Value::from(media.decoded_frames),
    );
    metadata.insert(
        "duration_seconds".into(),
        if media.sample_rate == 0 {
            Value::Null
        } else {
            json!(media.decoded_frames as f64 / f64::from(media.sample_rate))
        },
    );
    metadata.insert("loop_start".into(), json!(media.loop_start));
    metadata.insert("loop_end".into(), json!(media.loop_end));
    metadata.insert("class".into(), json!(format!("{:?}", media.class)));
    metadata.insert(
        "residency".into(),
        json!(format!("{:?}", media.residency)),
    );
    metadata.insert(
        "prefetch_ticks".into(),
        Value::from(media.prefetch.0),
    );
    metadata.insert(
        "encoding".into(),
        json!(format!("{:?}", media.encoding)),
    );
    metadata.insert(
        "source_sha256".into(),
        Value::String(encode_hex_bytes(&media.source_sha256)),
    );
    metadata
}

fn media_detail(media: &crate::ir::MediaDescriptor) -> String {
    format!(
        "{} Hz · {} ch · {} frames · {:?}/{:?}",
        media.sample_rate,
        media.channels,
        media.decoded_frames,
        media.class,
        media.residency
    )
}

fn timeline_metadata(timeline: &crate::ir::Timeline) -> BTreeMap<String, Value> {
    let mut metadata = BTreeMap::new();
    let duration = timeline
        .items
        .iter()
        .map(|item| item.start.0.saturating_add(item.duration.0))
        .max()
        .unwrap_or(0);
    let track_count = timeline
        .items
        .iter()
        .map(|item| item.track)
        .collect::<BTreeSet<_>>()
        .len();
    metadata.insert("item_count".into(), Value::from(timeline.items.len() as u64));
    metadata.insert("track_count".into(), Value::from(track_count as u64));
    metadata.insert("duration_ticks".into(), Value::from(duration));
    metadata.insert(
        "tempo_segment_count".into(),
        Value::from(timeline.tempo.len() as u64),
    );
    metadata.insert("flags".into(), Value::from(timeline.flags));
    if let Some(tempo) = timeline.tempo.first() {
        metadata.insert("tempo_bpm".into(), json!(tempo.bpm));
        metadata.insert(
            "time_signature".into(),
            Value::String(format!("{}/{}", tempo.numerator, tempo.denominator)),
        );
    }
    metadata.insert(
        "tempo".into(),
        Value::Array(
            timeline
                .tempo
                .iter()
                .map(|tempo| {
                    json!({
                        "start_ticks": tempo.start.0,
                        "bpm": tempo.bpm,
                        "numerator": tempo.numerator,
                        "denominator": tempo.denominator,
                    })
                })
                .collect(),
        ),
    );
    metadata
}

fn bus_route(program: &Program, mut index: BusIndex) -> Vec<String> {
    let mut route = Vec::new();
    let mut visited = BTreeSet::new();
    while let Some(offset) = index.as_usize() {
        if !visited.insert(index.0) {
            break;
        }
        let Some(bus) = program.buses.get(offset) else {
            break;
        };
        route.push(bus.name.clone());
        index = bus.parent;
    }
    route.reverse();
    route
}

fn resource_label(compiled: &CompileOutput, resource_id: ResourceId) -> String {
    if let Some(presentation) = compiled
        .program
        .presentation
        .iter()
        .find(|entry| entry.resource_id == resource_id)
    {
        return presentation.display_name.clone();
    }
    if let Some(span) = compiled.source_spans.get(&resource_id) {
        return span.display.clone();
    }
    if let Some(event) = compiled
        .program
        .events
        .iter()
        .find(|event| event.resource_id == resource_id)
    {
        return event.name.clone();
    }
    if let Some(control) = compiled
        .program
        .controls
        .iter()
        .find(|control| control.resource_id == resource_id)
    {
        return control.name.clone();
    }
    if let Some(bus) = compiled
        .program
        .buses
        .iter()
        .find(|bus| bus.resource_id == resource_id)
    {
        return bus.name.clone();
    }
    if let Some(category) = compiled
        .program
        .categories
        .iter()
        .find(|category| category.resource_id == resource_id)
    {
        return category.name.clone();
    }
    if let Some(snapshot) = compiled
        .program
        .snapshots
        .iter()
        .find(|snapshot| snapshot.resource_id == resource_id)
    {
        return snapshot.name.clone();
    }
    if let Some(plugin) = compiled
        .program
        .plugins
        .iter()
        .find(|plugin| plugin.resource_id == resource_id)
    {
        return plugin.name.clone();
    }
    if let Some((media_index, _)) = compiled
        .program
        .media
        .iter()
        .enumerate()
        .find(|(_, media)| media.resource_id == resource_id)
    {
        if let Some(node) = compiled.program.nodes.iter().find(|node| {
            matches!(
                &node.payload,
                NodePayload::AudioSource { media, .. } if media.0 as usize == media_index
            )
        }) {
            let authored_id = ResourceId(node.stable_identity);
            if authored_id != resource_id {
                return resource_label(compiled, authored_id);
            }
        }
    }
    resource_id.to_string()
}

fn resource_reference(compiled: &CompileOutput, resource_id: ResourceId) -> String {
    let kind = if compiled
        .program
        .events
        .iter()
        .any(|event| event.resource_id == resource_id)
    {
        "event"
    } else if let Some(control) = compiled
        .program
        .controls
        .iter()
        .find(|control| control.resource_id == resource_id)
    {
        match control.kind {
            ControlKind::Parameter => "parameter",
            ControlKind::State => "state",
            ControlKind::Switch => "switch",
        }
    } else if compiled
        .program
        .buses
        .iter()
        .any(|bus| bus.resource_id == resource_id)
    {
        "bus"
    } else if compiled
        .program
        .categories
        .iter()
        .any(|category| category.resource_id == resource_id)
    {
        "category"
    } else if compiled
        .program
        .snapshots
        .iter()
        .any(|snapshot| snapshot.resource_id == resource_id)
    {
        "snapshot"
    } else if compiled
        .program
        .timelines
        .iter()
        .any(|timeline| timeline.resource_id == resource_id)
    {
        "timeline"
    } else if compiled
        .program
        .plugins
        .iter()
        .any(|plugin| plugin.resource_id == resource_id)
    {
        "plugin"
    } else if compiled
        .program
        .media
        .iter()
        .any(|media| media.resource_id == resource_id)
    {
        "media"
    } else if let Some(node) = compiled
        .program
        .nodes
        .iter()
        .find(|node| node.stable_identity == resource_id.0)
    {
        match &node.payload {
            NodePayload::AudioSource { .. } => "audio",
            NodePayload::Instrument { .. } => "instrument",
            NodePayload::Generator { .. } => "generator",
            _ => "resource",
        }
    } else {
        "resource"
    };
    format!("{kind}:{}", resource_label(compiled, resource_id))
}

fn sort_references(references: &mut Vec<String>) {
    references.sort();
    references.dedup();
}

fn count_projected_nodes(node: &AuthoringNodeSummary) -> usize {
    1 + node
        .children
        .iter()
        .map(count_projected_nodes)
        .sum::<usize>()
}

fn encode_hex_bytes(bytes: &[u8]) -> String {
    bytes.iter().map(|byte| format!("{byte:02x}")).collect()
}

fn extract_local_properties(source: &str, kind: &str, name: &str) -> BTreeMap<String, Value> {
    use crate::syntax::{LosslessCst, TokenKind};
    let cst = LosslessCst::parse(source.to_owned());
    let tokens: Vec<_> = cst
        .tokens()
        .iter()
        .filter(|token| !matches!(token.kind, TokenKind::Whitespace | TokenKind::Comment))
        .collect();
    let Some(declaration) = tokens.windows(2).position(|pair| {
        &source[pair[0].range.clone()] == kind && &source[pair[1].range.clone()] == name
    }) else {
        return BTreeMap::new();
    };
    let Some(open) = tokens
        .iter()
        .enumerate()
        .skip(declaration + 2)
        .find_map(|(index, token)| (&source[token.range.clone()] == "{").then_some(index))
    else {
        return BTreeMap::new();
    };
    let allowed: std::collections::BTreeSet<String> = crate::property::PropertyRegistry::core()
        .descriptors()
        .map(|(_, descriptor)| property_dsl_name(&descriptor.name))
        .collect();
    let mut depth = 1_i32;
    let mut index = open + 1;
    let mut properties = BTreeMap::new();
    while index < tokens.len() && depth > 0 {
        let text = &source[tokens[index].range.clone()];
        match text {
            "{" => depth += 1,
            "}" => depth -= 1,
            property if depth == 1 && allowed.contains(property) => {
                let value_start = index + 1;
                let value_end = tokens
                    .iter()
                    .enumerate()
                    .skip(value_start)
                    .find_map(|(offset, token)| {
                        (&source[token.range.clone()] == ";").then_some(offset)
                    })
                    .unwrap_or(value_start);
                if value_end > value_start {
                    let raw = tokens[value_start..value_end]
                        .iter()
                        .map(|token| &source[token.range.clone()])
                        .collect::<String>();
                    if let Some(value) = source_value_to_json(&raw) {
                        properties.insert(property.to_owned(), value);
                    }
                }
            }
            _ => {}
        }
        index += 1;
    }
    properties
}

fn property_dsl_name(name: &str) -> String {
    let mut output = String::new();
    for (index, character) in name.chars().enumerate() {
        if character.is_uppercase() && index != 0 {
            output.push('_');
        }
        output.extend(character.to_lowercase());
    }
    output
}

fn source_value_to_json(raw: &str) -> Option<Value> {
    if raw == "true" {
        return Some(Value::Bool(true));
    }
    if raw == "false" {
        return Some(Value::Bool(false));
    }
    if raw.starts_with('"') {
        return serde_json::from_str(raw).ok();
    }
    let numeric = raw
        .trim_end_matches(|character: char| character.is_ascii_alphabetic())
        .replace('_', "");
    numeric
        .parse::<i64>()
        .ok()
        .map(Into::into)
        .or_else(|| serde_json::Number::from_f64(numeric.parse::<f64>().ok()?).map(Value::Number))
        .or_else(|| Some(Value::String(raw.to_owned())))
}

fn semantic_error_response(error: AuraliaError) -> Response {
    match error {
        AuraliaError::RevisionConflict(path) => (
            StatusCode::CONFLICT,
            Json(json!({"error":"REVISION_CONFLICT","path":path})),
        )
            .into_response(),
        error => (
            StatusCode::BAD_REQUEST,
            Json(json!({"error":"SEMANTIC_TRANSACTION_FAILED","message":error.to_string()})),
        )
            .into_response(),
    }
}

fn relevant_project_change(path: &Path) -> bool {
    if path.components().any(|component| {
        component.as_os_str() == "target"
            || component.as_os_str() == ".auralia"
            || component.as_os_str() == "node_modules"
    }) {
        return false;
    }
    path.file_name()
        .and_then(|name| name.to_str())
        .is_some_and(|name| {
            matches!(
                name,
                "Auralia.toml" | "Cargo.toml" | "Cargo.lock" | "plugin.json"
            ) || name.ends_with(".aur")
                || name.ends_with(".aem.json")
                || name.ends_with(".wasm")
                || name.ends_with(".wav")
        })
}

fn handle_external_change(state: &AppState) {
    let mut host = match state.inner.write() {
        Ok(host) => host,
        Err(_) => return,
    };
    if !host.project_open {
        return;
    }
    let Ok(revision) = editor_project_revision(&host.project) else {
        return;
    };
    if AuthoringRevision(revision) == host.snapshot.revisions.authoring {
        return;
    }
    if !host.pending_previews.is_empty() {
        let revisions = host.snapshot.revisions;
        emit_event(
            state,
            json!({
                "type":"external_change_detected",
                "revisions":revisions,
                "authoring_revision":AuthoringRevision(revision),
                "draft_preserved":true,
                "message":"Project changed while a transaction preview was pending"
            }),
        );
        return;
    }
    match rebuild_after_authoring_commit(&mut host) {
        Ok(()) => {
            emit_event(
                state,
                json!({"type":"project_changed","revisions":host.snapshot.revisions,"external":true}),
            );
        }
        Err(error) => {
            host.snapshot.preview.stale = true;
            emit_event(
                state,
                json!({"type":"diagnostics_changed","error":error.to_string(),"stale":true,"revisions":host.snapshot.revisions}),
            );
        }
    }
}

fn apply_command(
    snapshot: &mut EditorSnapshot,
    command: &EditorCommand,
) -> AuraliaResult<Vec<String>> {
    match command {
        EditorCommand::SelectResource { resource_id } => {
            snapshot.selected_resource = Some(resource_id.clone());
        }
        EditorCommand::SetProperty {
            property, value, ..
        } => {
            snapshot.properties.insert(property.clone(), value.clone());
        }
        EditorCommand::SetProperties { properties, .. } => {
            snapshot.properties.extend(properties.clone());
        }
        EditorCommand::AddMidiNote { note } => {
            validate_note(note)?;
            if snapshot.midi_notes.iter().any(|item| item.id == note.id) {
                return Err(AuraliaError::InvalidArgument(
                    "duplicate MIDI note id".into(),
                ));
            }
            snapshot.midi_notes.push(note.clone());
        }
        EditorCommand::MoveMidiNote {
            note_id,
            start_tick,
            key,
        } => {
            let note = note_mut(snapshot, note_id)?;
            note.start_tick = *start_tick;
            note.key = *key;
        }
        EditorCommand::ResizeMidiNote {
            note_id,
            duration_tick,
        } => {
            if *duration_tick == 0 {
                return Err(AuraliaError::InvalidArgument(
                    "MIDI duration is zero".into(),
                ));
            }
            note_mut(snapshot, note_id)?.duration_tick = *duration_tick;
        }
        EditorCommand::DeleteMidiNote { note_id } => {
            let before = snapshot.midi_notes.len();
            snapshot.midi_notes.retain(|note| note.id != *note_id);
            if before == snapshot.midi_notes.len() {
                return Err(AuraliaError::InvalidArgument("MIDI note not found".into()));
            }
        }
        EditorCommand::QuantizeMidi { grid_ticks } => {
            if *grid_ticks == 0 {
                return Err(AuraliaError::InvalidArgument(
                    "quantize grid is zero".into(),
                ));
            }
            for note in &mut snapshot.midi_notes {
                note.start_tick = ((note.start_tick + grid_ticks / 2) / grid_ticks) * grid_ticks;
            }
        }
        EditorCommand::TransposeMidi { semitones } => {
            for note in &mut snapshot.midi_notes {
                note.key = (i16::from(note.key) + i16::from(*semitones)).clamp(0, 127) as u8;
            }
        }
        EditorCommand::SetMidiNote {
            note_id,
            velocity,
            channel,
        } => {
            let note = note_mut(snapshot, note_id)?;
            if let Some(velocity) = velocity {
                note.velocity = *velocity;
            }
            if let Some(channel) = channel {
                if *channel > 15 {
                    return Err(AuraliaError::InvalidArgument(
                        "MIDI channel must be 0..15".into(),
                    ));
                }
                note.channel = *channel;
            }
        }
        EditorCommand::AddMidiCc { channel, .. }
        | EditorCommand::AddMidiPitchBend { channel, .. } => {
            if *channel > 15 {
                return Err(AuraliaError::InvalidArgument(
                    "MIDI channel must be 0..15".into(),
                ));
            }
        }
        EditorCommand::DeleteMidiEvent { .. }
        | EditorCommand::HumanizeMidi { .. }
        | EditorCommand::SetMidiLoop { .. }
        | EditorCommand::SetMidiRouting { .. } => {}
        EditorCommand::SetTransport {
            playing,
            position_samples,
        } => {
            snapshot.preview.playing = *playing;
            if let Some(position) = position_samples {
                snapshot.preview.position_samples = *position;
            }
        }
        EditorCommand::SetLoop {
            enabled,
            start_samples,
            end_samples,
        } => {
            if *enabled && start_samples >= end_samples {
                return Err(AuraliaError::InvalidArgument(
                    "Preview loop must use a non-empty half-open range".into(),
                ));
            }
            snapshot.preview.loop_enabled = *enabled;
            snapshot.preview.loop_start_samples = *start_samples;
            snapshot.preview.loop_end_samples = *end_samples;
        }
        EditorCommand::SetAudition { mode, context } => {
            if !matches!(mode.as_str(), "Isolated" | "Game-Accurate")
                || !matches!(context.as_str(), "A" | "B")
            {
                return Err(AuraliaError::InvalidArgument(
                    "invalid audition mode/context".into(),
                ));
            }
            snapshot.preview.audition_mode = mode.clone();
            snapshot.preview.context = context.clone();
        }
        EditorCommand::SetTheme { theme } => {
            if !matches!(theme.as_str(), "dark" | "light") {
                return Err(AuraliaError::InvalidArgument(
                    "theme must be dark or light".into(),
                ));
            }
            snapshot.theme = theme.clone();
        }
        EditorCommand::Undo | EditorCommand::Redo => {}
    }
    snapshot
        .midi_notes
        .sort_by_key(|note| (note.start_tick, note.channel, note.key, note.id.clone()));
    Ok(Vec::new())
}

fn affected_work_units(host: &HostState, command: &EditorCommand) -> Vec<String> {
    match command {
        EditorCommand::SetTheme { .. }
        | EditorCommand::SetTransport { .. }
        | EditorCommand::SetLoop { .. }
        | EditorCommand::SetAudition { .. }
        | EditorCommand::SelectResource { .. } => Vec::new(),
        EditorCommand::SetProperty { resource_id, .. }
        | EditorCommand::SetProperties { resource_id, .. } => {
            find_resource(&host.snapshot.resources, resource_id)
                .map(|resource| vec![resource.path.clone()])
                .unwrap_or_default()
        }
        command if is_midi_command(command) => {
            host.snapshot.midi_document.iter().cloned().collect()
        }
        _ => Vec::new(),
    }
}

fn note_mut<'a>(snapshot: &'a mut EditorSnapshot, id: &str) -> AuraliaResult<&'a mut MidiNote> {
    snapshot
        .midi_notes
        .iter_mut()
        .find(|note| note.id == id)
        .ok_or_else(|| AuraliaError::InvalidArgument("MIDI note not found".into()))
}

fn validate_note(note: &MidiNote) -> AuraliaResult<()> {
    if note.id.is_empty() || note.duration_tick == 0 || note.channel > 15 || note.key > 127 {
        return Err(AuraliaError::InvalidArgument("invalid MIDI note".into()));
    }
    Ok(())
}

fn authorized(state: &AppState, headers: &HeaderMap) -> bool {
    headers
        .get(header::AUTHORIZATION)
        .and_then(|value| value.to_str().ok())
        .and_then(|value| value.strip_prefix("Bearer "))
        .is_some_and(|value| authorized_token(state, value))
}

fn authorized_token(state: &AppState, value: &str) -> bool {
    constant_time_eq(value.as_bytes(), state.ui_token.as_bytes())
        || (state
            .automation_expires_unix
            .is_some_and(|expires| unix_seconds() <= expires)
            && state
                .automation_token
                .as_ref()
                .is_some_and(|token| constant_time_eq(value.as_bytes(), token.as_bytes())))
}

fn constant_time_eq(left: &[u8], right: &[u8]) -> bool {
    if left.len() != right.len() {
        return false;
    }
    left.iter()
        .zip(right)
        .fold(0_u8, |difference, (left, right)| {
            difference | (left ^ right)
        })
        == 0
}

fn random_token() -> String {
    let mut bytes = [0_u8; 32];
    rand::rng().fill_bytes(&mut bytes);
    URL_SAFE_NO_PAD.encode(bytes)
}

fn unix_seconds() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap_or_default()
        .as_secs()
}

fn iso8601_utc(seconds: u64) -> String {
    let days = (seconds / 86_400) as i64;
    let day_seconds = seconds % 86_400;
    let z = days + 719_468;
    let era = if z >= 0 { z } else { z - 146_096 } / 146_097;
    let day_of_era = z - era * 146_097;
    let year_of_era =
        (day_of_era - day_of_era / 1_460 + day_of_era / 36_524 - day_of_era / 146_096) / 365;
    let mut year = year_of_era + era * 400;
    let day_of_year = day_of_era - (365 * year_of_era + year_of_era / 4 - year_of_era / 100);
    let month_prime = (5 * day_of_year + 2) / 153;
    let day = day_of_year - (153 * month_prime + 2) / 5 + 1;
    let month = month_prime + if month_prime < 10 { 3 } else { -9 };
    year += i64::from(month <= 2);
    format!(
        "{year:04}-{month:02}-{day:02}T{:02}:{:02}:{:02}Z",
        day_seconds / 3_600,
        day_seconds % 3_600 / 60,
        day_seconds % 60
    )
}

fn touched_file_hashes(host: &HostState, affected: &[String]) -> BTreeMap<String, String> {
    affected
        .iter()
        .filter_map(|relative| {
            fs::read(host.project.root().join(relative))
                .ok()
                .map(|bytes| (relative.clone(), format!("{:x}", Sha256::digest(bytes))))
        })
        .collect()
}

fn p4_checkout_existing(root: &Path, diffs: &[SemanticSourceDiff]) -> AuraliaResult<()> {
    let files = diffs
        .iter()
        .filter(|diff| diff.path.is_file())
        .filter(|diff| {
            fs::metadata(&diff.path).is_ok_and(|metadata| metadata.permissions().readonly())
        })
        .collect::<Vec<_>>();
    for diff in files {
        let relative = diff.path.strip_prefix(root).unwrap_or(&diff.path);
        let fstat = std::process::Command::new("p4")
            .current_dir(root)
            .args(["-ztag", "fstat", "-T", "depotFile,action"])
            .arg(relative)
            .output()?;
        if !fstat.status.success() {
            return Err(AuraliaError::InvalidArgument(format!(
                "p4 fstat failed for {}: {}",
                relative.display(),
                String::from_utf8_lossy(&fstat.stderr).trim()
            )));
        }
        let edit = std::process::Command::new("p4")
            .current_dir(root)
            .arg("edit")
            .arg(relative)
            .output()?;
        if !edit.status.success() {
            return Err(AuraliaError::InvalidArgument(format!(
                "p4 edit failed for {}; already checked-out files were not reverted: {}",
                relative.display(),
                String::from_utf8_lossy(&edit.stderr).trim()
            )));
        }
    }
    Ok(())
}

fn write_private_session(path: &Path, bytes: &[u8]) -> AuraliaResult<()> {
    #[cfg(unix)]
    {
        use std::io::Write;
        use std::os::unix::fs::OpenOptionsExt;
        let mut file = fs::OpenOptions::new()
            .create(true)
            .truncate(true)
            .write(true)
            .mode(0o600)
            .open(path)?;
        file.write_all(bytes)?;
    }
    #[cfg(windows)]
    {
        fs::write(path, bytes)?;
        let user = std::env::var("USERNAME").map_err(|_| {
            AuraliaError::InvalidArgument("USERNAME is unavailable for session ACL".into())
        })?;
        let domain = std::env::var("USERDOMAIN").unwrap_or_else(|_| ".".into());
        let principal = format!("{domain}\\{user}:(M)");
        let status = std::process::Command::new("icacls")
            .arg(path)
            .args(["/inheritance:r", "/grant:r", &principal])
            .status()?;
        if !status.success() {
            return Err(AuraliaError::InvalidArgument(
                "failed to restrict automation session ACL".into(),
            ));
        }
    }
    Ok(())
}

fn relative(root: &Path, path: &Path) -> String {
    path.strip_prefix(root)
        .unwrap_or(path)
        .to_string_lossy()
        .replace('\\', "/")
}

fn editor_project_revision(project: &EditorProject) -> AuraliaResult<u64> {
    let mut files = project.manifest().source_files(project.root())?;
    for name in ["Auralia.toml", "Cargo.toml", "Cargo.lock"] {
        let path = project.root().join(name);
        if path.is_file() {
            files.push(path);
        }
    }
    collect_authoring_sidecars(project.root(), project.root(), &mut files)?;
    files.sort();
    files.dedup();
    let digest = hash_project_revision(project.root(), &files)?;
    Ok(json_safe_revision(&digest))
}

fn json_safe_revision(digest: &[u8]) -> u64 {
    const MAX_SAFE_INTEGER: u64 = (1_u64 << 53) - 1;
    u64::from_be_bytes(digest[..8].try_into().expect("eight bytes")) & MAX_SAFE_INTEGER
}

fn editor_revision_vector(
    project: &EditorProject,
    bundles: &BTreeMap<String, WebClapBundle>,
    preview_generation: PreviewGeneration,
) -> AuraliaResult<RevisionVector> {
    let authoring = AuthoringRevision(editor_project_revision(project)?);
    let mut assets = Sha256::new();
    for path in project.media_files() {
        assets.update(relative(project.root(), path).as_bytes());
        assets.update(fs::read(path)?);
    }
    for (id, bundle) in bundles {
        assets.update(id.as_bytes());
        assets.update(bundle.bundle_sha256.as_bytes());
    }
    let asset_digest = assets.finalize();
    let asset_catalog = AssetCatalogRevision(json_safe_revision(&asset_digest));
    let mut build = Sha256::new();
    build.update(authoring.0.to_be_bytes());
    build.update(asset_catalog.0.to_be_bytes());
    build.update(serde_json::to_vec(project.manifest())?);
    let build_digest = build.finalize();
    let build_input = BuildInputRevision(json_safe_revision(&build_digest));
    Ok(RevisionVector {
        authoring,
        asset_catalog,
        build_input,
        preview_generation,
    })
}

fn capability_manifest() -> BTreeMap<String, CapabilityDescriptor> {
    let real = |reference: &str, contract: &str| CapabilityDescriptor {
        status: "REAL".into(),
        disabled_reason: None,
        spec_reference: reference.into(),
        backend_contract: Some(contract.into()),
    };
    let disabled = |reference: &str, reason: &str| CapabilityDescriptor {
        status: "PARTIAL".into(),
        disabled_reason: Some(reason.into()),
        spec_reference: reference.into(),
        backend_contract: None,
    };
    BTreeMap::from([
        (
            "workspace.content".into(),
            real("normative 61/75", "/v1/transactions"),
        ),
        (
            "workspace.banks".into(),
            real("v0.4.4 Bank delta", "/v1/build-jobs"),
        ),
        (
            "inspector.properties".into(),
            real("normative 61", "/v1/transactions"),
        ),
        (
            "workspace.mixer".into(),
            disabled("normative 60", "Runtime mixer authoring is not connected"),
        ),
        (
            "workspace.controls".into(),
            disabled("normative 67", "Typed CRUD is not connected"),
        ),
        (
            "workspace.states".into(),
            disabled("normative 67", "Typed CRUD is not connected"),
        ),
        (
            "workspace.switches".into(),
            disabled("normative 67", "Typed CRUD is not connected"),
        ),
        (
            "workspace.categories".into(),
            disabled("normative 50/67", "Typed CRUD is not connected"),
        ),
        (
            "workspace.snapshots".into(),
            disabled(
                "normative 50/67",
                "Runtime snapshot authoring is not connected",
            ),
        ),
        (
            "workspace.localization".into(),
            disabled(
                "normative 78",
                "Compiler, Bank, Runtime fallback, and read-only matrix are connected; typed matrix authoring and reopen E2E are not complete",
            ),
        ),
        (
            "workspace.timeline".into(),
            disabled(
                "normative 77/AEM1",
                "AEM1 sidecar persistence and sample-offset lowering are connected; timeline editing UI and Runtime instrument routing are not complete",
            ),
        ),
        (
            "workspace.spatial".into(),
            disabled("normative 53/68", "Spatial preview is not connected"),
        ),
        (
            "panel.profiler".into(),
            disabled("normative 70", "Runtime telemetry is offline"),
        ),
        (
            "panel.source".into(),
            disabled("normative 72/73", "Source projection is not connected"),
        ),
        (
            "preview.transport".into(),
            disabled(
                "normative 41/73",
                "Long-lived Preview Runtime is not mounted",
            ),
        ),
        (
            "webclap.ui".into(),
            disabled(
                "WebCLAP UI bridge v1",
                "Preview instance handshake is not connected",
            ),
        ),
    ])
}

fn collect_authoring_sidecars(
    root: &Path,
    directory: &Path,
    output: &mut Vec<PathBuf>,
) -> AuraliaResult<()> {
    for entry in fs::read_dir(directory)? {
        let path = entry?.path();
        if path.is_dir() {
            if path == root.join("target") || path == root.join(".auralia") {
                continue;
            }
            collect_authoring_sidecars(root, &path, output)?;
        } else if path
            .file_name()
            .and_then(|name| name.to_str())
            .is_some_and(|name| name.ends_with(".aem.json"))
        {
            output.push(path);
        }
    }
    Ok(())
}

fn load_midi_document(root: &Path) -> AuraliaResult<(Option<String>, Vec<MidiNote>)> {
    let mut paths = Vec::new();
    collect_authoring_sidecars(root, root, &mut paths)?;
    paths.sort();
    let Some(path) = paths.first() else {
        return Ok((None, Vec::new()));
    };
    let mut source: MidiSource = serde_json::from_slice(&fs::read(path)?)?;
    source.validate_and_sort()?;
    let mut pairs = BTreeMap::<u64, (Option<&MidiEvent>, Option<&MidiEvent>)>::new();
    for event in &source.events {
        if matches!(event.kind, MidiEventKind::NoteOn | MidiEventKind::NoteOff) {
            if event.note_id == 0 {
                return Err(AuraliaError::InvalidArgument(format!(
                    "MIDI note event {} has no NoteId",
                    event.insertion_serial
                )));
            }
            let pair = pairs.entry(event.note_id).or_default();
            let slot = if event.kind == MidiEventKind::NoteOn {
                &mut pair.0
            } else {
                &mut pair.1
            };
            if slot.replace(event).is_some() {
                return Err(AuraliaError::InvalidArgument(format!(
                    "MIDI NoteId {} has duplicate on/off events",
                    event.note_id
                )));
            }
        }
    }
    let mut notes = Vec::with_capacity(pairs.len());
    for (id, (on, off)) in pairs {
        let (Some(on), Some(off)) = (on, off) else {
            return Err(AuraliaError::InvalidArgument(format!(
                "MIDI NoteId {id} is not a complete half-open note pair"
            )));
        };
        if off.tick <= on.tick || off.channel != on.channel || off.id_or_note != on.id_or_note {
            return Err(AuraliaError::InvalidArgument(format!(
                "MIDI NoteId {id} has an invalid half-open range or mismatched key/channel"
            )));
        }
        notes.push(MidiNote {
            id: id.to_string(),
            start_tick: on.tick,
            duration_tick: off.tick - on.tick,
            channel: on.channel,
            key: on.id_or_note as u8,
            velocity: on.value0 as u8,
        });
    }
    notes.sort_by_key(|note| (note.start_tick, note.channel, note.key, note.id.clone()));
    Ok((Some(relative(root, path)), notes))
}

fn safe_relative(path: &str) -> Option<PathBuf> {
    let path = Path::new(path);
    if path.is_absolute() {
        return None;
    }
    let mut result = PathBuf::new();
    for component in path.components() {
        match component {
            Component::Normal(value) => result.push(value),
            _ => return None,
        }
    }
    Some(result)
}

fn content_type(path: &Path) -> &'static str {
    match path.extension().and_then(|value| value.to_str()) {
        Some("html") => "text/html; charset=utf-8",
        Some("js") => "text/javascript; charset=utf-8",
        Some("css") => "text/css; charset=utf-8",
        Some("json") => "application/json",
        Some("svg") => "image/svg+xml",
        Some("png") => "image/png",
        Some("woff2") => "font/woff2",
        _ => "application/octet-stream",
    }
}

fn response_with_headers(bytes: Vec<u8>, mime: &'static str, csp: &'static str) -> Response {
    let mut response = Body::from(bytes).into_response();
    response
        .headers_mut()
        .insert(header::CONTENT_TYPE, HeaderValue::from_static(mime));
    response.headers_mut().insert(
        header::CONTENT_SECURITY_POLICY,
        HeaderValue::from_static(csp),
    );
    response.headers_mut().insert(
        header::X_CONTENT_TYPE_OPTIONS,
        HeaderValue::from_static("nosniff"),
    );
    response
}

fn internal_error(message: &'static str) -> Response {
    (StatusCode::INTERNAL_SERVER_ERROR, message).into_response()
}

fn emit_event(state: &AppState, mut event: Value) {
    let sequence = state.event_sequence.fetch_add(1, Ordering::AcqRel) + 1;
    if let Some(object) = event.as_object_mut() {
        let revision = object
            .get("revisions")
            .and_then(|revisions| revisions.get("authoring"))
            .cloned()
            .or_else(|| object.get("authoring_revision").cloned())
            .unwrap_or(Value::Null);
        object.insert("sequence".into(), Value::from(sequence));
        object.entry("authoring_revision").or_insert(revision);
    }
    let _ = state.events.send(event.to_string());
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn token_comparison_and_path_filter_are_strict() {
        assert!(constant_time_eq(b"abc", b"abc"));
        assert!(!constant_time_eq(b"abc", b"abd"));
        assert!(safe_relative("assets/app.js").is_some());
        assert!(safe_relative("../secret").is_none());
        assert!(safe_relative("C:/secret").is_none());
        let token = random_token();
        assert_eq!(token.len(), 43);
        assert!(
            token
                .bytes()
                .all(|byte| byte.is_ascii_alphanumeric() || matches!(byte, b'-' | b'_'))
        );
        assert_eq!(iso8601_utc(0), "1970-01-01T00:00:00Z");
        assert!(json_safe_revision(&[0xff; 32]) <= (1_u64 << 53) - 1);
    }

    #[test]
    fn capability_manifest_never_claims_an_uncontracted_action() {
        for (id, capability) in capability_manifest() {
            match capability.status.as_str() {
                "REAL" => assert!(
                    capability.backend_contract.is_some(),
                    "REAL capability {id} has no backend contract"
                ),
                "PARTIAL" | "STUB" | "FUTURE" => assert!(
                    capability.disabled_reason.is_some(),
                    "disabled capability {id} has no reason"
                ),
                status => panic!("unknown capability status {status}"),
            }
            assert!(!capability.spec_reference.trim().is_empty());
        }
    }

    #[test]
    fn authoring_asset_build_and_session_revisions_are_independent() {
        let temporary = tempfile::tempdir().unwrap();
        let created = crate::scaffold::create_project(temporary.path(), "RevisionKinds").unwrap();
        let bundles = BTreeMap::new();
        let first_project = EditorProject::open(&created.root).unwrap();
        let mut first = build_snapshot(
            &first_project,
            &bundles,
            "http://127.0.0.1:1",
            "session",
            true,
        )
        .unwrap();
        let before_session = first.revisions;
        let mut session = EditorSession::default();
        session.theme = "light".into();
        apply_session_to_snapshot(&session, &mut first);
        assert_eq!(first.revisions, before_session);

        let media = created.root.join("media/audio/revision-test.wav");
        fs::create_dir_all(media.parent().unwrap()).unwrap();
        fs::write(&media, b"asset bytes").unwrap();
        let asset_project = EditorProject::open(&created.root).unwrap();
        let asset = build_snapshot(
            &asset_project,
            &bundles,
            "http://127.0.0.1:1",
            "session",
            true,
        )
        .unwrap();
        assert_eq!(asset.revisions.authoring, first.revisions.authoring);
        assert_ne!(asset.revisions.asset_catalog, first.revisions.asset_catalog);
        assert_ne!(asset.revisions.build_input, first.revisions.build_input);

        let source_path = asset_project
            .manifest()
            .source_files(&created.root)
            .unwrap()
            .remove(0);
        let mut source = fs::read_to_string(&source_path).unwrap();
        source.push_str("\n// authoring revision\n");
        fs::write(source_path, source).unwrap();
        let authored_project = EditorProject::open(&created.root).unwrap();
        let authored = build_snapshot(
            &authored_project,
            &bundles,
            "http://127.0.0.1:1",
            "session",
            true,
        )
        .unwrap();
        assert_ne!(authored.revisions.authoring, asset.revisions.authoring);
    }

    #[test]
    fn midi_commands_validate_and_apply() {
        let mut snapshot = EditorSnapshot {
            api_version: EDITOR_API_VERSION.into(),
            project_name: "Test".into(),
            project_root: ".".into(),
            revisions: RevisionVector {
                authoring: AuthoringRevision(1),
                asset_catalog: AssetCatalogRevision(1),
                build_input: BuildInputRevision(1),
                preview_generation: PreviewGeneration(0),
            },
            theme: "dark".into(),
            selected_resource: None,
            resources: vec![],
            diagnostics: vec![],
            plugins: vec![],
            midi_notes: vec![],
            midi_document: None,
            localization: vec![],
            properties: BTreeMap::new(),
            authoring_document: None,
            preview: PreviewState {
                playing: false,
                position_samples: 0,
                audition_mode: "Isolated".into(),
                context: "A".into(),
                no_audio: true,
                device_state: "no-audio-offline".into(),
                generation: PreviewGeneration(0),
                stale: true,
                duration_samples: None,
                loop_enabled: false,
                loop_start_samples: 0,
                loop_end_samples: 0,
            },
            profiler: ProfilerFrame {
                sequence: 0,
                cpu_percent: 0.0,
                voices: 0,
                physical_voices: 0,
                xruns: 0,
                master_peak_db: -120.0,
            },
            build_jobs: vec![],
            p4_available: false,
            pending_work_units: vec![],
            feature_status: BTreeMap::new(),
            capabilities: capability_manifest(),
        };
        apply_command(
            &mut snapshot,
            &EditorCommand::AddMidiNote {
                note: MidiNote {
                    id: "n1".into(),
                    start_tick: 17,
                    duration_tick: 240,
                    channel: 0,
                    key: 60,
                    velocity: 100,
                },
            },
        )
        .unwrap();
        apply_command(
            &mut snapshot,
            &EditorCommand::QuantizeMidi { grid_ticks: 120 },
        )
        .unwrap();
        assert_eq!(snapshot.midi_notes[0].start_tick, 0);
    }

    #[test]
    fn selected_authoring_document_projects_compiled_event_audio_asset_and_timeline_ir() {
        let temporary = tempfile::tempdir().unwrap();
        let created = crate::scaffold::create_project(temporary.path(), "AuthoringProjection")
            .unwrap();
        let content_path = created.root.join("audio/content/main.aur");
        let mut content = fs::read_to_string(&content_path).unwrap();
        content.push_str(
            r#"
@id("01900000-0000-7000-8000-00000000f001")
timeline DemoTimeline {
  tempo 132;
  time_signature 4/4;
  track Main {
    play DemoTone at 0ms duration 100ms;
    marker "hit" at 100ms;
  }
}
@id("01900000-0000-7000-8000-00000000f002")
event ProjectionTree {
  root sequence {
    random {
      play DemoTone weight 1;
      play DemoTone weight 3;
    };
    timeline DemoTimeline;
  };
}
folder ProjectionFolder {
  @id("01900000-0000-7000-8000-00000000f003")
  audio NestedTone "demo.wav";
}
"#,
        );
        fs::write(&content_path, content).unwrap();
        let project = EditorProject::open(&created.root).unwrap();
        let bundles = BTreeMap::new();
        let mut snapshot = build_snapshot(
            &project,
            &bundles,
            "http://127.0.0.1:1",
            "projection-session",
            true,
        )
        .unwrap();

        let event = snapshot
            .resources
            .iter()
            .flat_map(|section| &section.children)
            .find(|resource| resource.name == "ProjectionTree")
            .unwrap()
            .clone();
        snapshot.selected_resource = Some(event.id);
        hydrate_selected_resource(&project, &mut snapshot);
        let document = snapshot.authoring_document.as_ref().unwrap();
        assert_eq!(document.kind, "event");
        assert_eq!(document.route, vec!["Master".to_string()]);
        assert_eq!(document.nodes[0].kind, "Sequence");
        let random = document.nodes[0]
            .children
            .iter()
            .find(|node| node.kind == "Random")
            .unwrap();
        assert_eq!(random.children[0].weight, Some(0.25));
        assert_eq!(random.children[1].weight, Some(0.75));
        assert_ne!(random.children[0].id, random.children[1].id);
        assert!(
            document.nodes[0]
                .children
                .iter()
                .any(|node| node.kind == "Timeline")
        );
        assert!(
            document
                .references
                .iter()
                .any(|reference| reference.starts_with("media:"))
        );
        assert_eq!(document.metadata["output_bus"], json!("Master"));

        let audio = snapshot
            .resources
            .iter()
            .flat_map(|section| &section.children)
            .find(|resource| resource.name == "NestedTone")
            .unwrap()
            .clone();
        snapshot.selected_resource = Some(audio.id);
        hydrate_selected_resource(&project, &mut snapshot);
        let document = snapshot.authoring_document.as_ref().unwrap();
        assert_eq!(document.kind, "audio");
        assert_eq!(document.metadata["sample_rate"], json!(48_000));
        assert_eq!(document.metadata["channels"], json!(1));

        let asset = snapshot
            .resources
            .iter()
            .flat_map(|section| &section.children)
            .find(|resource| resource.name == "demo.wav")
            .unwrap()
            .clone();
        snapshot.selected_resource = Some(asset.id);
        hydrate_selected_resource(&project, &mut snapshot);
        let document = snapshot.authoring_document.as_ref().unwrap();
        assert_eq!(document.kind, "audio_asset");
        assert_eq!(document.metadata["decoded_frames"], json!(12_000));

        let timeline = snapshot
            .resources
            .iter()
            .flat_map(|section| &section.children)
            .find(|resource| resource.name == "DemoTimeline")
            .unwrap()
            .clone();
        snapshot.selected_resource = Some(timeline.id);
        hydrate_selected_resource(&project, &mut snapshot);
        let document = snapshot.authoring_document.as_ref().unwrap();
        assert_eq!(document.kind, "timeline");
        assert_eq!(document.metadata["item_count"], json!(2));
        assert_eq!(document.metadata["tempo_segment_count"], json!(1));
        assert!(
            document.nodes[0]
                .children
                .iter()
                .any(|node| node.kind == "TimelinePlay")
        );

        fs::write(&content_path, "this is not an Auralia source file").unwrap();
        hydrate_selected_resource(&project, &mut snapshot);
        let document = snapshot.authoring_document.as_ref().unwrap();
        assert!(document.nodes.is_empty());
        assert!(
            document
                .capability_message
                .as_deref()
                .is_some_and(|message| message.contains("projection is unavailable"))
        );
    }

    #[test]
    fn inspector_property_preview_is_non_mutating_and_commit_reindexes() {
        let temporary = tempfile::tempdir().unwrap();
        let created = crate::scaffold::create_project(temporary.path(), "EditorTxn").unwrap();
        let project = EditorProject::open(&created.root).unwrap();
        let bundles = BTreeMap::new();
        let snapshot = build_snapshot(
            &project,
            &bundles,
            "http://127.0.0.1:1",
            "test-session",
            true,
        )
        .unwrap();
        let resource = snapshot
            .resources
            .iter()
            .flat_map(|section| &section.children)
            .find(|resource| resource.name == "DemoTone")
            .unwrap()
            .clone();
        assert_eq!(snapshot.properties.get("gain_db"), Some(&json!(-9)));
        let original = fs::read_to_string(created.root.join(&resource.path)).unwrap();
        let mut host = HostState {
            project,
            project_open: true,
            recent_projects: VecDeque::new(),
            session: EditorSession::default(),
            snapshot,
            bundles,
            profile: None,
            command_cache: BTreeMap::new(),
            pending_previews: BTreeMap::new(),
            build_cancellations: BTreeMap::new(),
            building: false,
            plugin_ui_origin: "http://127.0.0.1:1".into(),
            ui_session_id: "test-session".into(),
            no_audio: true,
            preview_service: None,
        };
        let command = EditorCommand::SetProperties {
            resource_id: resource.id,
            properties: BTreeMap::from([("gain_db".into(), json!(-3.0))]),
        };
        let transaction = lower_semantic_transaction(&host, &command).unwrap();
        let prepared = transaction.prepare(host.project.root()).unwrap();
        assert_eq!(prepared.source_diffs().unwrap().len(), 1);
        assert_eq!(
            fs::read_to_string(created.root.join(&resource.path)).unwrap(),
            original
        );
        let externally_changed = format!("{original}\n// external editor change\n");
        fs::write(created.root.join(&resource.path), &externally_changed).unwrap();
        assert!(matches!(
            prepared.commit(),
            Err(AuraliaError::RevisionConflict(_))
        ));
        assert_eq!(
            fs::read_to_string(created.root.join(&resource.path)).unwrap(),
            externally_changed,
            "conflicting commit overwrote external source bytes"
        );
        fs::write(created.root.join(&resource.path), &original).unwrap();
        let prepared = transaction.prepare(host.project.root()).unwrap();
        prepared.commit().unwrap();
        rebuild_after_authoring_commit(&mut host).unwrap();
        assert_ne!(host.snapshot.revisions.authoring.0, 0);
        assert_eq!(host.snapshot.properties.get("gain_db"), Some(&json!(-3.0)));
        assert!(
            fs::read_to_string(created.root.join(&resource.path))
                .unwrap()
                .contains("gain_db -3.0dB;")
        );
    }

    #[test]
    fn midi_preview_commit_reopen_undo_redo_preserves_unknown_fields() {
        let temporary = tempfile::tempdir().unwrap();
        let created = crate::scaffold::create_project(temporary.path(), "EditorMidiTxn").unwrap();
        let midi_path = created.root.join("media/midi/main.aem.json");
        let mut document: Value = serde_json::from_slice(&fs::read(&midi_path).unwrap()).unwrap();
        document["future_metadata"] = json!({"preserved": true});
        fs::write(&midi_path, serde_json::to_vec_pretty(&document).unwrap()).unwrap();

        let project = EditorProject::open(&created.root).unwrap();
        let bundles = BTreeMap::new();
        let snapshot = build_snapshot(
            &project,
            &bundles,
            "http://127.0.0.1:1",
            "test-session",
            true,
        )
        .unwrap();
        assert_eq!(
            snapshot.midi_document.as_deref(),
            Some("media/midi/main.aem.json")
        );
        let mut host = HostState {
            project,
            project_open: true,
            recent_projects: VecDeque::new(),
            session: EditorSession::default(),
            snapshot,
            bundles,
            profile: None,
            command_cache: BTreeMap::new(),
            pending_previews: BTreeMap::new(),
            build_cancellations: BTreeMap::new(),
            building: false,
            plugin_ui_origin: "http://127.0.0.1:1".into(),
            ui_session_id: "test-session".into(),
            no_audio: true,
            preview_service: None,
        };
        let command = EditorCommand::AddMidiNote {
            note: MidiNote {
                id: "42".into(),
                start_tick: 120,
                duration_tick: 360,
                channel: 2,
                key: 64,
                velocity: 99,
            },
        };
        let before = fs::read(&midi_path).unwrap();
        let prepared = lower_semantic_transaction(&host, &command)
            .unwrap()
            .prepare(host.project.root())
            .unwrap();
        let diffs = prepared.source_diffs().unwrap();
        assert_eq!(
            fs::read(&midi_path).unwrap(),
            before,
            "Preview changed disk bytes"
        );
        prepared.commit().unwrap();
        crate::editor_undo::record(
            host.project.root(),
            &Uuid::now_v7().to_string(),
            "MIDI test",
            &diffs,
        )
        .unwrap();
        rebuild_after_authoring_commit(&mut host).unwrap();
        assert_eq!(host.snapshot.midi_notes.len(), 1);
        let source: MidiSource = serde_json::from_slice(&fs::read(&midi_path).unwrap()).unwrap();
        assert_eq!(
            source.extensions["future_metadata"],
            json!({"preserved": true})
        );
        let decoded = MidiSource::decode_aem1(&source.encode_aem1().unwrap()).unwrap();
        assert_eq!(decoded.events, source.events);
        assert_eq!(decoded.ppq, crate::midi::MIDI_PPQ);

        crate::editor_undo::undo(host.project.root())
            .unwrap()
            .unwrap();
        rebuild_after_authoring_commit(&mut host).unwrap();
        assert!(host.snapshot.midi_notes.is_empty());
        crate::editor_undo::redo(host.project.root())
            .unwrap()
            .unwrap();
        rebuild_after_authoring_commit(&mut host).unwrap();
        assert_eq!(host.snapshot.midi_notes[0].id, "42");
    }
}

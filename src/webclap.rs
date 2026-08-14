//! Secure WebCLAP bundle discovery and import for authoring tools.

use crate::{
    error::{AuraliaError, AuraliaResult},
    ids::ResourceId,
    ir::{PluginAbi, PluginKind, PluginManifest, PluginModule},
    project::ProjectManifest,
};
use flate2::read::GzDecoder;
use serde::{Deserialize, Serialize};
use serde_json::Value;
use sha2::{Digest, Sha256};
use std::{
    collections::{BTreeMap, BTreeSet},
    fs,
    io::Read,
    path::{Path, PathBuf},
    sync::Arc,
};
use tar::Archive;
use unicode_normalization::UnicodeNormalization;
use wasmi::{Engine, ExternType, Module, ValType};

pub const BUNDLE_FORMAT: &str = "auralia.webclap/v1";
pub const MAX_BUNDLE_BYTES: u64 = 64 * 1024 * 1024;
pub const MAX_FILE_BYTES: u64 = 32 * 1024 * 1024;
pub const MAX_BUNDLE_FILES: usize = 2048;
pub const MAX_STATE_BYTES: usize = 4 * 1024 * 1024;

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct WebClapStateEnvelope {
    pub schema: u32,
    pub plugin_id: String,
    pub plugin_version: String,
    pub abi: PluginAbi,
    pub bundle_sha256: String,
    pub state_sha256: String,
    pub state: Vec<u8>,
}

impl WebClapStateEnvelope {
    pub fn encode(
        bundle: &WebClapBundle,
        abi: PluginAbi,
        state: Vec<u8>,
    ) -> AuraliaResult<Vec<u8>> {
        if state.len() > MAX_STATE_BYTES {
            return Err(AuraliaError::InvalidArgument(
                "WebCLAP state exceeds 4 MiB".into(),
            ));
        }
        let envelope = Self {
            schema: 1,
            plugin_id: bundle.manifest.id.clone(),
            plugin_version: bundle.manifest.version.clone(),
            abi,
            bundle_sha256: bundle.bundle_sha256.clone(),
            state_sha256: format!("{:x}", Sha256::digest(&state)),
            state,
        };
        let mut bytes = Vec::new();
        ciborium::into_writer(&envelope, &mut bytes).map_err(|error| {
            AuraliaError::InvalidArgument(format!("WebCLAP state CBOR encode failed: {error}"))
        })?;
        Ok(bytes)
    }

    pub fn decode_for_bundle(bytes: &[u8], bundle: &WebClapBundle) -> AuraliaResult<Self> {
        let envelope: Self = ciborium::from_reader(bytes).map_err(|error| {
            AuraliaError::InvalidArgument(format!("WebCLAP state CBOR decode failed: {error}"))
        })?;
        if envelope.schema != 1
            || envelope.plugin_id != bundle.manifest.id
            || envelope.state.len() > MAX_STATE_BYTES
            || envelope.state_sha256 != format!("{:x}", Sha256::digest(&envelope.state))
        {
            return Err(source_error(
                "AURWSTATE001",
                "WebCLAP state identity, size, or hash mismatch",
            ));
        }
        let expected_abi = match bundle.dialect {
            WebClapDialect::CanonicalV1 => PluginAbi::WebClap1,
            WebClapDialect::LegacyDraft0 => PluginAbi::WebClapLegacy0,
        };
        if envelope.abi != expected_abi {
            return Err(source_error("AURWSTATE002", "WebCLAP state ABI mismatch"));
        }
        let encoded_major = version_major(&envelope.plugin_version);
        let current_major = version_major(&bundle.manifest.version);
        let compatible = bundle
            .manifest
            .extensions
            .get("state_compatible_majors")
            .and_then(Value::as_array)
            .is_some_and(|majors| {
                majors
                    .iter()
                    .filter_map(Value::as_u64)
                    .any(|major| Some(major) == encoded_major)
            });
        if encoded_major != current_major && !compatible {
            return Err(source_error(
                "AURWSTATE003",
                "WebCLAP state major version is incompatible",
            ));
        }
        if envelope.bundle_sha256 != bundle.bundle_sha256 && !compatible {
            return Err(source_error(
                "AURWSTATE004",
                "WebCLAP state bundle hash mismatch",
            ));
        }
        Ok(envelope)
    }
}

fn version_major(version: &str) -> Option<u64> {
    version.split('.').next()?.parse().ok()
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct UiSize {
    pub width: u32,
    pub height: u32,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct WebClapUi {
    #[serde(default)]
    pub entry: Option<String>,
    #[serde(default)]
    pub width: Option<u32>,
    #[serde(default)]
    pub height: Option<u32>,
    #[serde(default)]
    pub resizable: Option<bool>,
    #[serde(default)]
    pub compact_size: Option<UiSize>,
    #[serde(default)]
    pub expanded_size: Option<UiSize>,
    #[serde(flatten)]
    pub extensions: BTreeMap<String, serde_json::Value>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum WebClapPluginKind {
    AudioEffect,
    Instrument,
    AudioGenerator,
    NoteProcessor,
    NoteGenerator,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct WebClapEntry {
    pub module: String,
    pub clap_entry_export: String,
    #[serde(flatten)]
    pub extensions: BTreeMap<String, serde_json::Value>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum WebClapDialect {
    CanonicalV1,
    LegacyDraft0,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct WebClapPluginEntry {
    pub id: String,
    pub name: String,
    #[serde(default)]
    pub features: Vec<String>,
    #[serde(default)]
    pub has_ui: bool,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct WebClapManifest {
    pub manifest_version: u32,
    pub id: String,
    pub name: String,
    #[serde(default)]
    pub vendor: String,
    pub version: String,
    #[serde(default)]
    pub description: String,
    #[serde(default)]
    pub features: Vec<String>,
    pub license: String,
    #[serde(default)]
    pub homepage: String,
    #[serde(default)]
    pub has_ui: bool,
    #[serde(default)]
    pub abi: Option<String>,
    #[serde(default)]
    pub plugin_kind: Option<WebClapPluginKind>,
    #[serde(default)]
    pub entry: Option<WebClapEntry>,
    #[serde(default)]
    pub ui: Option<WebClapUi>,
    #[serde(default)]
    pub plugins: Vec<WebClapPluginEntry>,
    #[serde(flatten)]
    pub extensions: BTreeMap<String, serde_json::Value>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct WebClapFile {
    pub path: String,
    pub bytes: u64,
    pub sha256: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct WebClapBundle {
    pub format: String,
    pub source: PathBuf,
    pub manifest: WebClapManifest,
    pub dialect: WebClapDialect,
    pub bundle_sha256: String,
    pub files: Vec<WebClapFile>,
    #[serde(skip)]
    contents: BTreeMap<String, Arc<[u8]>>,
}

impl WebClapBundle {
    pub fn module(&self) -> &[u8] {
        self.contents
            .get("module.wasm")
            .map(AsRef::as_ref)
            .expect("validated module")
    }

    pub fn ui_asset(&self, path: &str) -> Option<&[u8]> {
        let path = normalize_bundle_path(path).ok()?;
        if !path.starts_with("ui/") {
            return None;
        }
        self.contents.get(&path).map(AsRef::as_ref)
    }

    pub fn normalized_parts(&self) -> (PluginManifest, PluginModule) {
        let module_id = tagged_resource(&self.manifest.id, b"webclap-module");
        let plugin_id = tagged_resource(&self.manifest.id, b"webclap-plugin");
        let kind = match self.manifest.plugin_kind {
            Some(WebClapPluginKind::Instrument) => PluginKind::Instrument,
            Some(WebClapPluginKind::AudioGenerator) => PluginKind::AudioGenerator,
            Some(WebClapPluginKind::NoteProcessor) => PluginKind::EventProcessor,
            Some(WebClapPluginKind::NoteGenerator) => PluginKind::EventGenerator,
            Some(WebClapPluginKind::AudioEffect) => PluginKind::AudioEffect,
            None if self.manifest.features.iter().any(|v| v == "instrument") => {
                PluginKind::Instrument
            }
            None if self.manifest.features.iter().any(|v| v == "generator") => {
                PluginKind::AudioGenerator
            }
            None => PluginKind::AudioEffect,
        };
        (
            PluginManifest {
                resource_id: plugin_id,
                name: self.manifest.name.clone(),
                module: module_id,
                kind,
                initial_latency_samples: 0,
                max_tail_samples: 0,
                parameters: Vec::new(),
                abi: match self.dialect {
                    WebClapDialect::CanonicalV1 => PluginAbi::WebClap1,
                    WebClapDialect::LegacyDraft0 => PluginAbi::WebClapLegacy0,
                },
            },
            PluginModule {
                resource_id: module_id,
                bytes: Arc::from(self.module()),
            },
        )
    }
}

pub fn import_bundle(path: &Path) -> AuraliaResult<WebClapBundle> {
    if path.is_dir() {
        import_directory(path)
    } else if path
        .file_name()
        .and_then(|value| value.to_str())
        .is_some_and(|value| value.ends_with(".wclap.tar.gz"))
    {
        import_archive(path)
    } else {
        Err(source_error(
            "AURW001",
            format!(
                "WebCLAP bundle must be a .wclap directory or .wclap.tar.gz: {}",
                path.display()
            ),
        ))
    }
}

pub fn discover_bundles(
    root: &Path,
    project: &ProjectManifest,
) -> AuraliaResult<Vec<WebClapBundle>> {
    let mut paths = Vec::new();
    for relative in project.plugins.roots.values() {
        let plugin_root = root.join(relative);
        if !plugin_root.exists() {
            continue;
        }
        collect_bundles(&plugin_root, &mut paths)?;
    }
    paths.sort();
    paths.dedup();
    let mut ids = BTreeSet::new();
    let mut result = Vec::with_capacity(paths.len());
    for path in paths {
        let bundle = import_bundle(&path)?;
        if !ids.insert(bundle.manifest.id.clone()) {
            return Err(source_error(
                "AURW014",
                format!("duplicate WebCLAP id {}", bundle.manifest.id),
            ));
        }
        result.push(bundle);
    }
    Ok(result)
}

fn collect_bundles(path: &Path, output: &mut Vec<PathBuf>) -> AuraliaResult<()> {
    for entry in fs::read_dir(path)? {
        let entry = entry?;
        let child = entry.path();
        let metadata = fs::symlink_metadata(&child)?;
        if metadata.file_type().is_symlink() {
            return Err(source_error(
                "AURW004",
                format!(
                    "symlink is not allowed in plugin roots: {}",
                    child.display()
                ),
            ));
        }
        if metadata.is_dir() {
            if child.extension().is_some_and(|value| value == "wclap") {
                output.push(child);
            } else {
                collect_bundles(&child, output)?;
            }
        } else if child
            .file_name()
            .and_then(|value| value.to_str())
            .is_some_and(|value| value.ends_with(".wclap.tar.gz"))
        {
            output.push(child);
        }
    }
    Ok(())
}

fn import_directory(path: &Path) -> AuraliaResult<WebClapBundle> {
    let root = path.canonicalize()?;
    let mut contents = BTreeMap::new();
    collect_directory_files(&root, &root, &mut contents)?;
    validate_bundle(path.to_path_buf(), contents)
}

fn collect_directory_files(
    root: &Path,
    current: &Path,
    output: &mut BTreeMap<String, Arc<[u8]>>,
) -> AuraliaResult<()> {
    for entry in fs::read_dir(current)? {
        let entry = entry?;
        let path = entry.path();
        let metadata = fs::symlink_metadata(&path)?;
        if metadata.file_type().is_symlink() {
            return Err(source_error(
                "AURW004",
                format!(
                    "symlink is not allowed in WebCLAP bundle: {}",
                    path.display()
                ),
            ));
        }
        if metadata.is_dir() {
            collect_directory_files(root, &path, output)?;
            continue;
        }
        if !metadata.is_file() {
            return Err(source_error(
                "AURW004",
                "special bundle entry is not allowed",
            ));
        }
        if metadata.len() > MAX_FILE_BYTES {
            return Err(source_error("AURW005", "WebCLAP file exceeds 32 MiB"));
        }
        let relative = path
            .strip_prefix(root)
            .map_err(|_| source_error("AURW003", "WebCLAP directory escaped its canonical root"))?;
        let name = normalize_bundle_path(&relative.to_string_lossy())?;
        insert_file(output, name, fs::read(&path)?)?;
    }
    Ok(())
}

fn import_archive(path: &Path) -> AuraliaResult<WebClapBundle> {
    let file = fs::File::open(path)?;
    let mut archive = Archive::new(GzDecoder::new(file));
    let mut raw = Vec::<(String, Vec<u8>)>::new();
    let mut common_root: Option<String> = None;
    for entry in archive
        .entries()
        .map_err(|error| source_error("AURW006", error))?
    {
        let mut entry = entry.map_err(|error| source_error("AURW006", error))?;
        let kind = entry.header().entry_type();
        if kind.is_dir() {
            continue;
        }
        if !kind.is_file() {
            return Err(source_error(
                "AURW004",
                "archive links and special entries are not allowed",
            ));
        }
        let entry_path = entry
            .path()
            .map_err(|error| source_error("AURW003", error))?;
        let normalized = normalize_bundle_path(&entry_path.to_string_lossy())?;
        let mut parts = normalized.split('/');
        let first = parts.next().unwrap_or_default().to_owned();
        match &common_root {
            None => common_root = Some(first),
            Some(root) if root == &first => {}
            Some(_) => common_root = Some(String::new()),
        }
        if entry.size() > MAX_FILE_BYTES {
            return Err(source_error("AURW005", "WebCLAP file exceeds 32 MiB"));
        }
        let mut bytes = Vec::with_capacity(entry.size() as usize);
        entry.read_to_end(&mut bytes)?;
        raw.push((normalized, bytes));
        if raw.len() > MAX_BUNDLE_FILES {
            return Err(source_error(
                "AURW005",
                "WebCLAP archive has too many files",
            ));
        }
    }
    let root = common_root.unwrap_or_default();
    let strip_root = !root.is_empty()
        && raw
            .iter()
            .all(|(name, _)| name.starts_with(&(root.clone() + "/")));
    let mut contents = BTreeMap::new();
    for (name, bytes) in raw {
        let name = if strip_root {
            name[root.len() + 1..].to_owned()
        } else {
            name
        };
        insert_file(&mut contents, name, bytes)?;
    }
    validate_bundle(path.to_path_buf(), contents)
}

fn insert_file(
    output: &mut BTreeMap<String, Arc<[u8]>>,
    name: String,
    bytes: Vec<u8>,
) -> AuraliaResult<()> {
    if output.len() >= MAX_BUNDLE_FILES {
        return Err(source_error("AURW005", "WebCLAP bundle has too many files"));
    }
    let collision_key = name.to_lowercase();
    if output
        .keys()
        .any(|existing| existing.to_lowercase() == collision_key)
    {
        return Err(source_error(
            "AURW007",
            format!("duplicate or case-colliding WebCLAP path {name}"),
        ));
    }
    output.insert(name, Arc::from(bytes));
    Ok(())
}

fn validate_bundle(
    source: PathBuf,
    contents: BTreeMap<String, Arc<[u8]>>,
) -> AuraliaResult<WebClapBundle> {
    let total = contents.values().try_fold(0_u64, |total, bytes| {
        total
            .checked_add(bytes.len() as u64)
            .ok_or_else(|| source_error("AURW005", "WebCLAP bundle expanded size overflow"))
    })?;
    if contents.is_empty() || contents.len() > MAX_BUNDLE_FILES || total > MAX_BUNDLE_BYTES {
        return Err(source_error(
            "AURW005",
            "WebCLAP bundle exceeds size limits",
        ));
    }
    let manifest_bytes = contents
        .get("plugin.json")
        .ok_or_else(|| source_error("AURW008", "plugin.json is missing"))?;
    let manifest: WebClapManifest = serde_json::from_slice(manifest_bytes)
        .map_err(|error| source_error("AURW009", format!("invalid plugin.json: {error}")))?;
    let dialect = validate_manifest(&manifest, &contents)?;
    let module_path = manifest
        .entry
        .as_ref()
        .map(|entry| entry.module.as_str())
        .unwrap_or("module.wasm");
    let wasm = contents
        .get(module_path)
        .ok_or_else(|| source_error("AURW010", "module.wasm is missing"))?;
    let export_name = manifest
        .entry
        .as_ref()
        .map(|entry| entry.clap_entry_export.as_str())
        .unwrap_or("clap_entry");
    validate_module(wasm, dialect, export_name)?;
    let files = contents
        .iter()
        .map(|(path, bytes)| WebClapFile {
            path: path.clone(),
            bytes: bytes.len() as u64,
            sha256: format!("{:x}", Sha256::digest(bytes)),
        })
        .collect::<Vec<_>>();
    let mut bundle_hash = Sha256::new();
    bundle_hash.update(BUNDLE_FORMAT.as_bytes());
    for file in &files {
        bundle_hash.update((file.path.len() as u64).to_le_bytes());
        bundle_hash.update(file.path.as_bytes());
        bundle_hash.update(file.bytes.to_le_bytes());
        bundle_hash.update(file.sha256.as_bytes());
    }
    Ok(WebClapBundle {
        format: BUNDLE_FORMAT.into(),
        source,
        manifest,
        dialect,
        bundle_sha256: format!("{:x}", bundle_hash.finalize()),
        files,
        contents,
    })
}

fn validate_manifest(
    manifest: &WebClapManifest,
    contents: &BTreeMap<String, Arc<[u8]>>,
) -> AuraliaResult<WebClapDialect> {
    if manifest.manifest_version != 1 {
        return Err(source_error(
            "AURW011",
            format!(
                "unsupported WebCLAP manifest version {}",
                manifest.manifest_version
            ),
        ));
    }
    if !valid_plugin_id(&manifest.id)
        || manifest.name.trim().is_empty()
        || manifest.version.trim().is_empty()
        || manifest.license.trim().is_empty()
    {
        return Err(source_error(
            "AURW009",
            "manifest identity fields are invalid",
        ));
    }
    if !valid_semver(&manifest.version) {
        return Err(source_error("AURW009", "manifest version must be SemVer"));
    }
    let canonical_fields = [
        manifest.abi.is_some(),
        manifest.plugin_kind.is_some(),
        manifest.entry.is_some(),
    ];
    let dialect = if canonical_fields.iter().all(|value| *value) {
        if manifest.abi.as_deref() != Some("webclap1") {
            return Err(source_error("AURW011", "unsupported WebCLAP ABI"));
        }
        let entry = manifest.entry.as_ref().expect("checked");
        if entry.module != "module.wasm" || entry.clap_entry_export != "clap_entry" {
            return Err(source_error(
                "AURW010",
                "WebClap1 entry must be module.wasm:clap_entry",
            ));
        }
        WebClapDialect::CanonicalV1
    } else if canonical_fields.iter().any(|value| *value) {
        return Err(source_error(
            "AURW009",
            "canonical abi, plugin_kind and entry fields must be declared together",
        ));
    } else {
        WebClapDialect::LegacyDraft0
    };
    if manifest.has_ui {
        let ui = manifest
            .ui
            .as_ref()
            .ok_or_else(|| source_error("AURW012", "has_ui=true requires a ui declaration"))?;
        let (entry, width, height) = match dialect {
            WebClapDialect::CanonicalV1 => (
                ui.entry.as_deref().unwrap_or(""),
                ui.width.unwrap_or(0),
                ui.height.unwrap_or(0),
            ),
            WebClapDialect::LegacyDraft0 => {
                let size = ui.compact_size.as_ref();
                (
                    "ui/index.html",
                    size.map(|value| value.width).unwrap_or(0),
                    size.map(|value| value.height).unwrap_or(0),
                )
            }
        };
        if width == 0
            || height == 0
            || normalize_bundle_path(entry).is_err()
            || !entry.starts_with("ui/")
            || !contents.contains_key(entry)
        {
            return Err(source_error(
                "AURW012",
                "WebCLAP UI requires a safe ui/ entry and non-zero dimensions",
            ));
        }
    }
    if dialect == WebClapDialect::LegacyDraft0
        && (manifest.plugins.is_empty()
            || manifest
                .plugins
                .iter()
                .any(|plugin| plugin.id != manifest.id || plugin.name.trim().is_empty()))
    {
        return Err(source_error(
            "AURW013",
            "legacy bundle must declare its matching plugin entry",
        ));
    }
    Ok(dialect)
}

fn validate_module(
    wasm: &[u8],
    dialect: WebClapDialect,
    clap_entry_export: &str,
) -> AuraliaResult<()> {
    let engine = Engine::default();
    let module = Module::new(&engine, wasm)
        .map_err(|error| source_error("AURW010", format!("invalid module.wasm: {error}")))?;
    if module.imports().next().is_some() {
        return Err(source_error(
            "AURW010",
            "WebCLAP v1 module must not import host functions",
        ));
    }
    let mut clap_entry = false;
    let mut memory = false;
    for export in module.exports() {
        match (export.name(), export.ty()) {
            (name, ExternType::Func(ty)) if name == clap_entry_export => {
                clap_entry = dialect == WebClapDialect::CanonicalV1
                    && ty.params().is_empty()
                    && ty.results() == [ValType::I32];
            }
            (name, ExternType::Global(_)) if name == clap_entry_export => {
                clap_entry = dialect == WebClapDialect::LegacyDraft0;
            }
            ("memory", ExternType::Memory(_)) => memory = true,
            _ => {}
        }
    }
    if !clap_entry || !memory {
        return Err(source_error(
            "AURW010",
            "WebCLAP entry export has the wrong kind/signature or memory is missing",
        ));
    }
    Ok(())
}

fn normalize_bundle_path(path: &str) -> AuraliaResult<String> {
    if path.starts_with('/')
        || path.starts_with('\\')
        || path.as_bytes().get(1) == Some(&b':')
        || path
            .chars()
            .any(|value| value == '\0' || value.is_control())
    {
        return Err(source_error(
            "AURW003",
            "absolute, drive-qualified or control-character bundle path is not allowed",
        ));
    }
    let mut components = Vec::new();
    for raw in path.replace('\\', "/").split('/') {
        if raw.is_empty() || raw == "." {
            continue;
        }
        if raw == ".." {
            return Err(source_error(
                "AURW003",
                "bundle path traversal is not allowed",
            ));
        }
        let value: String = raw.nfc().collect();
        if value.contains(':') || value.ends_with(['.', ' ']) || is_windows_device(&value) {
            return Err(source_error("AURW003", "invalid bundle path component"));
        }
        components.push(value);
    }
    if components.is_empty() {
        return Err(source_error("AURW003", "empty bundle path is not allowed"));
    }
    Ok(components.join("/"))
}

fn is_windows_device(component: &str) -> bool {
    let stem = component
        .split('.')
        .next()
        .unwrap_or(component)
        .to_ascii_uppercase();
    matches!(stem.as_str(), "CON" | "PRN" | "AUX" | "NUL")
        || stem
            .strip_prefix("COM")
            .or_else(|| stem.strip_prefix("LPT"))
            .is_some_and(|suffix| {
                matches!(suffix, "1" | "2" | "3" | "4" | "5" | "6" | "7" | "8" | "9")
            })
}

fn valid_plugin_id(value: &str) -> bool {
    let bytes = value.as_bytes();
    (3..=128).contains(&bytes.len())
        && (bytes[0].is_ascii_lowercase() || bytes[0].is_ascii_digit())
        && bytes.iter().all(|byte| {
            byte.is_ascii_lowercase() || byte.is_ascii_digit() || matches!(byte, b'.' | b'_' | b'-')
        })
}

fn valid_semver(value: &str) -> bool {
    if value.is_empty() || value.matches('+').count() > 1 {
        return false;
    }
    let (without_build, build) = value
        .split_once('+')
        .map_or((value, None), |(core, suffix)| (core, Some(suffix)));
    if build.is_some_and(|suffix| !valid_semver_identifiers(suffix, false)) {
        return false;
    }
    let (core, prerelease) = without_build
        .split_once('-')
        .map_or((without_build, None), |(core, suffix)| (core, Some(suffix)));
    if prerelease.is_some_and(|suffix| !valid_semver_identifiers(suffix, true)) {
        return false;
    }
    let mut parts = core.split('.');
    let valid = |part: &str| {
        !part.is_empty()
            && part.bytes().all(|byte| byte.is_ascii_digit())
            && (part == "0" || !part.starts_with('0'))
    };
    parts.next().is_some_and(valid)
        && parts.next().is_some_and(valid)
        && parts.next().is_some_and(valid)
        && parts.next().is_none()
}

fn valid_semver_identifiers(value: &str, reject_numeric_leading_zero: bool) -> bool {
    !value.is_empty()
        && value.split('.').all(|identifier| {
            !identifier.is_empty()
                && identifier
                    .bytes()
                    .all(|byte| byte.is_ascii_alphanumeric() || byte == b'-')
                && (!reject_numeric_leading_zero
                    || !identifier.bytes().all(|byte| byte.is_ascii_digit())
                    || identifier == "0"
                    || !identifier.starts_with('0'))
        })
}

fn tagged_resource(id: &str, tag: &[u8]) -> ResourceId {
    let mut hash = Sha256::new();
    hash.update(BUNDLE_FORMAT.as_bytes());
    hash.update(tag);
    hash.update(id.as_bytes());
    ResourceId(hash.finalize()[..16].try_into().expect("SHA-256 prefix"))
}

fn source_error(code: &'static str, message: impl ToString) -> AuraliaError {
    AuraliaError::Source {
        code,
        message: message.to_string(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn imports_three_representative_fixtures_and_normalizes_abi() {
        let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/webclap");
        let mut ids = BTreeSet::new();
        for directory in [
            "z-audio-formula-drums.wclap",
            "z-audio-simple-eq.wclap",
            "z-audio-simple-synth.wclap",
        ] {
            let path = root.join(directory);
            let bundle = import_bundle(&path).unwrap();
            assert_eq!(bundle.format, BUNDLE_FORMAT);
            assert!(ids.insert(bundle.manifest.id.clone()));
            assert_eq!(&bundle.module()[..4], b"\0asm");
            if bundle.manifest.has_ui {
                assert!(bundle.ui_asset("ui/index.html").is_some());
            }
            let (manifest, module) = bundle.normalized_parts();
            assert_eq!(manifest.abi, PluginAbi::WebClapLegacy0);
            assert_eq!(module.bytes.as_ref(), bundle.module());
        }
        assert_eq!(
            ids,
            BTreeSet::from([
                "dev.zaudio.formula-drums".to_string(),
                "dev.zaudio.simple-eq".to_string(),
                "dev.zaudio.simple-synth".to_string(),
            ])
        );
    }

    #[test]
    fn rejects_escape_paths() {
        assert!(normalize_bundle_path("../module.wasm").is_err());
        assert!(normalize_bundle_path("C:/module.wasm").is_err());
        assert!(normalize_bundle_path("/module.wasm").is_err());
        assert!(normalize_bundle_path("ui/CON.js").is_err());
        assert!(normalize_bundle_path("ui/name. ").is_err());
    }

    #[test]
    fn canonical_entry_is_a_function_and_legacy_entry_is_explicit() {
        let function = wat::parse_str(
            r#"(module
                (memory (export "memory") 1)
                (func (export "clap_entry") (result i32) i32.const 8))"#,
        )
        .unwrap();
        let global = wat::parse_str(
            r#"(module
                (memory (export "memory") 1)
                (global (export "clap_entry") i32 (i32.const 8)))"#,
        )
        .unwrap();
        assert!(validate_module(&function, WebClapDialect::CanonicalV1, "clap_entry").is_ok());
        assert!(validate_module(&global, WebClapDialect::CanonicalV1, "clap_entry").is_err());
        assert!(validate_module(&global, WebClapDialect::LegacyDraft0, "clap_entry").is_ok());
        assert!(validate_module(&function, WebClapDialect::LegacyDraft0, "clap_entry").is_err());
    }

    #[test]
    fn canonical_manifest_is_strict_and_preserves_extensions() {
        let wasm = wat::parse_str(
            r#"(module
                (memory (export "memory") 1)
                (func (export "clap_entry") (result i32) i32.const 8))"#,
        )
        .unwrap();
        let manifest = serde_json::json!({
            "manifest_version": 1,
            "id": "dev.auralia.test",
            "name": "Canonical Test",
            "version": "1.2.3",
            "license": "MIT",
            "abi": "webclap1",
            "plugin_kind": "instrument",
            "entry": {"module":"module.wasm","clap_entry_export":"clap_entry"},
            "has_ui": false,
            "future_field": {"kept": true}
        });
        let bundle = validate_bundle(
            PathBuf::from("canonical.wclap"),
            BTreeMap::from([
                (
                    "plugin.json".into(),
                    Arc::from(serde_json::to_vec(&manifest).unwrap()),
                ),
                ("module.wasm".into(), Arc::from(wasm)),
            ]),
        )
        .unwrap();
        assert_eq!(bundle.dialect, WebClapDialect::CanonicalV1);
        assert_eq!(bundle.normalized_parts().0.abi, PluginAbi::WebClap1);
        assert!(bundle.manifest.extensions.contains_key("future_field"));
        assert_eq!(bundle.bundle_sha256.len(), 64);
        let state =
            WebClapStateEnvelope::encode(&bundle, PluginAbi::WebClap1, b"opaque state".to_vec())
                .unwrap();
        assert_eq!(
            WebClapStateEnvelope::decode_for_bundle(&state, &bundle)
                .unwrap()
                .state,
            b"opaque state"
        );
        let mut incompatible = bundle.clone();
        incompatible.manifest.version = "2.0.0".into();
        assert!(WebClapStateEnvelope::decode_for_bundle(&state, &incompatible).is_err());
    }
}

use crate::{
    error::{AuraliaError, AuraliaResult},
    ids::ProjectNamespaceId,
};
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use std::{
    collections::BTreeMap,
    fs,
    path::{Path, PathBuf},
    str::FromStr,
};

#[derive(Debug, Clone, Deserialize, Serialize)]
pub struct ProjectSection {
    pub name: String,
    pub namespace: String,
    pub language: String,
    pub authoring_sample_rate: u32,
}
#[derive(Debug, Clone, Deserialize, Serialize)]
pub struct BuildProfile {
    #[serde(default)]
    pub target: String,
    #[serde(default)]
    pub release: bool,
    #[serde(default)]
    pub allow_missing_media: bool,
}
#[derive(Debug, Clone, Deserialize, Serialize)]
#[serde(untagged)]
pub enum RootPaths {
    List(Vec<PathBuf>),
    Named(BTreeMap<String, PathBuf>),
}
impl Default for RootPaths {
    fn default() -> Self {
        Self::List(Vec::new())
    }
}
impl RootPaths {
    pub fn is_empty(&self) -> bool {
        match self {
            Self::List(values) => values.is_empty(),
            Self::Named(values) => values.is_empty(),
        }
    }
    pub fn values(&self) -> Box<dyn Iterator<Item = &PathBuf> + '_> {
        match self {
            Self::List(values) => Box::new(values.iter()),
            Self::Named(values) => Box::new(values.values()),
        }
    }
    pub fn named(&self, name: &str) -> Option<&PathBuf> {
        match self {
            Self::Named(values) => values.get(name),
            Self::List(values) => values
                .iter()
                .find(|path| path.file_name().is_some_and(|value| value == name)),
        }
    }
    fn into_vec(self) -> Vec<PathBuf> {
        match self {
            Self::List(values) => values,
            Self::Named(values) => values.into_values().collect(),
        }
    }
}
#[derive(Debug, Clone, Default, Deserialize, Serialize)]
pub struct RootConfig {
    #[serde(default)]
    pub roots: RootPaths,
}
#[derive(Debug, Clone, Deserialize, Serialize)]
pub struct BuildConfig {
    #[serde(default = "default_profile")]
    pub default_profile: String,
    #[serde(default = "default_bank")]
    pub default_bank: String,
}
impl Default for BuildConfig {
    fn default() -> Self {
        Self {
            default_profile: default_profile(),
            default_bank: default_bank(),
        }
    }
}
fn default_profile() -> String {
    "desktop".into()
}
fn default_bank() -> String {
    "Main".into()
}
#[derive(Debug, Clone, Deserialize, Serialize)]
pub struct ProjectManifest {
    pub project: ProjectSection,
    #[serde(default)]
    pub source_roots: Vec<PathBuf>,
    #[serde(default)]
    pub media_roots: Vec<PathBuf>,
    #[serde(default)]
    pub sources: RootConfig,
    #[serde(default)]
    pub media: RootConfig,
    #[serde(default)]
    pub plugins: RootConfig,
    #[serde(default)]
    pub build: BuildConfig,
    #[serde(default)]
    pub profile: BTreeMap<String, BuildProfile>,
    #[serde(default)]
    pub studio: StudioConfig,
}
#[derive(Debug, Clone, Default, Deserialize, Serialize)]
pub struct StudioConfig {
    #[serde(default)]
    pub default_workunit: BTreeMap<String, PathBuf>,
}
impl ProjectManifest {
    pub fn load_cargo_manifest(root: &Path) -> AuraliaResult<toml::Value> {
        let path = root.join("Cargo.toml");
        if !path.is_file() {
            return Err(AuraliaError::Source {
                code: "AUR1401",
                message: format!("Cargo.toml not found in {}", root.display()),
            });
        }
        let manifest: toml::Value = toml::from_str(&fs::read_to_string(path)?)?;
        if manifest.get("package").is_none() && manifest.get("workspace").is_none() {
            return Err(AuraliaError::Source {
                code: "AUR1402",
                message: "Cargo.toml must contain [package] or [workspace]".into(),
            });
        }
        Ok(manifest)
    }

    pub fn load(path: &Path) -> AuraliaResult<Self> {
        let v = Self::load_for_migration(path)?;
        if v.project.language != "0.4" {
            return Err(AuraliaError::Source {
                code: "AUR1001",
                message: format!(
                    "project language {} is not writable by this compiler",
                    v.project.language
                ),
            });
        }
        Ok(v)
    }
    pub fn load_for_migration(path: &Path) -> AuraliaResult<Self> {
        let text = fs::read_to_string(path)?;
        let mut v: Self = toml::from_str(&text)?;
        ProjectNamespaceId::from_str(&v.project.namespace)?.validate_v7()?;
        if v.project.authoring_sample_rate == 0 {
            return Err(AuraliaError::InvalidArgument(
                "authoring_sample_rate is zero".into(),
            ));
        }
        if v.source_roots.is_empty() {
            v.source_roots = std::mem::take(&mut v.sources.roots).into_vec();
        }
        if v.source_roots.is_empty() {
            v.source_roots.push(PathBuf::from("audio"));
        }
        if v.media_roots.is_empty() {
            v.media_roots = std::mem::take(&mut v.media.roots).into_vec();
        }
        if v.media_roots.is_empty() {
            v.media_roots.push(PathBuf::from("media"));
        }
        v.sources.roots = RootPaths::List(v.source_roots.clone());
        v.media.roots = RootPaths::List(v.media_roots.clone());
        Ok(v)
    }
    pub fn namespace(&self) -> AuraliaResult<ProjectNamespaceId> {
        ProjectNamespaceId::from_str(&self.project.namespace)?.validate_v7()
    }
    pub fn discover(start: &Path) -> AuraliaResult<(PathBuf, Self)> {
        let (root, _) = Self::discover_manifest(start)?;
        let manifest = Self::load(&root.join("Auralia.toml"))?;
        Ok((root, manifest))
    }
    pub fn discover_for_migration(start: &Path) -> AuraliaResult<(PathBuf, Self)> {
        let (root, manifest_path) = Self::discover_manifest(start)?;
        Ok((root, Self::load_for_migration(&manifest_path)?))
    }
    fn discover_manifest(start: &Path) -> AuraliaResult<(PathBuf, PathBuf)> {
        let mut current = start.canonicalize()?;
        if current.is_file() {
            current.pop();
        }
        loop {
            let candidate = current.join("Auralia.toml");
            if candidate.is_file() {
                return Ok((current, candidate));
            }
            if !current.pop() {
                return Err(AuraliaError::Source {
                    code: "AUR1002",
                    message: "Auralia.toml not found".into(),
                });
            }
        }
    }
    pub fn source_files(&self, root: &Path) -> AuraliaResult<Vec<PathBuf>> {
        let mut out = Vec::new();
        for dir in &self.source_roots {
            collect_ext(&root.join(dir), "aur", &mut out)?
        }
        out.sort_by_key(|p| normalize_path(root, p));
        Ok(out)
    }
    pub fn resolve_media(&self, root: &Path, path: &str) -> AuraliaResult<PathBuf> {
        if let Some(explicit) = path.strip_prefix('@') {
            let (root_name, rest) = explicit.split_once('/').ok_or_else(|| {
                AuraliaError::InvalidArgument("explicit media path must be @root/path".into())
            })?;
            let candidates: Vec<_> = self
                .media_roots
                .iter()
                .filter(|r| r.file_name().is_some_and(|n| n == root_name))
                .map(|r| root.join(r).join(rest))
                .filter(|p| p.is_file())
                .collect();
            return exactly_one(candidates, path);
        }
        let candidates = self
            .media_roots
            .iter()
            .map(|r| root.join(r).join(path))
            .filter(|p| p.is_file())
            .collect();
        exactly_one(candidates, path)
    }
    pub fn preferred_workunit(&self, logical_path: &str) -> Option<&Path> {
        self.studio
            .default_workunit
            .iter()
            .filter(|(prefix, _)| logical_path.starts_with(prefix.as_str()))
            .max_by_key(|(prefix, _)| prefix.len())
            .map(|(_, path)| path.as_path())
    }
}
fn exactly_one(mut v: Vec<PathBuf>, name: &str) -> AuraliaResult<PathBuf> {
    match v.len() {
        1 => Ok(v.remove(0)),
        0 => Err(AuraliaError::Source {
            code: "AUR1101",
            message: format!("missing media {name}"),
        }),
        _ => Err(AuraliaError::Source {
            code: "AUR1102",
            message: format!("ambiguous media {name}"),
        }),
    }
}
fn collect_ext(path: &Path, ext: &str, out: &mut Vec<PathBuf>) -> AuraliaResult<()> {
    if !path.exists() {
        return Ok(());
    }
    for e in fs::read_dir(path)? {
        let p = e?.path();
        if p.is_dir() {
            collect_ext(&p, ext, out)?
        } else if p.extension().is_some_and(|v| v == ext) {
            out.push(p)
        }
    }
    Ok(())
}
fn normalize_path(root: &Path, path: &Path) -> String {
    path.strip_prefix(root)
        .unwrap_or(path)
        .to_string_lossy()
        .replace('\\', "/")
        .to_lowercase()
}
pub fn file_hash(path: &Path) -> AuraliaResult<[u8; 32]> {
    Ok(Sha256::digest(fs::read(path)?).into())
}
pub fn project_revision(root: &Path, files: &[PathBuf]) -> AuraliaResult<[u8; 32]> {
    let mut leaves = Vec::new();
    for p in files {
        let mut h = Sha256::new();
        h.update(normalize_path(root, p).as_bytes());
        h.update(file_hash(p)?);
        leaves.push(<[u8; 32]>::from(h.finalize()))
    }
    if leaves.is_empty() {
        return Ok(Sha256::digest([]).into());
    }
    while leaves.len() > 1 {
        let mut next = Vec::with_capacity(leaves.len().div_ceil(2));
        for pair in leaves.chunks(2) {
            let mut h = Sha256::new();
            h.update(pair[0]);
            h.update(*pair.get(1).unwrap_or(&pair[0]));
            next.push(h.finalize().into())
        }
        leaves = next
    }
    Ok(leaves[0])
}

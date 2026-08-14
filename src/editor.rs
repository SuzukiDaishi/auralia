//! Standalone Editor project-opening boundary.

use crate::{
    error::{AuraliaError, AuraliaResult},
    lsp::LspIndex,
    project::ProjectManifest,
    toolchain::{BuildResult, CheckedProject, build_project, check_project},
};
use std::{
    fs,
    path::{Path, PathBuf},
};

#[derive(Debug)]
pub struct EditorProject {
    root: PathBuf,
    manifest: ProjectManifest,
    cargo_manifest: toml::Value,
    language_service: LspIndex,
    media_files: Vec<PathBuf>,
    plugin_manifests: Vec<PathBuf>,
}

impl EditorProject {
    pub fn open(selected_directory: &Path) -> AuraliaResult<Self> {
        let root = selected_directory.canonicalize()?;
        if !root.is_dir() {
            return Err(AuraliaError::InvalidArgument(format!(
                "Editor project is not a directory: {}",
                root.display()
            )));
        }
        if !root.join("Auralia.toml").is_file() {
            return Err(AuraliaError::Source {
                code: "AUR1002",
                message: format!("Auralia.toml not found in {}", root.display()),
            });
        }
        let cargo_manifest = ProjectManifest::load_cargo_manifest(&root)?;
        let manifest = ProjectManifest::load(&root.join("Auralia.toml"))?;
        let language_service = LspIndex::build(&root, &manifest)?;
        let mut media_files = Vec::new();
        for media_root in &manifest.media_roots {
            collect_files(&root.join(media_root), None, &mut media_files)?;
        }
        let mut plugin_manifests = Vec::new();
        collect_files(
            &root.join("plugins"),
            Some("Cargo.toml"),
            &mut plugin_manifests,
        )?;
        media_files.sort();
        media_files.dedup();
        plugin_manifests.sort();
        Ok(Self {
            root,
            manifest,
            cargo_manifest,
            language_service,
            media_files,
            plugin_manifests,
        })
    }

    pub fn root(&self) -> &Path {
        &self.root
    }

    pub fn manifest(&self) -> &ProjectManifest {
        &self.manifest
    }

    pub fn cargo_manifest(&self) -> &toml::Value {
        &self.cargo_manifest
    }

    pub fn language_service(&self) -> &LspIndex {
        &self.language_service
    }

    pub fn media_files(&self) -> &[PathBuf] {
        &self.media_files
    }

    pub fn plugin_manifests(&self) -> &[PathBuf] {
        &self.plugin_manifests
    }

    pub fn local_session_directory(&self) -> PathBuf {
        self.root.join(".auralia/session")
    }

    pub fn check(&self) -> AuraliaResult<CheckedProject> {
        check_project(&self.root)
    }

    pub fn build(&self, profile: Option<&str>) -> AuraliaResult<BuildResult> {
        build_project(&self.root, profile, None, None)
    }
}

fn collect_files(
    path: &Path,
    exact_name: Option<&str>,
    output: &mut Vec<PathBuf>,
) -> AuraliaResult<()> {
    if !path.exists() {
        return Ok(());
    }
    for entry in fs::read_dir(path)? {
        let path = entry?.path();
        if path.is_dir() {
            collect_files(&path, exact_name, output)?;
        } else if exact_name.is_none_or(|name| path.file_name().is_some_and(|value| value == name))
        {
            output.push(path);
        }
    }
    Ok(())
}

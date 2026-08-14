use crate::error::{AuraliaError, AuraliaResult};
use serde::{Deserialize, Serialize};
use std::{
    collections::BTreeMap,
    fs::{self, File},
    io::Write,
    path::{Path, PathBuf},
};
use uuid::Uuid;

pub const EDITOR_SESSION_SCHEMA: u32 = 1;

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct EditorSession {
    pub schema_version: u32,
    pub theme: String,
    pub selected_resource: Option<String>,
    pub tabs: Vec<String>,
    pub pinned_tabs: Vec<String>,
    pub layout: BTreeMap<String, serde_json::Value>,
    pub shortcuts: BTreeMap<String, String>,
    pub audition_mode: String,
    pub audition_context: String,
    #[serde(default)]
    pub loop_enabled: bool,
    #[serde(default)]
    pub loop_start_samples: u64,
    #[serde(default)]
    pub loop_end_samples: u64,
    pub mixer_session: BTreeMap<String, serde_json::Value>,
}

impl Default for EditorSession {
    fn default() -> Self {
        Self {
            schema_version: EDITOR_SESSION_SCHEMA,
            theme: "dark".into(),
            selected_resource: None,
            tabs: Vec::new(),
            pinned_tabs: Vec::new(),
            layout: BTreeMap::new(),
            shortcuts: BTreeMap::new(),
            audition_mode: "Isolated".into(),
            audition_context: "A".into(),
            loop_enabled: false,
            loop_start_samples: 0,
            loop_end_samples: 0,
            mixer_session: BTreeMap::new(),
        }
    }
}

impl EditorSession {
    pub fn load(project_root: &Path) -> AuraliaResult<Self> {
        let path = Self::path(project_root);
        if !path.is_file() {
            return Ok(Self::default());
        }
        let session: Self =
            serde_json::from_slice(&fs::read(&path)?).map_err(|error| AuraliaError::Source {
                code: "AUR-EDITOR-SESSION-0001",
                message: format!("invalid Editor session {}: {error}", path.display()),
            })?;
        if session.schema_version > EDITOR_SESSION_SCHEMA {
            return Err(AuraliaError::UnsupportedFeature(session.schema_version));
        }
        session.validate()?;
        Ok(session)
    }

    pub fn save(&self, project_root: &Path) -> AuraliaResult<()> {
        self.validate()?;
        let path = Self::path(project_root);
        let directory = path.parent().expect("session path has parent");
        fs::create_dir_all(directory)?;
        let temporary = directory.join(format!("editor.{}.tmp", Uuid::now_v7()));
        let bytes = serde_json::to_vec_pretty(self)?;
        let mut file = File::create(&temporary)?;
        file.write_all(&bytes)?;
        file.sync_all()?;
        drop(file);
        replace_existing(&temporary, &path)?;
        if let Ok(directory) = File::open(directory) {
            let _ = directory.sync_all();
        }
        Ok(())
    }

    pub fn path(project_root: &Path) -> PathBuf {
        project_root.join(".auralia/session/editor.json")
    }

    fn validate(&self) -> AuraliaResult<()> {
        if self.schema_version != EDITOR_SESSION_SCHEMA {
            return Err(AuraliaError::UnsupportedFeature(self.schema_version));
        }
        if !matches!(self.theme.as_str(), "dark" | "light")
            || !matches!(self.audition_mode.as_str(), "Isolated" | "Game-Accurate")
            || !matches!(self.audition_context.as_str(), "A" | "B")
        {
            return Err(AuraliaError::InvalidArgument(
                "invalid Editor session enum value".into(),
            ));
        }
        if self.loop_enabled && self.loop_start_samples >= self.loop_end_samples {
            return Err(AuraliaError::InvalidArgument(
                "invalid Editor session loop range".into(),
            ));
        }
        Ok(())
    }
}

fn replace_existing(temporary: &Path, path: &Path) -> AuraliaResult<()> {
    let backup = path.with_extension(format!("{}.bak", Uuid::now_v7()));
    if path.is_file() {
        fs::rename(path, &backup)?;
    }
    if let Err(error) = fs::rename(temporary, path) {
        if backup.is_file() {
            let _ = fs::rename(&backup, path);
        }
        let _ = fs::remove_file(temporary);
        return Err(error.into());
    }
    let _ = fs::remove_file(backup);
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn session_roundtrip_is_atomic_and_versioned() {
        let temporary = tempfile::tempdir().unwrap();
        let mut session = EditorSession {
            theme: "light".into(),
            selected_resource: Some("resource:test".into()),
            ..EditorSession::default()
        };
        session.tabs.push("resource:test".into());
        session.save(temporary.path()).unwrap();
        assert_eq!(EditorSession::load(temporary.path()).unwrap(), session);
        assert!(
            fs::read_dir(temporary.path().join(".auralia/session"))
                .unwrap()
                .all(|entry| !entry.unwrap().path().to_string_lossy().ends_with(".tmp"))
        );
    }
}

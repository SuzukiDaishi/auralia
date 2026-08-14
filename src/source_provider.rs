use crate::error::{AuraliaError, AuraliaResult};
use std::{
    collections::BTreeMap,
    fs,
    path::{Path, PathBuf},
    sync::Arc,
};

/// Single source abstraction shared by validation services. Paths are absolute
/// project paths; overlays shadow disk without mutating the working tree.
pub trait SourceProvider: Send + Sync {
    fn read(&self, path: &Path) -> AuraliaResult<Vec<u8>>;

    fn read_text(&self, path: &Path) -> AuraliaResult<String> {
        String::from_utf8(self.read(path)?).map_err(|error| AuraliaError::Source {
            code: "AUR2002",
            message: format!("{} is not UTF-8: {error}", path.display()),
        })
    }
}

#[derive(Debug, Default, Clone, Copy)]
pub struct DiskSourceProvider;

impl SourceProvider for DiskSourceProvider {
    fn read(&self, path: &Path) -> AuraliaResult<Vec<u8>> {
        Ok(fs::read(path)?)
    }
}

#[derive(Clone)]
pub struct OverlaySourceProvider {
    base: Arc<dyn SourceProvider>,
    files: BTreeMap<PathBuf, Vec<u8>>,
}

impl std::fmt::Debug for OverlaySourceProvider {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        formatter
            .debug_struct("OverlaySourceProvider")
            .field("files", &self.files.keys().collect::<Vec<_>>())
            .finish()
    }
}

impl OverlaySourceProvider {
    pub fn new(base: Arc<dyn SourceProvider>) -> Self {
        Self {
            base,
            files: BTreeMap::new(),
        }
    }

    pub fn with_text_files(
        base: Arc<dyn SourceProvider>,
        files: impl IntoIterator<Item = (PathBuf, String)>,
    ) -> Self {
        Self {
            base,
            files: files
                .into_iter()
                .map(|(path, text)| (path, text.into_bytes()))
                .collect(),
        }
    }

    pub fn insert(&mut self, path: PathBuf, bytes: Vec<u8>) {
        self.files.insert(path, bytes);
    }
}

impl SourceProvider for OverlaySourceProvider {
    fn read(&self, path: &Path) -> AuraliaResult<Vec<u8>> {
        if let Some(bytes) = self.files.get(path) {
            return Ok(bytes.clone());
        }
        self.base.read(path)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn overlay_shadows_disk_without_writing_it() {
        let temporary = tempfile::tempdir().unwrap();
        let path = temporary.path().join("source.aur");
        fs::write(&path, "disk").unwrap();
        let provider = OverlaySourceProvider::with_text_files(
            Arc::new(DiskSourceProvider),
            [(path.clone(), "memory".into())],
        );
        assert_eq!(provider.read_text(&path).unwrap(), "memory");
        assert_eq!(fs::read_to_string(path).unwrap(), "disk");
    }
}

use crate::{
    authoring_fs::atomic_replace_files,
    error::{AuraliaError, AuraliaResult},
    project::file_hash,
    semantic::SemanticSourceDiff,
};
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use std::{
    collections::BTreeMap,
    fs::{self, File},
    io::Write,
    path::{Path, PathBuf},
    time::{SystemTime, UNIX_EPOCH},
};
use uuid::Uuid;

const SCHEMA: u32 = 1;
const MAX_ENTRIES: usize = 256;
const MAX_BYTES: u64 = 256 * 1024 * 1024;
const MAX_AGE_SECONDS: u64 = 30 * 24 * 60 * 60;

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
struct JournalIndex {
    schema: u32,
    entries: Vec<String>,
    cursor: usize,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
struct JournalFile {
    path: PathBuf,
    before: Vec<u8>,
    after: Vec<u8>,
    before_sha256: [u8; 32],
    after_sha256: [u8; 32],
}

#[derive(Debug, Clone, Serialize, Deserialize)]
struct JournalEntry {
    schema: u32,
    id: String,
    created_unix: u64,
    reason: String,
    files: Vec<JournalFile>,
}

pub fn record(
    root: &Path,
    id: &str,
    reason: &str,
    diffs: &[SemanticSourceDiff],
) -> AuraliaResult<()> {
    if diffs.is_empty() {
        return Ok(());
    }
    let root = root.canonicalize()?;
    let directory = journal_directory(&root);
    fs::create_dir_all(&directory)?;
    let mut index = load_index(&root)?;
    for stale in index.entries.drain(index.cursor..) {
        let _ = fs::remove_file(directory.join(format!("{stale}.json")));
    }
    let files = diffs
        .iter()
        .map(|diff| {
            let canonical_path = diff.path.canonicalize()?;
            let relative = canonical_path.strip_prefix(&root).map_err(|_| {
                AuraliaError::InvalidArgument(format!(
                    "undo source escaped project root: {}",
                    diff.path.display()
                ))
            })?;
            Ok(JournalFile {
                path: relative.to_path_buf(),
                before: diff.before.as_bytes().to_vec(),
                after: diff.after.as_bytes().to_vec(),
                before_sha256: Sha256::digest(diff.before.as_bytes()).into(),
                after_sha256: Sha256::digest(diff.after.as_bytes()).into(),
            })
        })
        .collect::<AuraliaResult<Vec<_>>>()?;
    let entry = JournalEntry {
        schema: SCHEMA,
        id: id.to_owned(),
        created_unix: now(),
        reason: reason.to_owned(),
        files,
    };
    atomic_json(&directory.join(format!("{id}.json")), &entry)?;
    index.entries.push(id.to_owned());
    index.cursor = index.entries.len();
    prune(&root, &mut index)?;
    save_index(&root, &index)
}

pub fn undo(root: &Path) -> AuraliaResult<Option<String>> {
    apply(root, false)
}

pub fn redo(root: &Path) -> AuraliaResult<Option<String>> {
    apply(root, true)
}

fn apply(root: &Path, redo: bool) -> AuraliaResult<Option<String>> {
    let root = root.canonicalize()?;
    let mut index = load_index(&root)?;
    let position = if redo {
        if index.cursor >= index.entries.len() {
            return Ok(None);
        }
        index.cursor
    } else {
        if index.cursor == 0 {
            return Ok(None);
        }
        index.cursor - 1
    };
    let id = index.entries[position].clone();
    let entry: JournalEntry = serde_json::from_slice(&fs::read(
        journal_directory(&root).join(format!("{id}.json")),
    )?)?;
    if entry.schema != SCHEMA {
        return Err(AuraliaError::UnsupportedFeature(entry.schema));
    }
    let mut expected = BTreeMap::new();
    let mut writes = BTreeMap::new();
    for file in &entry.files {
        let expected_hash = if redo {
            file.before_sha256
        } else {
            file.after_sha256
        };
        if file_hash(&root.join(&file.path))? != expected_hash {
            return Err(AuraliaError::RevisionConflict(
                file.path.display().to_string(),
            ));
        }
        expected.insert(file.path.clone(), expected_hash);
        writes.insert(
            file.path.clone(),
            if redo {
                file.after.clone()
            } else {
                file.before.clone()
            },
        );
    }
    atomic_replace_files(&root, &writes, &expected)?;
    index.cursor = if redo { position + 1 } else { position };
    save_index(&root, &index)?;
    Ok(Some(id))
}

fn load_index(root: &Path) -> AuraliaResult<JournalIndex> {
    let path = journal_directory(root).join("index.json");
    if !path.is_file() {
        return Ok(JournalIndex {
            schema: SCHEMA,
            entries: Vec::new(),
            cursor: 0,
        });
    }
    let index: JournalIndex = serde_json::from_slice(&fs::read(path)?)?;
    if index.schema != SCHEMA || index.cursor > index.entries.len() {
        return Err(AuraliaError::InvalidArgument(
            "invalid Editor undo journal index".into(),
        ));
    }
    Ok(index)
}

fn save_index(root: &Path, index: &JournalIndex) -> AuraliaResult<()> {
    atomic_json(&journal_directory(root).join("index.json"), index)
}

fn prune(root: &Path, index: &mut JournalIndex) -> AuraliaResult<()> {
    let directory = journal_directory(root);
    let oldest_allowed = now().saturating_sub(MAX_AGE_SECONDS);
    loop {
        let total_bytes = index.entries.iter().try_fold(0_u64, |total, id| {
            Ok::<_, std::io::Error>(
                total
                    + fs::metadata(directory.join(format!("{id}.json")))
                        .map(|metadata| metadata.len())
                        .unwrap_or(0),
            )
        })?;
        let expired = index.entries.first().is_some_and(|id| {
            fs::read(directory.join(format!("{id}.json")))
                .ok()
                .and_then(|bytes| serde_json::from_slice::<JournalEntry>(&bytes).ok())
                .is_some_and(|entry| entry.created_unix < oldest_allowed)
        });
        if index.entries.len() <= MAX_ENTRIES && total_bytes <= MAX_BYTES && !expired {
            break;
        }
        let removed = index.entries.remove(0);
        index.cursor = index.cursor.saturating_sub(1);
        let _ = fs::remove_file(directory.join(format!("{removed}.json")));
    }
    Ok(())
}

fn atomic_json(path: &Path, value: &impl Serialize) -> AuraliaResult<()> {
    fs::create_dir_all(path.parent().expect("journal path has parent"))?;
    let temporary = path.with_extension(format!("{}.tmp", Uuid::now_v7()));
    let mut file = File::create(&temporary)?;
    file.write_all(&serde_json::to_vec_pretty(value)?)?;
    file.sync_all()?;
    drop(file);
    let backup = path.with_extension(format!("{}.bak", Uuid::now_v7()));
    if path.is_file() {
        fs::rename(path, &backup)?;
    }
    if let Err(error) = fs::rename(&temporary, path) {
        if backup.is_file() {
            let _ = fs::rename(&backup, path);
        }
        let _ = fs::remove_file(temporary);
        return Err(error.into());
    }
    let _ = fs::remove_file(backup);
    Ok(())
}

fn journal_directory(root: &Path) -> PathBuf {
    root.join(".auralia/session/undo")
}

fn now() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap_or_default()
        .as_secs()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn journal_restores_disk_bytes_and_detects_external_changes() {
        let temporary = tempfile::tempdir().unwrap();
        let path = temporary.path().join("main.aur");
        fs::write(&path, "before").unwrap();
        let expected =
            BTreeMap::from([(PathBuf::from("main.aur"), Sha256::digest(b"before").into())]);
        atomic_replace_files(
            temporary.path(),
            &BTreeMap::from([(PathBuf::from("main.aur"), b"after".to_vec())]),
            &expected,
        )
        .unwrap();
        record(
            temporary.path(),
            "command-1",
            "test",
            &[SemanticSourceDiff {
                path: path.clone(),
                before: "before".into(),
                after: "after".into(),
            }],
        )
        .unwrap();
        assert_eq!(undo(temporary.path()).unwrap(), Some("command-1".into()));
        assert_eq!(fs::read_to_string(&path).unwrap(), "before");
        assert_eq!(redo(temporary.path()).unwrap(), Some("command-1".into()));
        assert_eq!(fs::read_to_string(&path).unwrap(), "after");
        fs::write(&path, "external").unwrap();
        assert!(matches!(
            undo(temporary.path()),
            Err(AuraliaError::RevisionConflict(_))
        ));
    }
}

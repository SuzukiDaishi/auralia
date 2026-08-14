use crate::{
    error::{AuraliaError, AuraliaResult},
    project::file_hash,
};
use serde::{Deserialize, Serialize};
use std::{
    collections::BTreeMap,
    fs::{self, File},
    io::Write,
    path::{Component, Path, PathBuf},
};
use uuid::Uuid;

const WAL_SCHEMA: u32 = 1;
pub const MISSING_FILE_HASH: [u8; 32] = [0; 32];

#[derive(Debug, Clone, Serialize, Deserialize)]
struct WalEntry {
    target: PathBuf,
    temporary: PathBuf,
    backup: PathBuf,
    had_original: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
struct Wal {
    schema: u32,
    id: String,
    phase: String,
    entries: Vec<WalEntry>,
}

pub fn atomic_replace_files(
    root: &Path,
    writes: &BTreeMap<PathBuf, Vec<u8>>,
    expected: &BTreeMap<PathBuf, [u8; 32]>,
) -> AuraliaResult<()> {
    let root = root.canonicalize()?;
    if writes.is_empty() || writes.keys().any(|path| !safe_relative(path)) {
        return Err(AuraliaError::InvalidArgument(
            "atomic authoring write has no files or an unsafe path".into(),
        ));
    }
    for path in writes.keys() {
        let expected_hash = expected.get(path).ok_or_else(|| {
            AuraliaError::InvalidArgument(format!(
                "atomic authoring write has no expected hash for {}",
                path.display()
            ))
        })?;
        let target = root.join(path);
        let current_hash = if target.is_file() {
            file_hash(&target)?
        } else {
            MISSING_FILE_HASH
        };
        if current_hash != *expected_hash {
            return Err(AuraliaError::RevisionConflict(path.display().to_string()));
        }
        if target.is_file() && fs::metadata(&target)?.permissions().readonly() {
            return Err(AuraliaError::InvalidArgument(format!(
                "Work Unit is read-only: {}",
                path.display()
            )));
        }
    }

    let id = Uuid::now_v7().to_string();
    let transaction_directory = root.join(".auralia/session/transactions");
    fs::create_dir_all(&transaction_directory)?;
    let wal_path = transaction_directory.join(format!("{id}.json"));
    let entries = writes
        .keys()
        .map(|target| {
            let parent = target.parent().unwrap_or_else(|| Path::new(""));
            let name = target.file_name().unwrap_or_default().to_string_lossy();
            WalEntry {
                target: target.clone(),
                temporary: parent.join(format!(".{name}.{id}.tmp")),
                backup: parent.join(format!(".{name}.{id}.bak")),
                had_original: root.join(target).is_file(),
            }
        })
        .collect::<Vec<_>>();
    let mut wal = Wal {
        schema: WAL_SCHEMA,
        id,
        phase: "staging".into(),
        entries,
    };
    write_wal(&wal_path, &wal)?;
    for entry in &wal.entries {
        let bytes = writes.get(&entry.target).expect("WAL target has bytes");
        let path = root.join(&entry.temporary);
        if let Some(parent) = path.parent() {
            fs::create_dir_all(parent)?;
        }
        let mut file = File::create(&path)?;
        file.write_all(bytes)?;
        file.sync_all()?;
    }
    wal.phase = "applying".into();
    write_wal(&wal_path, &wal)?;

    for entry in &wal.entries {
        let target = root.join(&entry.target);
        let temporary = root.join(&entry.temporary);
        let backup = root.join(&entry.backup);
        let apply = if entry.had_original {
            fs::rename(&target, &backup).and_then(|_| fs::rename(&temporary, &target))
        } else {
            fs::rename(&temporary, &target)
        };
        if let Err(error) = apply {
            rollback(&root, &wal.entries);
            let _ = fs::remove_file(&wal_path);
            return Err(error.into());
        }
        sync_parent(&target);
    }
    wal.phase = "committed".into();
    write_wal(&wal_path, &wal)?;
    for entry in &wal.entries {
        let _ = fs::remove_file(root.join(&entry.backup));
        let _ = fs::remove_file(root.join(&entry.temporary));
    }
    fs::remove_file(&wal_path)?;
    sync_parent(&wal_path);
    Ok(())
}

pub fn recover_pending_transactions(root: &Path) -> AuraliaResult<usize> {
    let root = root.canonicalize()?;
    let directory = root.join(".auralia/session/transactions");
    if !directory.is_dir() {
        return Ok(0);
    }
    let mut recovered = 0;
    for entry in fs::read_dir(&directory)? {
        let path = entry?.path();
        if path.extension().is_none_or(|extension| extension != "json") {
            continue;
        }
        let wal: Wal = serde_json::from_slice(&fs::read(&path)?)?;
        if wal.schema != WAL_SCHEMA
            || wal.entries.iter().any(|entry| {
                !safe_relative(&entry.target)
                    || !safe_relative(&entry.temporary)
                    || !safe_relative(&entry.backup)
            })
        {
            return Err(AuraliaError::InvalidArgument(format!(
                "invalid authoring WAL {}",
                path.display()
            )));
        }
        if wal.phase == "committed" {
            for entry in &wal.entries {
                let _ = fs::remove_file(root.join(&entry.backup));
                let _ = fs::remove_file(root.join(&entry.temporary));
            }
        } else {
            rollback(&root, &wal.entries);
        }
        fs::remove_file(path)?;
        recovered += 1;
    }
    Ok(recovered)
}

fn rollback(root: &Path, entries: &[WalEntry]) {
    for entry in entries.iter().rev() {
        let target = root.join(&entry.target);
        let backup = root.join(&entry.backup);
        if backup.is_file() {
            let _ = fs::remove_file(&target);
            let _ = fs::rename(&backup, &target);
        } else if !entry.had_original {
            let _ = fs::remove_file(&target);
        }
        let _ = fs::remove_file(root.join(&entry.temporary));
        sync_parent(&target);
    }
}

fn write_wal(path: &Path, wal: &Wal) -> AuraliaResult<()> {
    let mut file = File::create(path)?;
    file.write_all(&serde_json::to_vec_pretty(wal)?)?;
    file.sync_all()?;
    sync_parent(path);
    Ok(())
}

fn sync_parent(path: &Path) {
    if let Some(parent) = path.parent()
        && let Ok(directory) = File::open(parent)
    {
        let _ = directory.sync_all();
    }
}

fn safe_relative(path: &Path) -> bool {
    !path.is_absolute()
        && path
            .components()
            .all(|component| matches!(component, Component::Normal(_)))
}

#[cfg(test)]
mod tests {
    use super::*;
    use sha2::{Digest, Sha256};

    #[test]
    fn wal_write_checks_hash_and_leaves_no_transaction_files() {
        let temporary = tempfile::tempdir().unwrap();
        let target = PathBuf::from("audio/main.aur");
        fs::create_dir_all(temporary.path().join("audio")).unwrap();
        fs::write(temporary.path().join(&target), b"before").unwrap();
        let expected = BTreeMap::from([(target.clone(), Sha256::digest(b"before").into())]);
        let writes = BTreeMap::from([(target.clone(), b"after".to_vec())]);
        atomic_replace_files(temporary.path(), &writes, &expected).unwrap();
        assert_eq!(fs::read(temporary.path().join(target)).unwrap(), b"after");
        let wal_dir = temporary.path().join(".auralia/session/transactions");
        assert_eq!(fs::read_dir(wal_dir).unwrap().count(), 0);
    }

    #[test]
    fn wal_can_atomically_create_multiple_new_files() {
        let temporary = tempfile::tempdir().unwrap();
        let bank = PathBuf::from("target/auralia/desktop/Main.abank");
        let report = PathBuf::from("target/auralia/desktop/Main.size.json");
        let expected = BTreeMap::from([
            (bank.clone(), MISSING_FILE_HASH),
            (report.clone(), MISSING_FILE_HASH),
        ]);
        let writes = BTreeMap::from([
            (bank.clone(), b"bank".to_vec()),
            (report.clone(), b"{}".to_vec()),
        ]);
        atomic_replace_files(temporary.path(), &writes, &expected).unwrap();
        assert_eq!(fs::read(temporary.path().join(bank)).unwrap(), b"bank");
        assert_eq!(fs::read(temporary.path().join(report)).unwrap(), b"{}");
    }
}

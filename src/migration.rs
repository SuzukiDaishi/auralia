use crate::{
    error::{AuraliaError, AuraliaResult},
    project::{ProjectManifest, file_hash},
    semantic::{SemanticOperation, SemanticTransaction},
};
use std::{collections::BTreeMap, fs, path::Path};

/// Produces a reviewable, atomic transaction. Migration analysis may read old
/// versions, but the regular compiler remains strict about one writable version.
pub fn migrate_project(
    project: &Path,
    to: &str,
) -> AuraliaResult<(std::path::PathBuf, SemanticTransaction)> {
    if to != "0.4" {
        return Err(AuraliaError::UnsupportedFeature(
            to.split('.')
                .next_back()
                .and_then(|value| value.parse().ok())
                .unwrap_or(u32::MAX),
        ));
    }
    let (root, manifest) = ProjectManifest::discover_for_migration(project)?;
    let from = manifest.project.language.clone();
    if from == to {
        return Err(AuraliaError::InvalidArgument(format!(
            "project already uses language {to}"
        )));
    }
    let manifest_path = root.join("Auralia.toml");
    let manifest_source = fs::read_to_string(&manifest_path)?;
    let (language_start, language_end) = find_toml_language_value(&manifest_source, &from)?;
    let mut touched_file_hashes = BTreeMap::new();
    let mut operations = Vec::new();
    let manifest_relative = std::path::PathBuf::from("Auralia.toml");
    touched_file_hashes.insert(manifest_relative.clone(), hex(&file_hash(&manifest_path)?));
    operations.push(SemanticOperation::ReplaceRange {
        path: manifest_relative,
        start: language_start,
        end: language_end,
        text: format!("\"{to}\""),
    });
    for source_path in manifest.source_files(&root)? {
        let source = fs::read_to_string(&source_path)?;
        let expected = format!("auralia \"{from}\";");
        let Some(start) = source.find(&expected) else {
            return Err(AuraliaError::Source {
                code: "AUR2101",
                message: format!(
                    "{} does not begin with the project language {from}",
                    source_path.display()
                ),
            });
        };
        if !source[..start].trim().is_empty() {
            return Err(AuraliaError::Source {
                code: "AUR2102",
                message: format!(
                    "{} has content before its language header",
                    source_path.display()
                ),
            });
        }
        let relative = source_path
            .strip_prefix(&root)
            .map_err(|_| AuraliaError::Internal("source outside project root".into()))?
            .to_path_buf();
        touched_file_hashes.insert(relative.clone(), hex(&file_hash(&source_path)?));
        operations.push(SemanticOperation::ReplaceRange {
            path: relative,
            start,
            end: start + expected.len(),
            text: format!("auralia \"{to}\";"),
        });
    }
    Ok((
        root,
        SemanticTransaction {
            base_revision: format!("language-{from}"),
            touched_file_hashes,
            operations,
            author: "auralia migrate".into(),
            reason: format!("migrate language {from} to {to}"),
        },
    ))
}

fn find_toml_language_value(source: &str, expected: &str) -> AuraliaResult<(usize, usize)> {
    for line in source.split_inclusive('\n') {
        let line_start = line.as_ptr() as usize - source.as_ptr() as usize;
        let trimmed = line.trim_start();
        if !trimmed.starts_with("language") {
            continue;
        }
        let Some((_, value)) = trimmed.split_once('=') else {
            continue;
        };
        let value = value.trim();
        let quoted = format!("\"{expected}\"");
        if value.trim_end_matches(['\r', '\n']).trim() != quoted {
            return Err(AuraliaError::Source {
                code: "AUR2103",
                message: "project language value is not canonical".into(),
            });
        }
        let relative = line.find(&quoted).expect("validated quoted value");
        return Ok((line_start + relative, line_start + relative + quoted.len()));
    }
    Err(AuraliaError::Source {
        code: "AUR2104",
        message: "Auralia.toml project language field not found".into(),
    })
}

fn hex(bytes: &[u8]) -> String {
    bytes.iter().map(|byte| format!("{byte:02x}")).collect()
}

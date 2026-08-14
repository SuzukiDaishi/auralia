use crate::{
    error::{AuraliaError, AuraliaResult},
    midi::MidiSource,
    project::file_hash,
    property::{PropertyId, PropertyRegistry, PropertyValue},
    syntax::LosslessCst,
};
use schemars::JsonSchema;
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use std::{
    collections::BTreeMap,
    fs,
    path::{Path, PathBuf},
    sync::Arc,
};
use ts_rs::TS;

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(tag = "op", rename_all = "snake_case")]
pub enum SemanticOperation {
    SetDisplayName {
        path: PathBuf,
        symbol: String,
        value: String,
    },
    RenameSymbol {
        path: PathBuf,
        old: String,
        new: String,
    },
    SetProperty {
        path: PathBuf,
        symbol: String,
        property: String,
        value: String,
    },
    UnsetProperty {
        path: PathBuf,
        symbol: String,
        property: String,
    },
    SetFolderDefault {
        path: PathBuf,
        folder: String,
        property: String,
        value: String,
    },
    UnsetFolderDefault {
        path: PathBuf,
        folder: String,
        property: String,
    },
    ReplaceRange {
        path: PathBuf,
        start: usize,
        end: usize,
        text: String,
    },
    ReplaceMidiSource {
        path: PathBuf,
        source: MidiSource,
    },
}
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct SemanticTransaction {
    pub base_revision: String,
    pub touched_file_hashes: BTreeMap<PathBuf, String>,
    pub operations: Vec<SemanticOperation>,
    pub author: String,
    pub reason: String,
}
#[derive(Debug, Clone)]
pub struct PreparedTransaction {
    root: PathBuf,
    writes: BTreeMap<PathBuf, String>,
    expected: BTreeMap<PathBuf, [u8; 32]>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema, TS)]
pub struct SemanticSourceDiff {
    pub path: PathBuf,
    pub before: String,
    pub after: String,
}

#[derive(Debug, Clone)]
pub struct PropertyMatrixRow {
    pub path: PathBuf,
    pub symbol: String,
    pub effective_static: f64,
}

#[derive(Debug, Clone)]
pub struct PropertyPromotionRow {
    pub logical_path: String,
    pub selected: bool,
    pub local_override: Option<f64>,
}

#[derive(Debug, Clone, PartialEq)]
pub struct PropertyPromotionPreview {
    pub common_parent: String,
    pub selected_count: usize,
    pub extra_unselected: Vec<String>,
    pub redundant_overrides: Vec<String>,
}

pub fn property_matrix_numeric_transaction(
    root: &Path,
    base_revision: impl Into<String>,
    rows: &[PropertyMatrixRow],
    property: PropertyId,
    input: &str,
    author: impl Into<String>,
    reason: impl Into<String>,
) -> AuraliaResult<SemanticTransaction> {
    if rows.is_empty() {
        return Err(AuraliaError::InvalidArgument(
            "Property Matrix selection is empty".into(),
        ));
    }
    let descriptor = PropertyRegistry::core()
        .get(property)
        .ok_or_else(|| AuraliaError::InvalidArgument("unknown property".into()))?;
    if !matches!(descriptor.value_type.as_str(), "f32" | "u32" | "i32") {
        return Err(AuraliaError::InvalidArgument(format!(
            "{} is not a numeric Property Matrix column",
            descriptor.name
        )));
    }
    let edit = parse_matrix_numeric_input(input, descriptor.unit.as_deref())?;
    let property_name = property_dsl_name(&descriptor.name);
    let mut touched_file_hashes = BTreeMap::new();
    let mut operations = Vec::with_capacity(rows.len());
    for row in rows {
        let full = root.join(&row.path);
        touched_file_hashes
            .entry(row.path.clone())
            .or_insert(encode_hex(&file_hash(&full)?));
        if edit == MatrixNumericEdit::Unset {
            operations.push(SemanticOperation::UnsetProperty {
                path: row.path.clone(),
                symbol: row.symbol.clone(),
                property: property_name.clone(),
            });
            continue;
        }
        let raw = edit.evaluate(row.effective_static)?;
        let value = validate_matrix_numeric(property, descriptor.value_type.as_str(), raw)?;
        operations.push(SemanticOperation::SetProperty {
            path: row.path.clone(),
            symbol: row.symbol.clone(),
            property: property_name.clone(),
            value: format_matrix_property_value(&value, descriptor.unit.as_deref()),
        });
    }
    Ok(SemanticTransaction {
        base_revision: base_revision.into(),
        touched_file_hashes,
        operations,
        author: author.into(),
        reason: reason.into(),
    })
}

pub fn preview_property_promotion(
    common_parent: impl Into<String>,
    rows: &[PropertyPromotionRow],
    promoted_value: f64,
) -> AuraliaResult<PropertyPromotionPreview> {
    if !promoted_value.is_finite() {
        return Err(AuraliaError::InvalidArgument(
            "promoted value is NaN/Inf".into(),
        ));
    }
    let common_parent = common_parent.into();
    let is_descendant = |path: &str| {
        path == common_parent
            || path
                .strip_prefix(&common_parent)
                .is_some_and(|suffix| suffix.starts_with("::"))
    };
    let selected_count = rows.iter().filter(|row| row.selected).count();
    let extra_unselected = rows
        .iter()
        .filter(|row| is_descendant(&row.logical_path) && !row.selected)
        .map(|row| row.logical_path.clone())
        .collect();
    let redundant_overrides = rows
        .iter()
        .filter(|row| {
            is_descendant(&row.logical_path)
                && row
                    .local_override
                    .is_some_and(|value| value.to_bits() == promoted_value.to_bits())
        })
        .map(|row| row.logical_path.clone())
        .collect();
    Ok(PropertyPromotionPreview {
        common_parent,
        selected_count,
        extra_unselected,
        redundant_overrides,
    })
}

#[derive(Debug, Clone, Copy, PartialEq)]
enum MatrixNumericEdit {
    Absolute(f64),
    Add(f64),
    Subtract(f64),
    Multiply(f64),
    Unset,
}

impl MatrixNumericEdit {
    fn evaluate(self, current: f64) -> AuraliaResult<f64> {
        let value = match self {
            Self::Absolute(value) => value,
            Self::Add(value) => current + value,
            Self::Subtract(value) => current - value,
            Self::Multiply(value) => current * value,
            Self::Unset => return Err(AuraliaError::Internal("Unset evaluation".into())),
        };
        if !value.is_finite() {
            return Err(AuraliaError::InvalidArgument(
                "Property Matrix result is NaN/Inf".into(),
            ));
        }
        Ok(value)
    }
}

fn parse_matrix_numeric_input(input: &str, unit: Option<&str>) -> AuraliaResult<MatrixNumericEdit> {
    let input = input.trim();
    if input == "~" {
        return Ok(MatrixNumericEdit::Unset);
    }
    let (kind, value) = if let Some(value) = input.strip_prefix("+=") {
        (1, value)
    } else if let Some(value) = input.strip_prefix("-=") {
        (2, value)
    } else if let Some(value) = input.strip_prefix("*=") {
        (3, value)
    } else {
        (0, input)
    };
    let mut value = value.trim();
    if let Some(unit) = unit {
        if value
            .to_ascii_lowercase()
            .ends_with(&unit.to_ascii_lowercase())
        {
            value = value[..value.len() - unit.len()].trim_end();
        }
    }
    let value: f64 = value.parse().map_err(|_| {
        AuraliaError::InvalidArgument(format!("invalid Property Matrix numeric input {input}"))
    })?;
    if !value.is_finite() {
        return Err(AuraliaError::InvalidArgument(
            "Property Matrix input is NaN/Inf".into(),
        ));
    }
    Ok(match kind {
        1 => MatrixNumericEdit::Add(value),
        2 => MatrixNumericEdit::Subtract(value),
        3 => MatrixNumericEdit::Multiply(value),
        _ => MatrixNumericEdit::Absolute(value),
    })
}

fn validate_matrix_numeric(
    property: PropertyId,
    value_type: &str,
    value: f64,
) -> AuraliaResult<PropertyValue> {
    let value = match value_type {
        "f32" => PropertyValue::F32(value as f32),
        "u32" if value.fract() == 0.0 && value >= 0.0 && value <= u32::MAX as f64 => {
            PropertyValue::U32(value as u32)
        }
        "i32" if value.fract() == 0.0 && value >= i32::MIN as f64 && value <= i32::MAX as f64 => {
            PropertyValue::I32(value as i32)
        }
        "u32" | "i32" => {
            return Err(AuraliaError::InvalidArgument(
                "integer property requires an in-range integer".into(),
            ));
        }
        _ => return Err(AuraliaError::InvalidArgument("non-numeric property".into())),
    };
    PropertyRegistry::core().validate_value(property, &value)
}

fn format_matrix_property_value(value: &PropertyValue, unit: Option<&str>) -> String {
    let number = match value {
        PropertyValue::F32(value) if *value == 0.0 => "0".into(),
        PropertyValue::F32(value) => value.to_string(),
        PropertyValue::U32(value) => value.to_string(),
        PropertyValue::I32(value) => value.to_string(),
        _ => unreachable!("numeric Property Matrix value"),
    };
    match unit {
        Some(unit) => format!("{number}{}", unit.to_ascii_lowercase()),
        None => number,
    }
}

fn property_dsl_name(name: &str) -> String {
    let mut out = String::new();
    for (index, ch) in name.chars().enumerate() {
        if ch.is_uppercase() && index != 0 {
            out.push('_');
        }
        out.extend(ch.to_lowercase());
    }
    out
}
impl SemanticTransaction {
    pub fn prepare(&self, root: &Path) -> AuraliaResult<PreparedTransaction> {
        let root = root.canonicalize()?;
        let mut writes = BTreeMap::new();
        let mut expected = BTreeMap::new();
        for (path, hex) in &self.touched_file_hashes {
            let full = root.join(path);
            let actual = file_hash(&full)?;
            if encode_hex(&actual) != *hex {
                return Err(AuraliaError::RevisionConflict(path.display().to_string()));
            }
            expected.insert(full.clone(), actual);
            writes.insert(full.clone(), fs::read_to_string(full)?);
        }
        for op in &self.operations {
            let path = root.join(op.path());
            let source = writes
                .get(&path)
                .ok_or_else(|| {
                    AuraliaError::InvalidArgument(format!(
                        "operation touches undeclared file {}",
                        path.display()
                    ))
                })?
                .clone();
            let next = apply_operation(&source, op)?;
            if path.extension().is_some_and(|extension| extension == "aur") {
                if !LosslessCst::parse(next.clone()).diagnostics().is_empty() {
                    return Err(AuraliaError::Source {
                        code: "AUR2001",
                        message: format!(
                            "operation makes {} syntactically invalid",
                            path.display()
                        ),
                    });
                }
            } else if path.file_name().is_some_and(|name| name == "Auralia.toml") {
                toml::from_str::<toml::Value>(&next).map_err(|error| AuraliaError::Source {
                    code: "AUR2001",
                    message: format!("operation makes {} invalid: {error}", path.display()),
                })?;
            } else if path
                .file_name()
                .and_then(|name| name.to_str())
                .is_some_and(|name| name.ends_with(".aem.json"))
            {
                let mut midi: MidiSource =
                    serde_json::from_str(&next).map_err(|error| AuraliaError::Source {
                        code: "AUR2001",
                        message: format!("operation makes {} invalid: {error}", path.display()),
                    })?;
                midi.validate_and_sort()?;
            }
            writes.insert(path, next);
        }
        if root.join("Auralia.toml").is_file() {
            validate_project_overlay(&root, &writes)?;
        }
        Ok(PreparedTransaction {
            root,
            writes,
            expected,
        })
    }
}

fn validate_project_overlay(root: &Path, writes: &BTreeMap<PathBuf, String>) -> AuraliaResult<()> {
    let manifest = match crate::project::ProjectManifest::load(&root.join("Auralia.toml")) {
        Ok(manifest) => manifest,
        Err(AuraliaError::Source {
            code: "AUR1001", ..
        }) => return Ok(()),
        Err(error) => return Err(error),
    };
    let disk = crate::source_provider::DiskSourceProvider;
    let provider = crate::source_provider::OverlaySourceProvider::with_text_files(
        Arc::new(disk),
        writes.clone(),
    );

    let baseline_compile = crate::compiler::compile_project_with_provider(root, &manifest, &disk);
    let overlay_compile =
        crate::compiler::compile_project_with_provider(root, &manifest, &provider);
    match (baseline_compile, overlay_compile) {
        (Ok(baseline), Ok(overlay)) => {
            let baseline = baseline
                .diagnostics
                .iter()
                .map(compiler_diagnostic_key)
                .collect::<std::collections::BTreeSet<_>>();
            if let Some(diagnostic) = overlay
                .diagnostics
                .iter()
                .find(|item| !baseline.contains(&compiler_diagnostic_key(item)))
            {
                return Err(AuraliaError::Source {
                    code: "AUR2003",
                    message: format!(
                        "overlay validation failed in {}: {} {}",
                        diagnostic.path.display(),
                        diagnostic.code,
                        diagnostic.message
                    ),
                });
            }
        }
        (Ok(_), Err(error)) => return Err(error),
        (Err(baseline), Err(overlay)) if baseline.to_string() == overlay.to_string() => {}
        (Err(_), Ok(_)) => {}
        (_, Err(error)) => return Err(error),
    }

    let baseline_lsp = crate::lsp::LspIndex::build_with_provider(root, &manifest, &disk)?;
    let overlay_lsp = crate::lsp::LspIndex::build_with_provider(root, &manifest, &provider)?;
    let baseline = baseline_lsp
        .diagnostics()
        .iter()
        .map(lsp_diagnostic_key)
        .collect::<std::collections::BTreeSet<_>>();
    if let Some(diagnostic) = overlay_lsp
        .diagnostics()
        .iter()
        .find(|item| !baseline.contains(&lsp_diagnostic_key(item)))
    {
        return Err(AuraliaError::Source {
            code: "AUR2004",
            message: format!(
                "overlay language validation failed in {}: {} {}",
                diagnostic.location.path.display(),
                diagnostic.code,
                diagnostic.message
            ),
        });
    }
    Ok(())
}

fn compiler_diagnostic_key(diagnostic: &crate::compiler::CompilerDiagnostic) -> String {
    format!(
        "{}|{}|{}",
        diagnostic.path.display(),
        diagnostic.code,
        diagnostic.message
    )
}

fn lsp_diagnostic_key(diagnostic: &crate::lsp::LspDiagnostic) -> String {
    format!(
        "{}|{}|{}",
        diagnostic.location.path.display(),
        diagnostic.code,
        diagnostic.message
    )
}

impl SemanticOperation {
    fn path(&self) -> &Path {
        match self {
            Self::SetDisplayName { path, .. }
            | Self::RenameSymbol { path, .. }
            | Self::SetProperty { path, .. }
            | Self::UnsetProperty { path, .. }
            | Self::SetFolderDefault { path, .. }
            | Self::UnsetFolderDefault { path, .. }
            | Self::ReplaceRange { path, .. } => path,
            Self::ReplaceMidiSource { path, .. } => path,
        }
    }
}
impl PreparedTransaction {
    pub fn source_diffs(&self) -> AuraliaResult<Vec<SemanticSourceDiff>> {
        Ok(self
            .writes
            .iter()
            .filter_map(|(path, after)| {
                fs::read_to_string(path)
                    .ok()
                    .filter(|before| before != after)
                    .map(|before| SemanticSourceDiff {
                        path: path.clone(),
                        before,
                        after: after.clone(),
                    })
            })
            .collect())
    }

    pub fn commit(self) -> AuraliaResult<()> {
        let writes = self
            .writes
            .into_iter()
            .map(|(path, text)| {
                path.strip_prefix(&self.root)
                    .map(|relative| (relative.to_path_buf(), text.into_bytes()))
                    .map_err(|_| {
                        AuraliaError::InvalidArgument(format!(
                            "semantic write escaped project root: {}",
                            path.display()
                        ))
                    })
            })
            .collect::<AuraliaResult<BTreeMap<_, _>>>()?;
        let expected = self
            .expected
            .into_iter()
            .map(|(path, hash)| {
                path.strip_prefix(&self.root)
                    .map(|relative| (relative.to_path_buf(), hash))
                    .map_err(|_| {
                        AuraliaError::InvalidArgument(format!(
                            "semantic expected hash escaped project root: {}",
                            path.display()
                        ))
                    })
            })
            .collect::<AuraliaResult<BTreeMap<_, _>>>()?;
        crate::authoring_fs::atomic_replace_files(&self.root, &writes, &expected)
    }
}
fn apply_operation(source: &str, op: &SemanticOperation) -> AuraliaResult<String> {
    match op {
        SemanticOperation::ReplaceRange {
            start, end, text, ..
        } => LosslessCst::parse(source.into()).replace_range(*start..*end, text),
        SemanticOperation::RenameSymbol { old, new, .. } => {
            if !valid_ident(new) {
                return Err(AuraliaError::InvalidArgument("invalid new symbol".into()));
            }
            replace_ident(source, old, new)
        }
        SemanticOperation::SetDisplayName { symbol, value, .. } => {
            set_display_name(source, symbol, value)
        }
        SemanticOperation::SetProperty {
            symbol,
            property,
            value,
            ..
        } => set_property(source, symbol, property, Some(value)),
        SemanticOperation::UnsetProperty {
            symbol, property, ..
        } => set_property(source, symbol, property, None),
        SemanticOperation::SetFolderDefault {
            folder,
            property,
            value,
            ..
        } => set_folder_default(source, folder, property, Some(value)),
        SemanticOperation::UnsetFolderDefault {
            folder, property, ..
        } => set_folder_default(source, folder, property, None),
        SemanticOperation::ReplaceMidiSource { source, .. } => {
            String::from_utf8(source.canonical_json()?).map_err(|error| {
                AuraliaError::InvalidArgument(format!("MIDI JSON is not UTF-8: {error}"))
            })
        }
    }
}
fn valid_ident(v: &str) -> bool {
    let mut c = v.chars();
    c.next().is_some_and(|c| c == '_' || c.is_alphabetic())
        && c.all(|c| c == '_' || c.is_alphanumeric())
}
fn replace_ident(source: &str, old: &str, new: &str) -> AuraliaResult<String> {
    let cst = LosslessCst::parse(source.into());
    let mut out = String::new();
    let mut cursor = 0;
    for t in cst.tokens() {
        if t.kind == crate::syntax::TokenKind::Ident && &source[t.range.clone()] == old {
            out.push_str(&source[cursor..t.range.start]);
            out.push_str(new);
            cursor = t.range.end
        }
    }
    out.push_str(&source[cursor..]);
    Ok(out)
}
fn find_decl(source: &str, symbol: &str) -> AuraliaResult<usize> {
    const DECLARATIONS: &[&str] = &[
        "folder",
        "audio",
        "midi",
        "playable",
        "event",
        "parameter",
        "state",
        "switch",
        "switchdef",
        "mixer",
        "bus",
        "category",
        "snapshot",
        "timeline",
        "instrument",
        "generator",
        "attenuation",
        "localization",
        "plugin",
        "bank",
    ];
    let cst = LosslessCst::parse(source.to_owned());
    let significant: Vec<_> = cst
        .tokens()
        .iter()
        .filter(|token| {
            !matches!(
                token.kind,
                crate::syntax::TokenKind::Whitespace | crate::syntax::TokenKind::Comment
            )
        })
        .collect();
    significant
        .windows(2)
        .find(|pair| {
            DECLARATIONS.contains(&&source[pair[0].range.clone()])
                && &source[pair[1].range.clone()] == symbol
        })
        .map(|pair| pair[1].range.start)
        .ok_or_else(|| AuraliaError::Source {
            code: "AUR2002",
            message: format!("symbol {symbol} not found"),
        })
}
fn insert_attribute(source: &str, symbol: &str, attribute: &str) -> AuraliaResult<String> {
    let at = find_decl(source, symbol)?;
    let line = source[..at].rfind('\n').map_or(0, |v| v + 1);
    let mut out = source.to_owned();
    out.insert_str(line, &format!("{attribute}\n"));
    Ok(out)
}
fn set_display_name(source: &str, symbol: &str, value: &str) -> AuraliaResult<String> {
    let at = find_decl(source, symbol)?;
    let declaration_line = source[..at].rfind('\n').map_or(0, |value| value + 1);
    let mut attribute_start = declaration_line;
    while attribute_start > 0 {
        let previous_end = attribute_start - 1;
        let previous_start = source[..previous_end]
            .rfind('\n')
            .map_or(0, |value| value + 1);
        if !source[previous_start..previous_end]
            .trim_start()
            .starts_with('@')
        {
            break;
        }
        attribute_start = previous_start;
    }
    let prefix = &source[attribute_start..declaration_line];
    let replacement = format!("@display({})", serde_json::to_string(value)?);
    if let Some(relative) = prefix.find("@display(") {
        let start = attribute_start + relative;
        let end = source[start..declaration_line]
            .find(')')
            .map(|offset| start + offset + 1)
            .ok_or_else(|| AuraliaError::Source {
                code: "AUR2006",
                message: "unterminated @display attribute".into(),
            })?;
        let mut out = source.to_owned();
        out.replace_range(start..end, &replacement);
        Ok(out)
    } else {
        insert_attribute(source, symbol, &replacement)
    }
}
fn set_property(
    source: &str,
    symbol: &str,
    property: &str,
    value: Option<&str>,
) -> AuraliaResult<String> {
    let at = find_decl(source, symbol)?;
    let (open, close) = declaration_block(source, at)?;
    if let Some((open, close)) = open.zip(close) {
        set_property_in_block(source, open, close, property, value, "    ")
    } else if let Some(value) = value {
        let semicolon = source[at..]
            .find(';')
            .map(|offset| at + offset)
            .ok_or_else(|| AuraliaError::Source {
                code: "AUR2003",
                message: "declaration has no body or semicolon".into(),
            })?;
        let mut out = source.to_owned();
        out.insert_str(semicolon, &format!(" {{ {property} {value}; }}"));
        Ok(out)
    } else {
        Ok(source.to_owned())
    }
}

fn set_folder_default(
    source: &str,
    folder: &str,
    property: &str,
    value: Option<&str>,
) -> AuraliaResult<String> {
    let at = find_decl(source, folder)?;
    let (open, close) = declaration_block(source, at)?;
    let (open, close) = open.zip(close).ok_or_else(|| AuraliaError::Source {
        code: "AUR2003",
        message: "Folder has no body".into(),
    })?;
    if let Some((defaults_open, defaults_close)) =
        named_child_block(source, open, close, "defaults")?
    {
        return set_property_in_block(
            source,
            defaults_open,
            defaults_close,
            property,
            value,
            "        ",
        );
    }
    let Some(value) = value else {
        return Ok(source.to_owned());
    };
    let mut out = source.to_owned();
    out.insert_str(
        open + 1,
        &format!("\n    defaults {{\n        {property} {value};\n    }}"),
    );
    Ok(out)
}

fn declaration_block(source: &str, at: usize) -> AuraliaResult<(Option<usize>, Option<usize>)> {
    let cst = LosslessCst::parse(source.to_owned());
    let mut open = None;
    for token in cst.tokens().iter().filter(|token| token.range.start >= at) {
        let text = &source[token.range.clone()];
        if text == ";" {
            return Ok((None, None));
        }
        if text == "{" {
            open = Some(token.range.start);
            break;
        }
    }
    let Some(open) = open else {
        return Ok((None, None));
    };
    Ok((Some(open), Some(find_matching_brace(source, open)?)))
}

fn find_matching_brace(source: &str, open: usize) -> AuraliaResult<usize> {
    let cst = LosslessCst::parse(source.to_owned());
    let mut depth = 0_u32;
    for token in cst
        .tokens()
        .iter()
        .filter(|token| token.range.start >= open)
    {
        match &source[token.range.clone()] {
            "{" => depth += 1,
            "}" => {
                depth = depth.saturating_sub(1);
                if depth == 0 {
                    return Ok(token.range.start);
                }
            }
            _ => {}
        }
    }
    Err(AuraliaError::Source {
        code: "AUR2005",
        message: "unclosed declaration".into(),
    })
}

fn named_child_block(
    source: &str,
    parent_open: usize,
    parent_close: usize,
    name: &str,
) -> AuraliaResult<Option<(usize, usize)>> {
    let cst = LosslessCst::parse(source.to_owned());
    let tokens = cst.tokens();
    let mut depth = 0_u32;
    for (index, token) in tokens.iter().enumerate() {
        if token.range.start < parent_open || token.range.start > parent_close {
            continue;
        }
        let text = &source[token.range.clone()];
        match text {
            "{" => depth += 1,
            "}" => depth = depth.saturating_sub(1),
            _ if depth == 1 && text == name => {
                if let Some(open_token) = tokens[index + 1..]
                    .iter()
                    .find(|candidate| {
                        !matches!(
                            candidate.kind,
                            crate::syntax::TokenKind::Whitespace
                                | crate::syntax::TokenKind::Comment
                        )
                    })
                    .filter(|candidate| &source[candidate.range.clone()] == "{")
                {
                    let open = open_token.range.start;
                    return Ok(Some((open, find_matching_brace(source, open)?)));
                }
            }
            _ => {}
        }
    }
    Ok(None)
}

fn set_property_in_block(
    source: &str,
    open: usize,
    close: usize,
    property: &str,
    value: Option<&str>,
    indent: &str,
) -> AuraliaResult<String> {
    let cst = LosslessCst::parse(source.to_owned());
    let tokens = cst.tokens();
    let mut depth = 0_u32;
    for (index, token) in tokens.iter().enumerate() {
        if token.range.start < open || token.range.start > close {
            continue;
        }
        let text = &source[token.range.clone()];
        match text {
            "{" => depth += 1,
            "}" => depth = depth.saturating_sub(1),
            _ if depth == 1 && text == property => {
                let end = tokens[index..]
                    .iter()
                    .find(|candidate| {
                        candidate.range.start < close && &source[candidate.range.clone()] == ";"
                    })
                    .map(|candidate| candidate.range.end)
                    .ok_or_else(|| AuraliaError::Source {
                        code: "AUR2004",
                        message: "property has no semicolon".into(),
                    })?;
                let mut out = source.to_owned();
                let replacement =
                    value.map_or(String::new(), |value| format!("{property} {value};"));
                out.replace_range(token.range.start..end, &replacement);
                return Ok(out);
            }
            _ => {}
        }
    }
    if let Some(value) = value {
        let mut out = source.to_owned();
        out.insert_str(open + 1, &format!("\n{indent}{property} {value};"));
        Ok(out)
    } else {
        Ok(source.to_owned())
    }
}
fn encode_hex(v: &[u8]) -> String {
    v.iter().map(|b| format!("{b:02x}")).collect()
}
pub fn revision_hex(files: &BTreeMap<PathBuf, [u8; 32]>) -> String {
    let mut h = Sha256::new();
    for (p, v) in files {
        h.update(p.to_string_lossy().as_bytes());
        h.update(v)
    }
    encode_hex(&h.finalize())
}

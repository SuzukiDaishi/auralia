use crate::{
    error::{AuraliaError, AuraliaResult},
    project::{ProjectManifest, file_hash},
    property::{PropertyId, PropertyRegistry},
    semantic::{SemanticOperation, SemanticTransaction},
    syntax::{LosslessCst, TokenKind},
};
use schemars::JsonSchema;
use serde::{Deserialize, Serialize};
use std::{
    collections::{BTreeMap, BTreeSet},
    fs,
    path::{Path, PathBuf},
};
use ts_rs::TS;
use uuid::Uuid;

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema, TS)]
pub struct SourceLocation {
    pub path: PathBuf,
    pub start: usize,
    pub end: usize,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema, TS)]
pub struct LspDiagnostic {
    pub code: String,
    pub message: String,
    pub location: SourceLocation,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct CompletionItem {
    pub label: String,
    pub detail: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct HoverInfo {
    pub name: String,
    pub value_type: String,
    pub unit: Option<String>,
    pub static_default: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct LspCodeAction {
    pub title: String,
    pub operation: SemanticOperation,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct SymbolRecord {
    pub name: String,
    pub kind: String,
    pub definition: SourceLocation,
    pub authoring_id: Option<String>,
}

#[derive(Debug, Clone)]
struct Symbol {
    name: String,
    kind: String,
    definition: SourceLocation,
    id: Option<String>,
    id_range: Option<(usize, usize)>,
    insert_attribute_at: usize,
}

#[derive(Debug, Clone)]
pub struct LspIndex {
    root: PathBuf,
    files: BTreeMap<PathBuf, String>,
    symbols: Vec<Symbol>,
    diagnostics: Vec<LspDiagnostic>,
    media: Vec<String>,
}

impl LspIndex {
    pub fn build(root: &Path, manifest: &ProjectManifest) -> AuraliaResult<Self> {
        Self::build_with_provider(root, manifest, &crate::source_provider::DiskSourceProvider)
    }

    pub fn build_with_provider(
        root: &Path,
        manifest: &ProjectManifest,
        provider: &dyn crate::source_provider::SourceProvider,
    ) -> AuraliaResult<Self> {
        let root = root.canonicalize()?;
        let mut files = BTreeMap::new();
        let mut symbols = Vec::new();
        let mut diagnostics = Vec::new();
        for full_path in manifest.source_files(&root)? {
            let path = full_path
                .strip_prefix(&root)
                .map_err(|_| AuraliaError::Internal("source outside project root".into()))?
                .to_path_buf();
            let source = provider.read_text(&full_path)?;
            let cst = LosslessCst::parse(source.clone());
            diagnostics.extend(cst.diagnostics().iter().map(|diagnostic| LspDiagnostic {
                code: diagnostic.code.into(),
                message: diagnostic.message.clone(),
                location: SourceLocation {
                    path: path.clone(),
                    start: diagnostic.range.start,
                    end: diagnostic.range.end,
                },
            }));
            symbols.extend(scan_symbols(&path, &source, &cst));
            files.insert(path, source);
        }
        let mut ids: BTreeMap<String, Vec<usize>> = BTreeMap::new();
        for (index, symbol) in symbols.iter().enumerate() {
            if let Some(id) = &symbol.id {
                ids.entry(id.clone()).or_default().push(index);
            } else {
                diagnostics.push(LspDiagnostic {
                    code: "AUR1212".into(),
                    message: format!("{} {} requires @id(UUIDv7)", symbol.kind, symbol.name),
                    location: symbol.definition.clone(),
                });
            }
        }
        for (id, duplicates) in ids.iter().filter(|(_, entries)| entries.len() > 1) {
            for index in duplicates {
                diagnostics.push(LspDiagnostic {
                    code: "AUR1211".into(),
                    message: format!("duplicate AuthoringId {id}"),
                    location: symbols[*index].definition.clone(),
                });
            }
        }
        let media = collect_media(&root, &manifest.media_roots)?;
        Ok(Self {
            root,
            files,
            symbols,
            diagnostics,
            media,
        })
    }

    pub fn diagnostics(&self) -> &[LspDiagnostic] {
        &self.diagnostics
    }

    pub fn symbols(&self) -> Vec<SymbolRecord> {
        self.symbols
            .iter()
            .map(|symbol| SymbolRecord {
                name: symbol.name.clone(),
                kind: symbol.kind.clone(),
                definition: symbol.definition.clone(),
                authoring_id: symbol.id.clone(),
            })
            .collect()
    }

    pub fn source_text(&self, path: &Path) -> Option<&str> {
        self.files.get(path).map(String::as_str)
    }

    pub fn symbol_completions(&self) -> Vec<CompletionItem> {
        self.symbols
            .iter()
            .map(|symbol| CompletionItem {
                label: symbol.name.clone(),
                detail: symbol.kind.clone(),
            })
            .collect()
    }

    pub fn property_completions(&self) -> Vec<CompletionItem> {
        PropertyRegistry::core()
            .descriptors()
            .map(|(_, descriptor)| CompletionItem {
                label: property_dsl_name(&descriptor.name),
                detail: match &descriptor.unit {
                    Some(unit) => format!("{} ({unit})", descriptor.value_type),
                    None => descriptor.value_type.clone(),
                },
            })
            .collect()
    }

    pub fn enum_completions(&self, property: PropertyId) -> AuraliaResult<Vec<CompletionItem>> {
        let descriptor = PropertyRegistry::core()
            .get(property)
            .ok_or_else(|| AuraliaError::InvalidArgument("unknown property".into()))?;
        Ok(descriptor
            .enum_values
            .iter()
            .map(|value| CompletionItem {
                label: value.clone(),
                detail: descriptor.name.clone(),
            })
            .collect())
    }

    pub fn media_completions(&self) -> Vec<CompletionItem> {
        self.media
            .iter()
            .map(|path| CompletionItem {
                label: path.clone(),
                detail: "media".into(),
            })
            .collect()
    }

    pub fn go_to_definition(&self, name: &str) -> AuraliaResult<SourceLocation> {
        let short = name.rsplit("::").next().unwrap_or(name);
        let matches: Vec<_> = self
            .symbols
            .iter()
            .filter(|symbol| symbol.name == short)
            .collect();
        match matches.as_slice() {
            [symbol] => Ok(symbol.definition.clone()),
            [] => Err(AuraliaError::InvalidArgument(format!(
                "symbol not found: {name}"
            ))),
            _ => Err(AuraliaError::InvalidArgument(format!(
                "ambiguous unqualified symbol: {name}"
            ))),
        }
    }

    pub fn references(&self, name: &str) -> Vec<SourceLocation> {
        let short = name.rsplit("::").next().unwrap_or(name);
        let definitions: BTreeSet<_> = self
            .symbols
            .iter()
            .filter(|symbol| symbol.name == short)
            .map(|symbol| {
                (
                    symbol.definition.path.clone(),
                    symbol.definition.start,
                    symbol.definition.end,
                )
            })
            .collect();
        let mut output = Vec::new();
        for (path, source) in &self.files {
            let cst = LosslessCst::parse(source.clone());
            for token in cst.tokens() {
                if token.kind == TokenKind::Ident
                    && &source[token.range.clone()] == short
                    && !definitions.contains(&(path.clone(), token.range.start, token.range.end))
                {
                    output.push(SourceLocation {
                        path: path.clone(),
                        start: token.range.start,
                        end: token.range.end,
                    });
                }
            }
        }
        output
    }

    pub fn hover_property(&self, property: PropertyId) -> AuraliaResult<HoverInfo> {
        let descriptor = PropertyRegistry::core()
            .get(property)
            .ok_or_else(|| AuraliaError::InvalidArgument("unknown property".into()))?;
        Ok(HoverInfo {
            name: descriptor.name.clone(),
            value_type: descriptor.value_type.clone(),
            unit: descriptor.unit.clone(),
            static_default: descriptor.static_default.to_string(),
        })
    }

    pub fn rename_symbol_transaction(
        &self,
        old: &str,
        new: &str,
        author: impl Into<String>,
    ) -> AuraliaResult<SemanticTransaction> {
        self.go_to_definition(old)?;
        let mut touched_file_hashes = BTreeMap::new();
        let mut operations = Vec::new();
        for path in self
            .references(old)
            .into_iter()
            .map(|location| location.path)
            .chain(
                self.symbols
                    .iter()
                    .filter(|symbol| symbol.name == old)
                    .map(|symbol| symbol.definition.path.clone()),
            )
            .collect::<BTreeSet<_>>()
        {
            touched_file_hashes.insert(path.clone(), hex(&file_hash(&self.root.join(&path))?));
            operations.push(SemanticOperation::RenameSymbol {
                path,
                old: old.into(),
                new: new.into(),
            });
        }
        Ok(SemanticTransaction {
            base_revision: "lsp-rename".into(),
            touched_file_hashes,
            operations,
            author: author.into(),
            reason: format!("RenameSymbol {old} -> {new}"),
        })
    }

    pub fn authoring_id_code_actions(&self) -> Vec<LspCodeAction> {
        let mut counts = BTreeMap::new();
        for id in self.symbols.iter().filter_map(|symbol| symbol.id.as_ref()) {
            *counts.entry(id).or_insert(0_usize) += 1;
        }
        self.symbols
            .iter()
            .filter_map(|symbol| {
                let missing = symbol.id.is_none();
                let duplicate = symbol
                    .id
                    .as_ref()
                    .is_some_and(|id| counts.get(id).copied().unwrap_or(0) > 1);
                (missing || duplicate).then(|| {
                    let id = Uuid::now_v7();
                    let (start, end, text) = if let Some((start, end)) = symbol.id_range {
                        (start, end, format!("\"{id}\""))
                    } else {
                        (
                            symbol.insert_attribute_at,
                            symbol.insert_attribute_at,
                            format!("@id(\"{id}\")\n"),
                        )
                    };
                    LspCodeAction {
                        title: if missing {
                            format!("Add AuthoringId to {}", symbol.name)
                        } else {
                            format!("Repair duplicate AuthoringId on {}", symbol.name)
                        },
                        operation: SemanticOperation::ReplaceRange {
                            path: symbol.definition.path.clone(),
                            start,
                            end,
                            text,
                        },
                    }
                })
            })
            .collect()
    }
}

fn scan_symbols(path: &Path, source: &str, cst: &LosslessCst) -> Vec<Symbol> {
    const KINDS: &[&str] = &[
        "audio",
        "midi",
        "playable",
        "event",
        "parameter",
        "state",
        "switch",
        "switchdef",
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
    let tokens: Vec<_> = cst
        .tokens()
        .iter()
        .filter(|token| !matches!(token.kind, TokenKind::Whitespace | TokenKind::Comment))
        .collect();
    let mut output = Vec::new();
    for index in 0..tokens.len().saturating_sub(1) {
        let kind = &source[tokens[index].range.clone()];
        if !KINDS.contains(&kind) || tokens[index + 1].kind != TokenKind::Ident {
            continue;
        }
        let name_token = tokens[index + 1];
        let mut boundary = index;
        while boundary > 0
            && !matches!(&source[tokens[boundary - 1].range.clone()], ";" | "}" | "{")
        {
            boundary -= 1;
        }
        let attributes = &tokens[boundary..index];
        let id_token = attributes.windows(5).find_map(|window| {
            (&source[window[0].range.clone()] == "@"
                && &source[window[1].range.clone()] == "id"
                && &source[window[2].range.clone()] == "("
                && window[3].kind == TokenKind::String
                && &source[window[4].range.clone()] == ")")
                .then_some(window[3])
        });
        let id = id_token.map(|token| source[token.range.clone()].trim_matches('"').to_owned());
        let line_start = source[..tokens[index].range.start]
            .rfind('\n')
            .map_or(0, |offset| offset + 1);
        output.push(Symbol {
            name: source[name_token.range.clone()].into(),
            kind: kind.into(),
            definition: SourceLocation {
                path: path.to_path_buf(),
                start: name_token.range.start,
                end: name_token.range.end,
            },
            id,
            id_range: id_token.map(|token| (token.range.start, token.range.end)),
            insert_attribute_at: line_start,
        });
    }
    output
}

fn collect_media(root: &Path, roots: &[PathBuf]) -> AuraliaResult<Vec<String>> {
    fn visit(base: &Path, path: &Path, output: &mut Vec<String>) -> AuraliaResult<()> {
        if !path.exists() {
            return Ok(());
        }
        for entry in fs::read_dir(path)? {
            let path = entry?.path();
            if path.is_dir() {
                visit(base, &path, output)?;
            } else {
                output.push(
                    path.strip_prefix(base)
                        .unwrap_or(&path)
                        .to_string_lossy()
                        .replace('\\', "/"),
                );
            }
        }
        Ok(())
    }
    let mut output = Vec::new();
    for media_root in roots {
        visit(&root.join(media_root), &root.join(media_root), &mut output)?;
    }
    output.sort();
    output.dedup();
    Ok(output)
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

fn hex(bytes: &[u8]) -> String {
    bytes.iter().map(|byte| format!("{byte:02x}")).collect()
}

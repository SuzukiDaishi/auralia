use crate::{
    error::{AuraliaError, AuraliaResult},
    ids::{AuthoringId, ProjectNamespaceId, ResourceId},
};
use serde::{Deserialize, Serialize};
use std::{
    fs::File,
    io::{BufRead, BufReader, BufWriter, Write},
    path::{Path, PathBuf},
    str::FromStr,
};

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct SymbolRecord {
    pub resource_id: ResourceId,
    pub authoring_id: AuthoringId,
    pub source_path: PathBuf,
    pub byte_start: u64,
    pub byte_end: u64,
    pub symbol_name: String,
    pub display_name: String,
    pub workunit: String,
}
#[derive(Debug, Serialize, Deserialize)]
struct Header {
    schema: u32,
    project_namespace: String,
}
pub fn write_asym(
    path: &Path,
    namespace: ProjectNamespaceId,
    records: &mut [SymbolRecord],
) -> AuraliaResult<()> {
    records.sort_by_key(|r| r.resource_id);
    if records
        .windows(2)
        .any(|w| w[0].resource_id == w[1].resource_id)
    {
        return Err(AuraliaError::InvalidArgument(
            "duplicate symbol ResourceId".into(),
        ));
    }
    let mut w = BufWriter::new(File::create(path)?);
    serde_json::to_writer(
        &mut w,
        &Header {
            schema: 1,
            project_namespace: namespace.to_string(),
        },
    )?;
    w.write_all(b"\n")?;
    for record in records.iter() {
        serde_json::to_writer(&mut w, record)?;
        w.write_all(b"\n")?
    }
    w.flush()?;
    Ok(())
}
pub fn read_asym(path: &Path) -> AuraliaResult<(ProjectNamespaceId, Vec<SymbolRecord>)> {
    let mut lines = BufReader::new(File::open(path)?).lines();
    let header: Header = serde_json::from_str(
        &lines
            .next()
            .ok_or_else(|| AuraliaError::InvalidArgument("empty .asym".into()))??,
    )?;
    if header.schema != 1 {
        return Err(AuraliaError::UnsupportedFeature(header.schema));
    }
    let namespace = ProjectNamespaceId::from_str(&header.project_namespace)?.validate_v7()?;
    let mut records: Vec<SymbolRecord> = Vec::new();
    for line in lines {
        records.push(serde_json::from_str(&line?)?)
    }
    if records
        .windows(2)
        .any(|w| w[0].resource_id >= w[1].resource_id)
    {
        return Err(AuraliaError::InvalidArgument(
            ".asym records unsorted/duplicate".into(),
        ));
    }
    Ok((namespace, records))
}

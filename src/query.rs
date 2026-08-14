use crate::error::{AuraliaError, AuraliaResult};
use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum Comparison {
    Eq,
    Gt,
    Ge,
    Lt,
    Le,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub enum QueryValue {
    Text(String),
    Number(f64),
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct QueryTerm {
    pub negated: bool,
    pub field: Option<String>,
    pub comparison: Comparison,
    pub value: QueryValue,
}

const CORE_FIELDS: &[&str] = &[
    "name",
    "type",
    "path",
    "domain",
    "workunit",
    "category",
    "bus",
    "bank",
    "codec",
    "state",
    "voice",
    "cpu",
    "memory",
    "size",
    "property",
    "override",
    "inherited",
    "ref",
    "depends_on",
    "included_by",
    "plugin",
    "locale",
];

pub fn parse_query(input: &str) -> AuraliaResult<Vec<QueryTerm>> {
    input.split_whitespace().map(parse_term).collect()
}

fn parse_term(raw: &str) -> AuraliaResult<QueryTerm> {
    let (negated, raw) = raw.strip_prefix('-').map_or((false, raw), |v| (true, v));
    for (op, cmp) in [
        (">=", Comparison::Ge),
        ("<=", Comparison::Le),
        (">", Comparison::Gt),
        ("<", Comparison::Lt),
        ("=", Comparison::Eq),
        (":", Comparison::Eq),
    ] {
        if let Some((field, value)) = raw.split_once(op) {
            if !CORE_FIELDS.contains(&field) {
                return Err(AuraliaError::Source {
                    code: "AURQ001",
                    message: format!("unknown query field {field}"),
                });
            }
            if value.is_empty() {
                return Err(AuraliaError::Source {
                    code: "AURQ002",
                    message: "missing query value".into(),
                });
            }
            let value = if op == ":" {
                QueryValue::Text(value.to_owned())
            } else {
                QueryValue::Number(value.parse().map_err(|_| AuraliaError::Source {
                    code: "AURQ003",
                    message: format!("invalid number {value}"),
                })?)
            };
            return Ok(QueryTerm {
                negated,
                field: Some(field.to_owned()),
                comparison: cmp,
                value,
            });
        }
    }
    Ok(QueryTerm {
        negated,
        field: None,
        comparison: Comparison::Eq,
        value: QueryValue::Text(raw.to_owned()),
    })
}

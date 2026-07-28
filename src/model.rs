use std::collections::{BTreeMap, BTreeSet};
use std::net::Ipv4Addr;

use schemars::JsonSchema;
use serde::{Deserialize, Serialize};

use crate::AppError;

#[derive(Debug, Clone, Serialize, Deserialize, JsonSchema, PartialEq, Eq)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct ZoneFile {
    #[serde(rename = "$schema", skip_serializing_if = "Option::is_none")]
    pub schema: Option<String>,
    pub schema_version: u8,
    pub zone: String,
    pub records: Vec<Record>,
}

#[derive(
    Debug, Clone, Copy, Serialize, Deserialize, JsonSchema, PartialEq, Eq, PartialOrd, Ord,
)]
pub enum RecordType {
    A,
    MX,
    TXT,
    CNAME,
    NS,
}

#[derive(Debug, Clone, Serialize, Deserialize, JsonSchema, PartialEq, Eq, PartialOrd, Ord)]
#[serde(deny_unknown_fields)]
pub struct Record {
    pub name: String,
    #[serde(rename = "type")]
    pub record_type: RecordType,
    pub value: String,
    #[serde(default)]
    pub priority: Option<u16>,
}

impl Record {
    #[must_use]
    pub fn resolved_priority(&self) -> Option<u16> {
        self.priority.or(match self.record_type {
            RecordType::A | RecordType::TXT | RecordType::CNAME => Some(0),
            RecordType::MX | RecordType::NS => None,
        })
    }
}

impl ZoneFile {
    pub fn normalize_and_validate(mut self) -> Result<Self, AppError> {
        if self.schema_version != 1 {
            return Err(AppError::Validation(format!(
                "unsupported schemaVersion {}; expected 1",
                self.schema_version
            )));
        }
        self.zone = normalize_domain(&self.zone)?;
        if self.records.is_empty() {
            return Err(AppError::Validation("zone must contain records".into()));
        }
        let mut seen = BTreeSet::new();
        let mut modes: BTreeMap<String, BTreeSet<&'static str>> = BTreeMap::new();
        let mut counts: BTreeMap<(String, RecordType), usize> = BTreeMap::new();
        let mut apex_count = 0;

        for record in &mut self.records {
            record.name = normalize_owner(&record.name)?;
            if record.name == "@" {
                apex_count += 1;
                if matches!(record.record_type, RecordType::CNAME | RecordType::NS) {
                    return Err(AppError::Validation(
                        "CNAME and NS are only supported for subdomains".into(),
                    ));
                }
            }
            match record.record_type {
                RecordType::A => {
                    record.value.parse::<Ipv4Addr>().map_err(|_| {
                        AppError::Validation(format!("invalid IPv4 address: {}", record.value))
                    })?;
                }
                RecordType::MX | RecordType::CNAME | RecordType::NS => {
                    record.value = normalize_domain(&record.value)?;
                }
                RecordType::TXT => {
                    if record.value.is_empty() {
                        return Err(AppError::Validation("TXT value must not be empty".into()));
                    }
                }
            }
            let priority = record.resolved_priority().ok_or_else(|| {
                AppError::Validation(format!(
                    "priority is required for {:?} record {}",
                    record.record_type, record.name
                ))
            })?;
            record.priority = Some(priority);
            let mode = match record.record_type {
                RecordType::CNAME => "cname",
                RecordType::NS => "ns",
                _ => "regular",
            };
            modes.entry(record.name.clone()).or_default().insert(mode);
            *counts
                .entry((record.name.clone(), record.record_type))
                .or_default() += 1;
            if !seen.insert(record.clone()) {
                return Err(AppError::Validation(format!(
                    "duplicate record: {} {:?}",
                    record.name, record.record_type
                )));
            }
        }
        if apex_count == 0 {
            return Err(AppError::Validation(
                "zone apex (@) must contain at least one record".into(),
            ));
        }
        for (name, set) in modes {
            if set.len() > 1 {
                return Err(AppError::Validation(format!(
                    "record modes cannot be mixed for {name}"
                )));
            }
        }
        for ((name, kind), count) in counts {
            let limit = if kind == RecordType::CNAME { 1 } else { 10 };
            if count > limit {
                return Err(AppError::Validation(format!(
                    "too many {kind:?} records for {name}: {count} (limit {limit})"
                )));
            }
        }
        self.records.sort();
        Ok(self)
    }

    #[must_use]
    pub fn grouped(&self) -> BTreeMap<String, Vec<Record>> {
        let mut result: BTreeMap<String, Vec<Record>> = BTreeMap::new();
        for record in &self.records {
            result
                .entry(record.name.clone())
                .or_default()
                .push(record.clone());
        }
        result
    }
}

pub fn normalize_domain(input: &str) -> Result<String, AppError> {
    let value = input.trim().trim_end_matches('.').to_lowercase();
    if value.is_empty() || value.contains('*') {
        return Err(AppError::Validation(format!(
            "invalid domain name: {input}"
        )));
    }
    let ascii = idna::domain_to_ascii(&value)
        .map_err(|_| AppError::Validation(format!("invalid IDN domain: {input}")))?;
    if ascii.len() > 253 || !ascii.contains('.') {
        return Err(AppError::Validation(format!(
            "invalid domain name: {input}"
        )));
    }
    Ok(value)
}

fn normalize_owner(input: &str) -> Result<String, AppError> {
    let value = input.trim().trim_end_matches('.').to_lowercase();
    if value == "@" || value == "*" {
        return Ok(value);
    }
    if value.is_empty() || value.contains("..") || value.starts_with('.') || value.contains('@') {
        return Err(AppError::Validation(format!(
            "invalid relative owner name: {input}"
        )));
    }
    if value.contains('.') && !value.starts_with("*.") {
        // Nested relative names such as api.dev are valid.
    }
    let check = value.strip_prefix("*.").unwrap_or(&value);
    idna::domain_to_ascii(check)
        .map_err(|_| AppError::Validation(format!("invalid IDN owner: {input}")))?;
    Ok(value)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn validates_and_sorts_zone() {
        let zone = ZoneFile {
            schema: None,
            schema_version: 1,
            zone: "Example.COM.".into(),
            records: vec![
                Record {
                    name: "www".into(),
                    record_type: RecordType::CNAME,
                    value: "Example.COM.".into(),
                    priority: None,
                },
                Record {
                    name: "@".into(),
                    record_type: RecordType::A,
                    value: "192.0.2.1".into(),
                    priority: None,
                },
            ],
        }
        .normalize_and_validate()
        .unwrap();
        assert_eq!(zone.zone, "example.com");
        assert_eq!(zone.records[0].name, "@");
        assert_eq!(zone.records[0].priority, Some(0));
    }

    #[test]
    fn rejects_mixed_subdomain_modes() {
        let result = ZoneFile {
            schema: None,
            schema_version: 1,
            zone: "example.com".into(),
            records: vec![
                Record {
                    name: "@".into(),
                    record_type: RecordType::A,
                    value: "192.0.2.1".into(),
                    priority: None,
                },
                Record {
                    name: "www".into(),
                    record_type: RecordType::CNAME,
                    value: "example.com".into(),
                    priority: None,
                },
                Record {
                    name: "www".into(),
                    record_type: RecordType::TXT,
                    value: "x".into(),
                    priority: None,
                },
            ],
        }
        .normalize_and_validate();
        assert!(result.is_err());
    }
}

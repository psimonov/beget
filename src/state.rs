use std::collections::BTreeSet;
use std::fs;
use std::path::PathBuf;

use directories::ProjectDirs;
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};

use crate::AppError;

#[derive(Debug, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct ZoneState {
    pub schema_version: u8,
    pub managed_subdomains: BTreeSet<String>,
}

fn path(account: &str, zone: &str) -> Result<PathBuf, AppError> {
    let root = ProjectDirs::from("", "", "beget")
        .ok_or_else(|| AppError::Internal(anyhow::anyhow!("cannot determine state directory")))?
        .data_local_dir()
        .join("state");
    let account_hash = hex::encode(&Sha256::digest(account.as_bytes())[..8]);
    Ok(root.join(account_hash).join(format!("{zone}.json")))
}

pub fn load(account: &str, zone: &str) -> Result<ZoneState, AppError> {
    let path = path(account, zone)?;
    if !path.exists() {
        return Ok(ZoneState {
            schema_version: 1,
            managed_subdomains: BTreeSet::new(),
        });
    }
    let state: ZoneState =
        serde_json::from_slice(&fs::read(path).map_err(|e| AppError::Internal(e.into()))?)
            .map_err(|e| AppError::Internal(e.into()))?;
    if state.schema_version != 1 {
        return Err(AppError::Validation(
            "unsupported local state schema version".into(),
        ));
    }
    Ok(state)
}

pub fn save(account: &str, zone: &str, state: &ZoneState) -> Result<(), AppError> {
    let path = path(account, zone)?;
    if let Some(parent) = path.parent() {
        fs::create_dir_all(parent).map_err(|e| AppError::Internal(e.into()))?;
    }
    let temporary = path.with_extension("tmp");
    fs::write(
        &temporary,
        serde_json::to_vec_pretty(state).map_err(|e| AppError::Internal(e.into()))?,
    )
    .map_err(|e| AppError::Internal(e.into()))?;
    fs::rename(temporary, path).map_err(|e| AppError::Internal(e.into()))
}

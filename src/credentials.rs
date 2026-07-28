use std::env;
use std::fs;
use std::path::PathBuf;

use directories::ProjectDirs;
use secrecy::{ExposeSecret, SecretString};
use serde::{Deserialize, Serialize};

use crate::AppError;

const SERVICE: &str = "beget-cli";

#[derive(Clone)]
pub struct Credentials {
    pub login: String,
    pub password: SecretString,
}

#[derive(Serialize, Deserialize)]
struct Config {
    login: String,
}

fn config_path() -> Result<PathBuf, AppError> {
    ProjectDirs::from("", "", "beget")
        .map(|p| p.config_dir().join("config.json"))
        .ok_or_else(|| AppError::Credentials("cannot determine configuration directory".into()))
}

pub fn load() -> Result<Credentials, AppError> {
    if let (Ok(login), Ok(password)) = (env::var("BEGET_LOGIN"), env::var("BEGET_API_PASSWORD")) {
        return Ok(Credentials {
            login,
            password: SecretString::from(password),
        });
    }
    let config: Config = serde_json::from_slice(
        &fs::read(config_path()?)
            .map_err(|_| AppError::Credentials("run `beget auth login` first".into()))?,
    )
    .map_err(|e| AppError::Credentials(format!("invalid credential configuration: {e}")))?;
    let entry = keyring::Entry::new(SERVICE, &config.login)
        .map_err(|e| AppError::Credentials(e.to_string()))?;
    let password = entry
        .get_password()
        .map_err(|e| AppError::Credentials(format!("cannot read system keyring: {e}")))?;
    Ok(Credentials {
        login: config.login,
        password: SecretString::from(password),
    })
}

pub fn save(login: &str, password: &SecretString) -> Result<(), AppError> {
    let path = config_path()?;
    if let Some(parent) = path.parent() {
        fs::create_dir_all(parent)
            .map_err(|e| AppError::Credentials(format!("cannot create config directory: {e}")))?;
    }
    keyring::Entry::new(SERVICE, login)
        .and_then(|entry| entry.set_password(password.expose_secret()))
        .map_err(|e| AppError::Credentials(format!("cannot write system keyring: {e}")))?;
    fs::write(
        path,
        serde_json::to_vec_pretty(&Config {
            login: login.to_owned(),
        })
        .map_err(|e| AppError::Internal(e.into()))?,
    )
    .map_err(|e| AppError::Credentials(format!("cannot write config: {e}")))
}

pub fn remove() -> Result<(), AppError> {
    let path = config_path()?;
    if let Ok(bytes) = fs::read(&path)
        && let Ok(config) = serde_json::from_slice::<Config>(&bytes)
    {
        let _ =
            keyring::Entry::new(SERVICE, &config.login).and_then(|entry| entry.delete_credential());
    }
    if path.exists() {
        fs::remove_file(path)
            .map_err(|e| AppError::Credentials(format!("cannot remove config: {e}")))?;
    }
    Ok(())
}

use std::fs;
use std::path::PathBuf;

use ed25519_dalek::{Signature, Verifier, VerifyingKey};
use semver::Version;
use serde::Deserialize;
use sha2::{Digest, Sha256};

use crate::{AppError, USER_AGENT};

const REPOSITORY: &str = "psimonov/beget";
const PUBLIC_KEY_HEX: &str = "0eafdfa02a9ede24058af0294a2c1c2b2081b65e55f488ca156c3b0956ff8e67";

#[derive(Debug, Deserialize)]
struct Release {
    tag_name: String,
    draft: bool,
    prerelease: bool,
    assets: Vec<Asset>,
}

#[derive(Debug, Deserialize)]
struct Asset {
    name: String,
    browser_download_url: String,
}

#[derive(Debug, serde::Serialize)]
#[serde(rename_all = "camelCase")]
pub struct UpdateResult {
    pub current_version: String,
    pub latest_version: String,
    pub update_available: bool,
    pub installed: bool,
}

pub async fn update(check_only: bool) -> Result<UpdateResult, AppError> {
    let client = reqwest::Client::builder()
        .user_agent(USER_AGENT)
        .build()
        .map_err(|e| AppError::Internal(e.into()))?;
    let release: Release = client
        .get(format!(
            "https://api.github.com/repos/{REPOSITORY}/releases/latest"
        ))
        .send()
        .await
        .map_err(|_| AppError::Update("failed to query GitHub Releases".into()))?
        .error_for_status()
        .map_err(|_| AppError::Update("no stable GitHub release is available".into()))?
        .json()
        .await
        .map_err(|_| AppError::Update("invalid GitHub release response".into()))?;
    if release.draft || release.prerelease {
        return Err(AppError::Update(
            "latest GitHub release is not a stable release".into(),
        ));
    }
    let latest_text = release.tag_name.trim_start_matches('v');
    let latest = Version::parse(latest_text)
        .map_err(|_| AppError::Update("release tag is not a SemVer version".into()))?;
    let current =
        Version::parse(env!("CARGO_PKG_VERSION")).map_err(|e| AppError::Internal(e.into()))?;
    let available = latest > current;
    if check_only || !available {
        return Ok(UpdateResult {
            current_version: current.to_string(),
            latest_version: latest.to_string(),
            update_available: available,
            installed: false,
        });
    }

    let binary_name = platform_asset_name()?;
    let binary = download_asset(&client, &release.assets, &binary_name).await?;
    let checksums = download_asset(&client, &release.assets, "SHA256SUMS").await?;
    let signature = download_asset(&client, &release.assets, "SHA256SUMS.sig").await?;
    verify_signature(&checksums, &signature)?;
    verify_checksum(&checksums, &binary_name, &binary)?;
    install_binary(&binary)?;

    Ok(UpdateResult {
        current_version: current.to_string(),
        latest_version: latest.to_string(),
        update_available: true,
        installed: true,
    })
}

async fn download_asset(
    client: &reqwest::Client,
    assets: &[Asset],
    name: &str,
) -> Result<Vec<u8>, AppError> {
    let asset = assets
        .iter()
        .find(|asset| asset.name == name)
        .ok_or_else(|| AppError::Update(format!("release asset is missing: {name}")))?;
    client
        .get(&asset.browser_download_url)
        .send()
        .await
        .map_err(|_| AppError::Update(format!("failed to download {name}")))?
        .error_for_status()
        .map_err(|_| AppError::Update(format!("failed to download {name}")))?
        .bytes()
        .await
        .map(|bytes| bytes.to_vec())
        .map_err(|_| AppError::Update(format!("failed to read {name}")))
}

fn verify_signature(message: &[u8], signature: &[u8]) -> Result<(), AppError> {
    let key_bytes: [u8; 32] = hex::decode(PUBLIC_KEY_HEX)
        .map_err(|e| AppError::Internal(e.into()))?
        .try_into()
        .map_err(|_| AppError::Update("invalid embedded update key".into()))?;
    let key = VerifyingKey::from_bytes(&key_bytes)
        .map_err(|_| AppError::Update("invalid embedded update key".into()))?;
    let signature = Signature::from_slice(signature)
        .map_err(|_| AppError::Update("invalid release signature".into()))?;
    key.verify(message, &signature)
        .map_err(|_| AppError::Update("release signature verification failed".into()))
}

fn verify_checksum(manifest: &[u8], name: &str, binary: &[u8]) -> Result<(), AppError> {
    let text = std::str::from_utf8(manifest)
        .map_err(|_| AppError::Update("invalid checksum manifest".into()))?;
    let expected = text
        .lines()
        .filter_map(|line| line.split_once(char::is_whitespace))
        .find(|(_, file)| file.trim_start_matches('*').trim() == name)
        .map(|(hash, _)| hash)
        .ok_or_else(|| AppError::Update(format!("checksum is missing for {name}")))?;
    let actual = hex::encode(Sha256::digest(binary));
    if actual.eq_ignore_ascii_case(expected) {
        Ok(())
    } else {
        Err(AppError::Update("binary checksum mismatch".into()))
    }
}

fn platform_asset_name() -> Result<String, AppError> {
    let target = match (std::env::consts::OS, std::env::consts::ARCH) {
        ("windows", "x86_64") => "x86_64-pc-windows-msvc",
        ("linux", "x86_64") => "x86_64-unknown-linux-musl",
        ("linux", "aarch64") => "aarch64-unknown-linux-musl",
        ("macos", "x86_64") => "x86_64-apple-darwin",
        ("macos", "aarch64") => "aarch64-apple-darwin",
        (os, arch) => {
            return Err(AppError::Update(format!(
                "unsupported update platform: {os}/{arch}"
            )));
        }
    };
    Ok(format!(
        "beget-{target}{}",
        if cfg!(windows) { ".exe" } else { "" }
    ))
}

fn install_binary(binary: &[u8]) -> Result<(), AppError> {
    let current = std::env::current_exe()
        .map_err(|e| AppError::Update(format!("cannot locate current executable: {e}")))?;
    let directory = current
        .parent()
        .ok_or_else(|| AppError::Update("executable has no parent directory".into()))?;
    let temporary: PathBuf = directory.join(format!(".beget-update-{}", std::process::id()));
    fs::write(&temporary, binary)
        .map_err(|e| AppError::Update(format!("cannot stage update: {e}")))?;
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        fs::set_permissions(&temporary, fs::Permissions::from_mode(0o755))
            .map_err(|e| AppError::Update(format!("cannot make update executable: {e}")))?;
    }
    let backup = current.with_extension("old");
    if backup.exists() {
        fs::remove_file(&backup)
            .map_err(|e| AppError::Update(format!("cannot remove old backup: {e}")))?;
    }
    fs::rename(&current, &backup)
        .map_err(|e| AppError::Update(format!("cannot back up current executable: {e}")))?;
    if let Err(error) = fs::rename(&temporary, &current) {
        let _ = fs::rename(&backup, &current);
        return Err(AppError::Update(format!("cannot install update: {error}")));
    }
    let _ = fs::remove_file(backup);
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn verifies_checksum_manifest() {
        let binary = b"beget";
        let hash = hex::encode(Sha256::digest(binary));
        let manifest = format!("{hash}  beget-x86_64-pc-windows-msvc.exe\n");
        assert!(
            verify_checksum(
                manifest.as_bytes(),
                "beget-x86_64-pc-windows-msvc.exe",
                binary
            )
            .is_ok()
        );
    }
}

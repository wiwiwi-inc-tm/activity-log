use std::{
    fs,
    path::{Path, PathBuf},
};

use activity_log_core::update::asset_prefix;
use anyhow::{Context, Result, ensure};
use base64::{Engine as _, engine::general_purpose::STANDARD};
use clap::Parser;
use minisign_verify::{PublicKey, Signature};
use serde_json::Value;

/// The updater plugin's default platform keys and the installer each one names.
const PLATFORMS: [(&str, &str); 5] = [
    ("windows-x86_64-nsis", "-setup.exe"),
    ("darwin-aarch64-app", ".app.tar.gz"),
    ("linux-x86_64-appimage", ".AppImage"),
    ("linux-x86_64-deb", ".deb"),
    ("linux-x86_64-rpm", ".rpm"),
];

/// Verify the staged installers and the update manifest of a release against the updater key.
#[derive(Parser)]
struct Args {
    #[arg(long)]
    manifest: PathBuf,
    #[arg(long)]
    dir: PathBuf,
    /// The updater public key as Tauri writes it (base64 of the minisign key file).
    #[arg(long)]
    pubkey: String,
}

fn main() -> Result<()> {
    let args = Args::parse();
    let manifest: Value = serde_json::from_slice(
        &fs::read(&args.manifest).with_context(|| format!("Read {}", args.manifest.display()))?,
    )
    .context("Invalid update manifest")?;
    check(&manifest, &args.dir, &args.pubkey)
}

fn check(manifest: &Value, directory: &Path, pubkey: &str) -> Result<()> {
    let public_key = PublicKey::decode(&tauri_text(pubkey).context("Decode the public key")?)
        .context("Invalid public key")?;
    let version = manifest["version"].as_str().context("Missing version")?;
    let prefix = asset_prefix(version);
    let platforms = manifest["platforms"]
        .as_object()
        .context("Missing platforms")?;
    ensure!(
        platforms.len() == PLATFORMS.len(),
        "Expected exactly the platforms {:?}, found {:?}",
        PLATFORMS.map(|(target, _)| target),
        platforms.keys().collect::<Vec<_>>()
    );
    for (target, suffix) in PLATFORMS {
        let entry = platforms
            .get(target)
            .with_context(|| format!("Missing platform {target}"))?;
        let name = entry["url"]
            .as_str()
            .and_then(|url| url.strip_prefix(&prefix))
            .with_context(|| format!("{target} does not name an asset of v{version}"))?;
        ensure!(
            name.len() > suffix.len()
                && name.ends_with(suffix)
                && name
                    .bytes()
                    .all(|byte| byte.is_ascii_alphanumeric() || b"._-".contains(&byte)),
            "{target} names {name}, not its own installer (*{suffix})"
        );
        let bytes = fs::read(directory.join(name)).with_context(|| format!("Read {name}"))?;
        let signature = entry["signature"]
            .as_str()
            .with_context(|| format!("{target} has no signature"))?;
        let signature = Signature::decode(
            &tauri_text(signature).with_context(|| format!("Decode the {target} signature"))?,
        )
        .with_context(|| format!("Invalid {target} signature"))?;
        public_key
            .verify(&bytes, &signature, true)
            .with_context(|| format!("Verify the {target} signature over {name}"))?;
        let signed = signature
            .trusted_comment()
            .split('\t')
            .find_map(|field| field.strip_prefix("version:"))
            .with_context(|| format!("The {target} signature names no version"))?;
        ensure!(
            signed == version,
            "{target} is signed for version {signed}, the manifest announces {version}"
        );
        println!("Verified {target} {name} ({version})");
    }
    Ok(())
}

/// Tauri wraps minisign's key and signature files in base64.
fn tauri_text(encoded: &str) -> Result<String> {
    Ok(String::from_utf8(STANDARD.decode(encoded)?)?)
}

#[cfg(test)]
mod tests;

use std::{
    collections::HashSet,
    fs,
    path::{Path, PathBuf},
};

use activity_log_core::update::{Bundle, Manifest, asset_prefix, key_id, signature, target};
use anyhow::{Context, Result, anyhow, ensure};
use clap::Parser;

const PLATFORMS: [(&str, &str, Bundle, &str); 5] = [
    ("windows", "x86_64", Bundle::Nsis, "-setup.exe"),
    ("darwin", "aarch64", Bundle::App, ".app.tar.gz"),
    ("linux", "x86_64", Bundle::AppImage, ".AppImage"),
    ("linux", "x86_64", Bundle::Deb, ".deb"),
    ("linux", "x86_64", Bundle::Rpm, ".rpm"),
];

/// Verify the staged installers and keyed update manifest for a release.
#[derive(Parser)]
struct Args {
    #[arg(long)]
    manifest: PathBuf,
    #[arg(long)]
    dir: PathBuf,
    #[arg(long, required = true)]
    trusted_key: Vec<String>,
}

fn main() -> Result<()> {
    let args = Args::parse();
    let manifest = Manifest::parse(&fs::read(&args.manifest)?)
        .map_err(|error| anyhow!("Invalid update manifest: {error:?}"))?;
    check(&manifest, &args.dir, &args.trusted_key)
}

fn check(manifest: &Manifest, directory: &Path, keys: &[String]) -> Result<()> {
    let prefix = asset_prefix(&manifest.version);
    let platforms = manifest.raw["platforms"]
        .as_object()
        .context("Missing platforms")?;
    // Reuse the staged bytes across signatures during a key rotation.
    let mut ids = HashSet::new();
    let keys = keys
        .iter()
        .map(|key| {
            let kid = key_id(key)?;
            ensure!(
                ids.insert(kid.to_string()),
                "Duplicate updater key ID {kid}"
            );
            Ok((kid, key))
        })
        .collect::<Result<Vec<_>>>()?;
    for (os, arch, bundle, suffix) in PLATFORMS {
        let mut asset = None;
        for (kid, key) in &keys {
            let target = target(os, arch, bundle, *kid);
            manifest
                .require_target(&target)
                .map_err(|error| anyhow!("Invalid {target} entry: {error:?}"))?;
            let entry = &platforms[&target];
            let name = entry["url"]
                .as_str()
                .and_then(|url| url.strip_prefix(&prefix))
                .context("Invalid asset prefix")?;
            ensure!(
                name.ends_with(suffix)
                    && name
                        .bytes()
                        .all(|byte| byte.is_ascii_alphanumeric() || b"._-".contains(&byte)),
                "Invalid staged asset name: {name}"
            );
            let (staged_name, bytes) = match &asset {
                Some(asset) => asset,
                None => asset.insert((
                    name,
                    fs::read(directory.join(name)).with_context(|| format!("Read {name}"))?,
                )),
            };
            ensure!(
                *staged_name == name,
                "Keys reference different assets for {target}"
            );
            let signature = entry["signature"].as_str().context("Missing signature")?;
            let signed = signature::check(bytes, signature, key)
                .with_context(|| format!("Verify {target} signature"))?;
            ensure!(
                signed.version() == &manifest.version,
                "{target} signed version {} differs from manifest version {}",
                signed.version(),
                manifest.version
            );
            println!("Verified {target} {name} ({})", manifest.version);
        }
    }
    ensure!(
        platforms.len() == keys.len() * PLATFORMS.len(),
        "Unexpected platform entries"
    );
    Ok(())
}

#[cfg(test)]
mod tests;

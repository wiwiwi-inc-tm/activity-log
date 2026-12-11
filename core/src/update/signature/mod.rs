//! Verification for the release checker. Desktop installation verifies through Tauri.

use std::{fmt, string::FromUtf8Error};

use base64::{DecodeError, Engine as _, engine::general_purpose::STANDARD};
use minisign_verify::{PublicKey, Signature};
use semver::Version;

use super::KeyId;

#[cfg(test)]
mod tests;

#[derive(Debug)]
pub enum SignatureError {
    Base64(DecodeError),
    Utf8(FromUtf8Error),
    Minisign(minisign_verify::Error),
    MissingVersion,
    InvalidVersion(semver::Error),
}

impl fmt::Display for SignatureError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Base64(err) => write!(f, "Invalid Tauri base64: {err}"),
            Self::Utf8(err) => write!(f, "Invalid Tauri UTF-8: {err}"),
            Self::Minisign(err) => write!(f, "{err}"),
            Self::MissingVersion => f.write_str("The signature has no signed version"),
            Self::InvalidVersion(err) => write!(f, "Invalid signed version: {err}"),
        }
    }
}

impl std::error::Error for SignatureError {
    fn source(&self) -> Option<&(dyn std::error::Error + 'static)> {
        match self {
            Self::Base64(err) => Some(err),
            Self::Utf8(err) => Some(err),
            Self::Minisign(err) => Some(err),
            Self::MissingVersion => None,
            Self::InvalidVersion(err) => Some(err),
        }
    }
}

/// The key number is little-endian in the minisign key, independent of its untrusted comment.
pub fn key_id(pubkey_b64: &str) -> Result<KeyId, SignatureError> {
    let public_key = unwrap_tauri(pubkey_b64)?;
    let line = public_key.lines().nth(1).ok_or_else(invalid_key)?;
    PublicKey::from_base64(line).map_err(SignatureError::Minisign)?;
    let bytes = STANDARD.decode(line).map_err(SignatureError::Base64)?;
    let keynum = bytes[2..10]
        .try_into()
        .expect("minisign validated the key length");
    Ok(KeyId(u64::from_le_bytes(keynum)))
}

fn invalid_key() -> SignatureError {
    SignatureError::Minisign(minisign_verify::Error::InvalidEncoding)
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SignedVersion(Version);

impl SignedVersion {
    pub fn version(&self) -> &Version {
        &self.0
    }
}

/// Returns the version covered by the signature. The release checker compares it with its tag.
pub fn check(
    bytes: &[u8],
    sig_b64: &str,
    pubkey_b64: &str,
) -> Result<SignedVersion, SignatureError> {
    let public_key =
        PublicKey::decode(&unwrap_tauri(pubkey_b64)?).map_err(SignatureError::Minisign)?;
    let signature = Signature::decode(&unwrap_tauri(sig_b64)?).map_err(SignatureError::Minisign)?;
    public_key
        .verify(bytes, &signature, true)
        .map_err(SignatureError::Minisign)?;

    let version = signature
        .trusted_comment()
        .split('\t')
        .find_map(|field| field.strip_prefix("version:"))
        .ok_or(SignatureError::MissingVersion)?;
    Version::parse(version.trim_start_matches('v'))
        .map(SignedVersion)
        .map_err(SignatureError::InvalidVersion)
}

fn unwrap_tauri(encoded: &str) -> Result<String, SignatureError> {
    let bytes = STANDARD.decode(encoded).map_err(SignatureError::Base64)?;
    String::from_utf8(bytes).map_err(SignatureError::Utf8)
}

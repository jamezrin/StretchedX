//! The signed file that says which version is the newest.

use std::collections::BTreeMap;

use base64::{Engine as _, engine::general_purpose::STANDARD};
use ed25519_dalek::{Signature, VerifyingKey};
use serde::Deserialize;

use crate::error::AppError;

/// The signature is for the text as it is, so that is kept as text.
#[derive(Deserialize)]
struct Signed {
    payload: String,
    signature: String,
}

#[derive(Deserialize)]
struct Payload {
    version: String,
    /// The release's page.
    page: String,
    #[serde(default)]
    notes: Notes,
    /// The programs by platform.
    programs: BTreeMap<String, Program>,
}

#[derive(Clone, Debug, Default, Deserialize, PartialEq, Eq)]
pub struct Notes {
    #[serde(default)]
    pub description: Option<String>,
    #[serde(default)]
    pub changes: Vec<Change>,
}

#[derive(Clone, Debug, Deserialize, PartialEq, Eq)]
pub struct Change {
    pub kind: ChangeKind,
    pub text: String,
}

#[derive(Clone, Copy, Debug, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "lowercase")]
pub enum ChangeKind {
    New,
    Improved,
    Fixed,
}

#[derive(Clone, Debug, Deserialize, PartialEq, Eq)]
pub struct Program {
    pub url: String,
    pub size: u64,
    /// In hexadecimal.
    pub sha256: String,
}

/// A version that can take the place of this one.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Release {
    pub version: String,
    pub page: String,
    pub notes: Notes,
    pub program: Program,
}

/// Reads the newest release, if it is newer than `current`. An older one is never an update, so an
/// old file with a good signature cannot bring back an old version.
pub fn read(
    file: &[u8],
    key: &str,
    platform: &str,
    current: &str,
) -> Result<Option<Release>, AppError> {
    let signed: Signed = serde_json::from_slice(file).map_err(unreadable)?;
    if !is_signed(&signed, key) {
        return Err(AppError::validation(
            "update_not_signed",
            "The list of releases does not have the project's signature.",
        ));
    }
    let mut payload: Payload = serde_json::from_str(&signed.payload).map_err(unreadable)?;
    let (Some(offered), Some(current)) = (numbers(&payload.version), numbers(current)) else {
        return Err(unreadable("a version is not made of three numbers"));
    };
    if offered <= current {
        return Ok(None);
    }
    let Some(program) = payload.programs.remove(platform) else {
        return Err(unreadable("there is no program for this computer"));
    };
    Ok(Some(Release {
        version: payload.version,
        page: payload.page,
        notes: payload.notes,
        program,
    }))
}

fn is_signed(signed: &Signed, key: &str) -> bool {
    let decode = |text: &str| STANDARD.decode(text).ok();
    let key = decode(key)
        .and_then(|key| <[u8; 32]>::try_from(key).ok())
        .and_then(|key| VerifyingKey::from_bytes(&key).ok());
    let signature = decode(&signed.signature).and_then(|bytes| Signature::from_slice(&bytes).ok());
    key.zip(signature).is_some_and(|(key, signature)| {
        key.verify_strict(signed.payload.as_bytes(), &signature)
            .is_ok()
    })
}

fn numbers(version: &str) -> Option<[u64; 3]> {
    let numbers: Option<Vec<u64>> = version.split('.').map(|part| part.parse().ok()).collect();
    numbers?.try_into().ok()
}

fn unreadable(problem: impl std::fmt::Display) -> AppError {
    AppError::validation(
        "update_unreadable",
        format!("The list of releases cannot be read: {problem}"),
    )
}

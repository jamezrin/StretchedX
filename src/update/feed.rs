//! The signed file that says which version is the newest.

use std::{cmp::Ordering, collections::BTreeMap};

use base64::{Engine as _, engine::general_purpose::STANDARD};
use ed25519_dalek::{Signature, VerifyingKey};
use serde::Deserialize;

use crate::error::AppError;

/// What the pre-release's signed file is called.
const PRERELEASE_FILE: &str = "prerelease.json";

/// The signature is for the text as it is, so that is kept as text.
#[derive(Deserialize)]
struct Signed {
    payload: String,
    signature: String,
}

#[derive(Deserialize)]
struct Payload {
    version: String,
    /// Tells apart what was built as the same version. Releases before 1.3.0 have none.
    #[serde(default)]
    build: Option<u64>,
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
    /// It can still be replaced by another build of the same version.
    pub prerelease: bool,
}

/// What a file is compared with.
#[derive(Clone, Copy)]
pub(super) struct Running {
    pub version: &'static str,
    pub build: Option<u64>,
}

/// Reads what a file offers, if it should take the place of `running`. An older version is never an
/// update, so an old file with a good signature cannot bring back an old version.
pub(super) fn read(
    file: &[u8],
    key: &str,
    platform: &str,
    running: Running,
    prerelease: bool,
) -> Result<Option<Release>, AppError> {
    let signed: Signed = serde_json::from_slice(file).map_err(unreadable)?;
    if !is_signed(&signed, key) {
        return Err(AppError::validation(
            "update_not_signed",
            "The list of releases does not have the project's signature.",
        ));
    }
    let mut payload: Payload = serde_json::from_str(&signed.payload).map_err(unreadable)?;
    let (Some(offered), Some(current)) = (numbers(&payload.version), numbers(running.version))
    else {
        return Err(unreadable("a version is not made of three numbers"));
    };
    let wanted = match offered.cmp(&current) {
        Ordering::Greater => true,
        Ordering::Less => false,
        // A pre-release has the version it is going to be released as, so the build decides. The
        // release itself takes the place of every other build. A program someone built has no number
        // and stays.
        Ordering::Equal => match (payload.build, running.build) {
            (Some(offered), Some(current)) if prerelease => offered > current,
            (Some(offered), Some(current)) => offered != current,
            _ => false,
        },
    };
    if !wanted {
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
        prerelease,
    }))
}

/// The higher version of the two. A release goes before a pre-release of the same version.
pub(super) fn newest(released: Option<Release>, prerelease: Option<Release>) -> Option<Release> {
    match (released, prerelease) {
        (Some(released), Some(prerelease)) => {
            let higher = numbers(&prerelease.version) > numbers(&released.version);
            Some(if higher { prerelease } else { released })
        }
        (released, prerelease) => released.or(prerelease),
    }
}

/// A release as GitHub lists it. The list is not signed, so it only tells where to look.
#[derive(Deserialize)]
struct Listed {
    tag_name: String,
    prerelease: bool,
    assets: Vec<Asset>,
}

#[derive(Deserialize)]
struct Asset {
    name: String,
    browser_download_url: String,
}

/// Where the signed file of the highest pre-release is.
pub(super) fn find_prerelease(list: &[u8]) -> Result<Option<String>, AppError> {
    let listed: Vec<Listed> = serde_json::from_slice(list).map_err(unreadable)?;
    let candidates = listed
        .into_iter()
        .filter(|release| release.prerelease)
        .filter_map(|release| {
            let version = numbers(release.tag_name.strip_prefix('v')?)?;
            let mut assets = release.assets.into_iter();
            let file = assets.find(|asset| asset.name == PRERELEASE_FILE)?;
            Some((version, file.browser_download_url))
        });
    Ok(candidates
        .max_by_key(|(version, _)| *version)
        .map(|(_, file)| file))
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

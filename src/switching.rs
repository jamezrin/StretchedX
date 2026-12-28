//! Switching the screen for a game in a way that can always be undone.

use crate::{
    backend::DisplayBackend,
    domain::{DisplaySnapshot, GameProfile},
    error::AppError,
    storage::RecoveryJournal,
};

/// A switch failed, and so did putting the desktop back.
pub const DESKTOP_NOT_BACK: &str = "apply_and_rollback_failed";

/// Why the screen was not switched, and what became of the desktop.
#[derive(Clone, Debug, PartialEq)]
pub enum NotSwitched {
    /// Everything is as it was.
    Unchanged(AppError),
    /// The desktop is back, but the recovery file could not follow.
    FileBehind(AppError),
    /// The desktop could not be put back. `saved` describes it, and the recovery file still has it.
    StillChanged { saved: String, error: AppError },
}

/// Switches the screen for `profile` and returns what puts it back.
///
/// Until this ends, the recovery file has what undoes this switch and the ones `beneath` it, which
/// are still on. After a switch that failed it has the ones beneath only.
pub async fn switch(
    backend: &dyn DisplayBackend,
    journal: &RecoveryJournal,
    profile: &GameProfile,
    beneath: &[&DisplaySnapshot],
) -> Result<DisplaySnapshot, NotSwitched> {
    let before = prepare(backend, journal, profile, beneath)
        .await
        .map_err(NotSwitched::Unchanged)?;
    let Err(apply_error) = backend.apply(profile, &before).await else {
        return Ok(before);
    };

    if let Err(restore_error) = backend.restore(&before).await {
        let code = if crate::backend::choice::deferred(&restore_error).is_some() {
            restore_error.code()
        } else {
            DESKTOP_NOT_BACK
        };
        let error = AppError::backend(
            code,
            format!(
                "Applying the profile failed ({apply_error}); restoring the captured display state also failed ({restore_error})."
            ),
            restore_error.platform_code.or(apply_error.platform_code),
        );
        let saved = before.summary;
        return Err(NotSwitched::StillChanged { saved, error });
    }
    let updated = match undoing_all(beneath.iter().copied()) {
        Some(beneath) => journal.write(&beneath),
        None => journal.clear(),
    };
    Err(match updated {
        Ok(()) => NotSwitched::Unchanged(apply_error),
        Err(error) => NotSwitched::FileBehind(AppError::recovery(
            "rollback_recovery_update_failed",
            format!(
                "The display state was rolled back after an apply failure ({apply_error}), but durable recovery state could not be updated: {error}"
            ),
        )),
    })
}

/// Everything that has to be safe before the screen may change.
async fn prepare(
    backend: &dyn DisplayBackend,
    journal: &RecoveryJournal,
    profile: &GameProfile,
    beneath: &[&DisplaySnapshot],
) -> Result<DisplaySnapshot, AppError> {
    profile.validate(&backend.capabilities().await?)?;
    let before = backend.snapshot(profile).await?;
    if before.backend_id == crate::backend::choice::PERSISTENT_ID
        && let Some(previous) = beneath.last()
        && previous.payload.get("expected") != before.payload.get("original")
    {
        return Err(AppError::validation(
            "desktop_repaired",
            "The monitor settings changed during the game.",
        ));
    }
    if let Some(all) = undoing_all(beneath.iter().copied().chain([&before])) {
        journal.write(&all)?;
    }
    Ok(before)
}

/// The desktop before the first change, including driver and HDR settings touched by later games.
pub fn undoing_all<'a>(
    mut snapshots: impl Iterator<Item = &'a DisplaySnapshot>,
) -> Option<DisplaySnapshot> {
    let mut baseline = snapshots.next()?.clone();
    let mut intermediate = Vec::new();
    for later in snapshots {
        if baseline.backend_id == crate::backend::choice::PERSISTENT_ID {
            // Either side of a nested apply or pop can be on screen after a crash.
            intermediate.push(baseline.payload["expected"].take());
            baseline.payload["expected"] = later.payload["expected"].clone();
        }
        baseline.also_undo_driver_scaling_of(later);
        baseline.also_undo_driver_vibrance_of(later);
        baseline.also_undo_hdr_of(later);
        baseline.also_undo_vrr_of(later);
        baseline.also_undo_sizes_of(later);
    }
    if !intermediate.is_empty() {
        baseline.payload["intermediate"] = serde_json::Value::Array(intermediate);
    }
    Some(baseline)
}

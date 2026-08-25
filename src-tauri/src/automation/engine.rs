use std::collections::{BTreeMap, BTreeSet};

use chrono::Utc;
use serde::Serialize;
use uuid::Uuid;

use crate::{
    backend::DisplayBackend,
    domain::{ActiveProfileLayer, ActiveProfileStatus, GameProfile},
    error::AppError,
    process::{ExecutableCaseSensitivity, ProcessSnapshot},
    storage::RecoveryJournal,
};

#[derive(Clone, Debug, PartialEq, Serialize)]
#[serde(tag = "type", rename_all = "snake_case")]
pub enum AutomationEvent {
    Applied {
        profile_id: Uuid,
        process_ids: BTreeSet<u32>,
    },
    Restored {
        profile_id: Uuid,
    },
    ApplyFailed {
        profile_id: Uuid,
        error: AppError,
    },
    Critical {
        profile_id: Option<Uuid>,
        error: AppError,
    },
}

pub struct AutomationEngine<B> {
    backend: B,
    journal: RecoveryJournal,
    profiles: Vec<GameProfile>,
    case_sensitivity: ExecutableCaseSensitivity,
    layers: Vec<ActiveProfileLayer>,
    previous_matches: BTreeMap<Uuid, BTreeSet<u32>>,
    paused: bool,
}

impl<B: DisplayBackend> AutomationEngine<B> {
    pub fn new(backend: B, journal: RecoveryJournal, profiles: Vec<GameProfile>) -> Self {
        Self::with_case_sensitivity(
            backend,
            journal,
            profiles,
            ExecutableCaseSensitivity::platform_default(),
        )
    }

    pub fn with_case_sensitivity(
        backend: B,
        journal: RecoveryJournal,
        profiles: Vec<GameProfile>,
        case_sensitivity: ExecutableCaseSensitivity,
    ) -> Self {
        Self {
            backend,
            journal,
            profiles,
            case_sensitivity,
            layers: Vec::new(),
            previous_matches: BTreeMap::new(),
            paused: false,
        }
    }

    pub fn is_paused(&self) -> bool {
        self.paused
    }

    pub fn active_layers(&self) -> &[ActiveProfileLayer] {
        &self.layers
    }

    pub async fn reconcile(&mut self, snapshot: ProcessSnapshot) -> Vec<AutomationEvent> {
        if self.paused {
            return Vec::new();
        }

        let matches = self.profile_matches(&snapshot);
        self.update_active_processes(&matches);

        let activation_ids: Vec<Uuid> = self
            .profiles
            .iter()
            .filter(|profile| profile.enabled && profile.automation_rules.apply_on_process_start)
            .filter(|profile| !self.is_active(profile.id))
            .filter(|profile| {
                matches
                    .get(&profile.id)
                    .is_some_and(|pids| !pids.is_empty())
            })
            .filter(|profile| {
                self.previous_matches
                    .get(&profile.id)
                    .is_none_or(BTreeSet::is_empty)
            })
            .map(|profile| profile.id)
            .collect();

        self.previous_matches = matches.clone();

        let mut events = Vec::new();
        for profile_id in activation_ids {
            let Some(profile) = self
                .profiles
                .iter()
                .find(|profile| profile.id == profile_id)
                .cloned()
            else {
                continue;
            };
            let process_ids = matches.get(&profile_id).cloned().unwrap_or_default();
            if let Some(event) = self.activate(profile, process_ids).await {
                let is_critical = matches!(event, AutomationEvent::Critical { .. });
                events.push(event);
                if is_critical {
                    return events;
                }
            }
        }

        while self.top_layer_is_ready_to_restore() {
            let event = self.restore_top_layer().await;
            let is_critical = matches!(event, AutomationEvent::Critical { .. });
            events.push(event);
            if is_critical {
                break;
            }
        }

        events
    }

    fn profile_matches(&self, snapshot: &ProcessSnapshot) -> BTreeMap<Uuid, BTreeSet<u32>> {
        self.profiles
            .iter()
            .map(|profile| {
                let process_ids = snapshot.matching_process_ids(
                    profile
                        .game
                        .executable_matchers
                        .iter()
                        .map(|matcher| &matcher.executable_name),
                    self.case_sensitivity,
                );
                (profile.id, process_ids)
            })
            .collect()
    }

    fn update_active_processes(&mut self, matches: &BTreeMap<Uuid, BTreeSet<u32>>) {
        for layer in &mut self.layers {
            layer.matching_process_ids =
                matches.get(&layer.profile_id).cloned().unwrap_or_default();
        }
    }

    fn is_active(&self, profile_id: Uuid) -> bool {
        self.layers
            .iter()
            .any(|layer| layer.profile_id == profile_id)
    }

    async fn activate(
        &mut self,
        profile: GameProfile,
        process_ids: BTreeSet<u32>,
    ) -> Option<AutomationEvent> {
        let capabilities = match self.backend.capabilities().await {
            Ok(capabilities) => capabilities,
            Err(error) => {
                return Some(AutomationEvent::ApplyFailed {
                    profile_id: profile.id,
                    error,
                });
            }
        };

        if let Err(error) = profile.validate(&capabilities) {
            return Some(AutomationEvent::ApplyFailed {
                profile_id: profile.id,
                error,
            });
        }

        let prior_snapshot = match self.backend.snapshot().await {
            Ok(snapshot) => snapshot,
            Err(error) => {
                return Some(AutomationEvent::ApplyFailed {
                    profile_id: profile.id,
                    error,
                });
            }
        };

        if let Err(error) = self.journal.write(&prior_snapshot) {
            return Some(AutomationEvent::ApplyFailed {
                profile_id: profile.id,
                error,
            });
        }

        if let Err(apply_error) = self.backend.apply(&profile).await {
            return Some(
                self.rollback_failed_apply(profile.id, &prior_snapshot, apply_error)
                    .await,
            );
        }

        self.layers.push(ActiveProfileLayer {
            profile_id: profile.id,
            matching_process_ids: process_ids.clone(),
            prior_snapshot,
            applied_at: Utc::now(),
            status: ActiveProfileStatus::Active,
        });

        Some(AutomationEvent::Applied {
            profile_id: profile.id,
            process_ids,
        })
    }

    async fn rollback_failed_apply(
        &mut self,
        profile_id: Uuid,
        prior_snapshot: &crate::domain::DisplaySnapshot,
        apply_error: AppError,
    ) -> AutomationEvent {
        if let Err(restore_error) = self.backend.restore(prior_snapshot).await {
            self.paused = true;
            return AutomationEvent::Critical {
                profile_id: Some(profile_id),
                error: AppError::backend(
                    "apply_and_rollback_failed",
                    format!(
                        "Applying the profile failed ({apply_error}); restoring the captured display state also failed ({restore_error})."
                    ),
                    restore_error.platform_code.or(apply_error.platform_code),
                ),
            };
        }

        if let Err(clear_error) = self.journal.clear() {
            self.paused = true;
            return AutomationEvent::Critical {
                profile_id: Some(profile_id),
                error: AppError::recovery(
                    "rollback_journal_clear_failed",
                    format!(
                        "The display state was rolled back after an apply failure, but the recovery journal could not be cleared: {clear_error}"
                    ),
                ),
            };
        }

        AutomationEvent::ApplyFailed {
            profile_id,
            error: apply_error,
        }
    }

    fn top_layer_is_ready_to_restore(&self) -> bool {
        let Some(layer) = self.layers.last() else {
            return false;
        };
        if !layer.matching_process_ids.is_empty() {
            return false;
        }

        self.profiles
            .iter()
            .find(|profile| profile.id == layer.profile_id)
            .is_some_and(|profile| profile.automation_rules.restore_on_final_process_exit)
    }

    async fn restore_top_layer(&mut self) -> AutomationEvent {
        let top_index = self.layers.len() - 1;
        self.layers[top_index].status = ActiveProfileStatus::Restoring;
        let profile_id = self.layers[top_index].profile_id;
        let target = self.layers[top_index].prior_snapshot.clone();

        // Once the top layer is removed, recovery must unwind every remaining
        // physical layer, so persist the bottom layer's desktop snapshot first.
        if self.layers.len() > 1 {
            let base_snapshot = &self.layers[0].prior_snapshot;
            if let Err(error) = self.journal.write(base_snapshot) {
                self.layers[top_index].status = ActiveProfileStatus::RestorationFailed;
                self.paused = true;
                return AutomationEvent::Critical {
                    profile_id: Some(profile_id),
                    error,
                };
            }
        }

        if let Err(error) = self.backend.restore(&target).await {
            self.layers[top_index].status = ActiveProfileStatus::RestorationFailed;
            self.paused = true;
            return AutomationEvent::Critical {
                profile_id: Some(profile_id),
                error,
            };
        }

        self.layers.pop();
        if self.layers.is_empty()
            && let Err(error) = self.journal.clear()
        {
            self.paused = true;
            return AutomationEvent::Critical {
                profile_id: Some(profile_id),
                error,
            };
        }

        AutomationEvent::Restored { profile_id }
    }
}

use std::{
    collections::{BTreeMap, BTreeSet},
    time::Duration,
};

use chrono::{DateTime, Utc};
use tokio::time::Instant;
use uuid::Uuid;

use crate::{
    backend::DisplayBackend,
    domain::{ActiveProfileLayer, ActiveProfileStatus, DisplaySnapshot, GameProfile},
    error::AppError,
    launch::LaunchToken,
    process::{ExecutableCaseSensitivity, InFront, ProcessSnapshot},
    storage::RecoveryJournal,
    switching::{NotSwitched, switch, undoing_all},
};

/// How long another window has to stay in front before the screen follows, for a game that waits.
pub const WINDOW_WAIT: Duration = Duration::from_secs(3);

#[derive(Clone, Debug, PartialEq)]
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

impl AutomationEvent {
    pub fn profile_id(&self) -> Option<Uuid> {
        match self {
            Self::Applied { profile_id, .. }
            | Self::Restored { profile_id }
            | Self::ApplyFailed { profile_id, .. } => Some(*profile_id),
            Self::Critical { profile_id, .. } => *profile_id,
        }
    }
}

pub trait AutomationClock: Send + Sync {
    fn now(&self) -> DateTime<Utc>;
}

pub struct SystemClock;

impl AutomationClock for SystemClock {
    fn now(&self) -> DateTime<Utc> {
        Utc::now()
    }
}

pub(crate) struct PendingLaunch {
    pub id: Uuid,
    pub token: LaunchToken,
    needs_focus: bool,
}

pub struct AutomationEngine<B> {
    backend: B,
    journal: RecoveryJournal,
    profiles: Vec<GameProfile>,
    case_sensitivity: ExecutableCaseSensitivity,
    layers: Vec<ActiveProfileLayer>,
    previous_matches: BTreeMap<Uuid, BTreeSet<u32>>,
    /// Profiles whose programs were just changed, so what runs now did not start now.
    changed_programs: BTreeSet<Uuid>,
    /// Running games that stay as they are even when they come to the front.
    left_alone: BTreeSet<Uuid>,
    /// Running games that were switched for since they started. Before that nobody waits: a game
    /// may look at the screen only once, when it starts.
    switched_for: BTreeSet<Uuid>,
    /// Games whose switch is held back, in either direction, and since when.
    waiting: BTreeMap<Uuid, Instant>,
    pending: Option<PendingLaunch>,
    paused: bool,
    clock: Box<dyn AutomationClock>,
}

impl<B: DisplayBackend> AutomationEngine<B> {
    pub fn new(backend: B, journal: RecoveryJournal, profiles: Vec<GameProfile>) -> Self {
        Self::with_clock(
            backend,
            journal,
            profiles,
            ExecutableCaseSensitivity::platform_default(),
            SystemClock,
        )
    }

    pub fn with_case_sensitivity(
        backend: B,
        journal: RecoveryJournal,
        profiles: Vec<GameProfile>,
        case_sensitivity: ExecutableCaseSensitivity,
    ) -> Self {
        Self::with_clock(backend, journal, profiles, case_sensitivity, SystemClock)
    }

    pub fn with_clock<C: AutomationClock + 'static>(
        backend: B,
        journal: RecoveryJournal,
        profiles: Vec<GameProfile>,
        case_sensitivity: ExecutableCaseSensitivity,
        clock: C,
    ) -> Self {
        Self {
            backend,
            journal,
            profiles,
            case_sensitivity,
            layers: Vec::new(),
            previous_matches: BTreeMap::new(),
            changed_programs: BTreeSet::new(),
            left_alone: BTreeSet::new(),
            switched_for: BTreeSet::new(),
            waiting: BTreeMap::new(),
            pending: None,
            paused: false,
            clock: Box::new(clock),
        }
    }

    pub(crate) fn pending(&self) -> Option<&PendingLaunch> {
        self.pending.as_ref()
    }

    pub(crate) fn end_launch(&mut self) {
        if let Some(pending) = self.pending.take() {
            pending.token.cancel();
            self.switched_for.remove(&pending.id);
        }
    }

    pub(crate) async fn prepare_launch(
        &mut self,
        profile: GameProfile,
        token: LaunchToken,
        follows_front: bool,
    ) -> AutomationEvent {
        let needs_focus = follows_front && profile.automation_rules.only_in_front;
        let id = profile.id;
        // The service only admits a retained layer for this same game. Its
        // original desktop is still journaled and its settings are locked.
        let event = if self.layers.is_empty() {
            self.activate(profile, BTreeSet::new()).await
        } else if matches!(self.layers.as_slice(), [layer] if layer.profile_id == id && layer.matching_process_ids.is_empty())
            && self.pending.is_none()
        {
            AutomationEvent::Applied {
                profile_id: id,
                process_ids: BTreeSet::new(),
            }
        } else {
            return AutomationEvent::ApplyFailed {
                profile_id: id,
                error: AppError::validation("display_change_active", "A display change is active."),
            };
        };
        if matches!(event, AutomationEvent::Applied { .. }) {
            self.pending = Some(PendingLaunch {
                id,
                token,
                needs_focus,
            });
        }
        event
    }

    pub fn is_paused(&self) -> bool {
        self.paused
    }

    /// Replaces the configured profiles while keeping active layers.
    ///
    /// Edits save themselves, so an edit must never switch a game that is already running. It counts
    /// from the game's next start, or from when it next comes to the front if its settings follow
    /// that. Only a profile that is new here is switched for at once. Callers must not change a
    /// profile that has an active layer.
    pub fn update_profiles(&mut self, profiles: Vec<GameProfile>) {
        let programs = |profiles: &[GameProfile], id: Uuid| {
            profiles
                .iter()
                .find(|profile| profile.id == id)
                .map(|profile| profile.game.executable_matchers.clone())
        };
        self.previous_matches.retain(|id, _| {
            let saved = programs(&profiles, *id);
            let unchanged = saved == programs(&self.profiles, *id);
            if saved.is_some() && !unchanged {
                self.changed_programs.insert(*id);
            }
            unchanged
        });
        // Whatever kept it from being switched for may be what was changed.
        self.left_alone.retain(|id| {
            let saved = profiles.iter().find(|profile| profile.id == *id);
            saved.is_some() && saved == self.profiles.iter().find(|profile| profile.id == *id)
        });
        self.profiles = profiles;
    }

    /// Starts over after the desktop was restored from outside the engine.
    ///
    /// Games it has already dealt with stay dealt with until they start again.
    pub fn reset(&mut self, profiles: Vec<GameProfile>) {
        self.end_launch();
        self.layers.clear();
        self.waiting.clear();
        self.paused = false;
        self.update_profiles(profiles);
    }

    /// Look again at games open during a pause, except those explicitly restored
    /// or left alone after a failed switch.
    pub fn resume_watching(&mut self) {
        self.previous_matches
            .retain(|id, _| self.left_alone.contains(id));
        self.changed_programs.clear();
    }

    /// Leaves the games in `running` alone until they start again.
    pub fn leave_running(&mut self, running: &ProcessSnapshot) {
        self.previous_matches = self.profile_matches(running);
        self.left_alone = running_profiles(&self.previous_matches);
        self.changed_programs.clear();
    }

    /// Drops every process no profile refers to, so unrelated churn never reaches the debouncer.
    /// The same goes for which program is in front, unless a game's settings follow that.
    ///
    /// Going to one of the `ignored` programs is not leaving a game, unless it is a game itself.
    pub fn watched_processes(
        &self,
        mut snapshot: ProcessSnapshot,
        ignored: &[String],
    ) -> ProcessSnapshot {
        let follows = |profile: &GameProfile| {
            profile.enabled && !profile.paused() && profile.automation_rules.only_in_front
        };
        if !self.profiles.iter().any(follows) {
            snapshot.in_front = InFront::NotTold;
        }
        let games = || {
            self.profiles
                .iter()
                .flat_map(|profile| &profile.game.executable_matchers)
                .map(|matcher| &matcher.executable_name)
        };
        if let InFront::Process(pid) = snapshot.in_front
            && !ignored.is_empty()
        {
            let is_one_of = |pids: BTreeSet<u32>| -> bool { pids.contains(&pid) };
            if is_one_of(snapshot.matching_process_ids(ignored, self.case_sensitivity))
                && !is_one_of(snapshot.matching_process_ids(games(), self.case_sensitivity))
            {
                snapshot.in_front = InFront::Unclear;
            }
        }
        snapshot.watching(games(), self.case_sensitivity)
    }

    pub fn active_layers(&self) -> &[ActiveProfileLayer] {
        &self.layers
    }

    /// Whether a switch was held back for long enough, so that it is time to reconcile although
    /// nothing changed since.
    pub fn wait_is_over(&self, in_front: InFront) -> bool {
        in_front != InFront::Unclear && self.waiting.values().any(|since| waited(*since))
    }

    pub async fn reconcile(&mut self, snapshot: ProcessSnapshot) -> Vec<AutomationEvent> {
        self.reconcile_with_detection(snapshot, |_| {}).await
    }

    pub(crate) async fn reconcile_with_detection(
        &mut self,
        snapshot: ProcessSnapshot,
        detected: impl Fn(Uuid),
    ) -> Vec<AutomationEvent> {
        if self.paused {
            return Vec::new();
        }

        let matches = self.profile_matches(&snapshot);
        let changed_programs = std::mem::take(&mut self.changed_programs);
        let running = running_profiles(&matches);
        for id in &running {
            if self.previous_matches.get(id).is_none_or(BTreeSet::is_empty) {
                detected(*id);
            }
        }
        self.left_alone.retain(|id| running.contains(id));
        self.switched_for.retain(|id| running.contains(id));
        self.update_active_processes(&matches);

        let mut held_back = std::mem::take(&mut self.waiting);
        held_back.retain(|id, _| running.contains(id));
        if snapshot.in_front == InFront::Unclear {
            // Neither here nor there, so whatever was waited for still is.
            self.waiting = held_back.clone();
        }

        let mut activation_ids: Vec<Uuid> = self
            .profiles
            .iter()
            .filter(|profile| profile.enabled && profile.automation_rules.apply_on_process_start)
            .filter(|profile| !self.is_active(profile.id))
            .filter(|profile| running.contains(&profile.id))
            .filter(|profile| {
                if follows_front(profile, snapshot.in_front) {
                    let in_front = is_in_front(&matches[&profile.id], snapshot.in_front);
                    return in_front == Some(true) && !self.left_alone.contains(&profile.id);
                }
                let started = self
                    .previous_matches
                    .get(&profile.id)
                    .is_none_or(BTreeSet::is_empty);
                started && !changed_programs.contains(&profile.id)
            })
            .map(|profile| profile.id)
            .collect();
        activation_ids.retain(|id| {
            let waits = self.waits_for_windows(*id) && self.switched_for.contains(id);
            !(waits && self.hold_back(*id, &held_back))
        });

        let mut events = Vec::new();
        if let Some(pending) = &self.pending {
            let id = pending.id;
            // Cancellation already won. The task that owns the deadline restores
            // under the display gate and makes the watcher take a fresh look.
            if pending.token.ended() {
                return events;
            }
            let pids = &matches[&id];
            if !pids.is_empty()
                && (!pending.needs_focus || is_in_front(pids, snapshot.in_front) == Some(true))
            {
                // Adopt first so a game in the same poll can layer on top of this one.
                if !pending.token.finish() {
                    return events;
                }
                self.pending = None;
                self.switched_for.insert(id);
                events.push(AutomationEvent::Applied {
                    profile_id: id,
                    process_ids: pids.clone(),
                });
            } else if activation_ids.is_empty() {
                self.previous_matches = matches;
                return events;
            } else {
                self.end_launch();
                let restored = self.restore_top_layer().await;
                let failed = matches!(restored, AutomationEvent::Critical { .. });
                events.push(restored);
                if failed {
                    return events;
                }
            }
        }
        while self.top_layer_is_ready_to_restore(&snapshot, !activation_ids.is_empty()) {
            // Only worth it while the screen can stay as it is.
            if events.is_empty()
                && activation_ids.is_empty()
                && let Some(profile_id) = self.top_layer_may_wait()
                && self.hold_back(profile_id, &held_back)
            {
                break;
            }
            let event = self.restore_top_layer().await;
            let is_critical = matches!(event, AutomationEvent::Critical { .. });
            events.push(event);
            if is_critical {
                self.previous_matches = matches;
                return events;
            }
        }

        self.previous_matches = matches.clone();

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
            let event = self.activate(profile, process_ids).await;
            let is_critical = matches!(event, AutomationEvent::Critical { .. });
            if matches!(event, AutomationEvent::ApplyFailed { .. }) {
                // Once is enough to say so, however often it comes to the front.
                self.left_alone.insert(profile_id);
            }
            events.push(event);
            if is_critical {
                return events;
            }
        }

        events
    }

    /// Keeps a switch waiting, unless it already has for long enough.
    fn hold_back(&mut self, profile_id: Uuid, held_back: &BTreeMap<Uuid, Instant>) -> bool {
        let since = held_back.get(&profile_id).copied();
        let since = since.unwrap_or_else(Instant::now);
        if waited(since) {
            return false;
        }
        self.waiting.insert(profile_id, since);
        true
    }

    fn waits_for_windows(&self, profile_id: Uuid) -> bool {
        self.profiles.iter().any(|profile| {
            let rules = &profile.automation_rules;
            profile.id == profile_id && rules.only_in_front && rules.wait_before_switching
        })
    }

    /// The game of the top layer, if it may come back to the front. A closed one does not.
    fn top_layer_may_wait(&self) -> Option<Uuid> {
        let layer = self.layers.last()?;
        let waits =
            !layer.matching_process_ids.is_empty() && self.waits_for_windows(layer.profile_id);
        waits.then_some(layer.profile_id)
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
    ) -> AutomationEvent {
        let beneath: Vec<_> = self
            .layers
            .iter()
            .map(|layer| &layer.prior_snapshot)
            .collect();
        let switched = switch(&self.backend, &self.journal, &profile, &beneath).await;
        let prior_snapshot = match switched {
            Ok(before) => before,
            Err(NotSwitched::Unchanged(error)) => {
                return AutomationEvent::ApplyFailed {
                    profile_id: profile.id,
                    error,
                };
            }
            Err(NotSwitched::FileBehind(error) | NotSwitched::StillChanged { error, .. }) => {
                self.paused = true;
                return AutomationEvent::Critical {
                    profile_id: Some(profile.id),
                    error,
                };
            }
        };

        self.switched_for.insert(profile.id);
        self.layers.push(ActiveProfileLayer {
            profile_id: profile.id,
            matching_process_ids: process_ids.clone(),
            prior_snapshot,
            applied_at: self.clock.now(),
            status: ActiveProfileStatus::Active,
        });

        AutomationEvent::Applied {
            profile_id: profile.id,
            process_ids,
        }
    }

    /// What undoes every active layer at once.
    fn active_baseline(&self) -> Option<DisplaySnapshot> {
        undoing_all(self.layers.iter().map(|layer| &layer.prior_snapshot))
    }

    /// `another_is_next` says that a game is about to be switched for.
    fn top_layer_is_ready_to_restore(
        &self,
        snapshot: &ProcessSnapshot,
        another_is_next: bool,
    ) -> bool {
        let Some(layer) = self.layers.last() else {
            return false;
        };
        let pids = &layer.matching_process_ids;
        let mut profiles = self.profiles.iter();
        let Some(profile) = profiles.find(|profile| profile.id == layer.profile_id) else {
            return false;
        };
        if follows_front(profile, snapshot.in_front) {
            // Someone who only uses another monitor can still see the game on this one. The next
            // game gets the desktop back first all the same, so that it never takes this one's
            // screen for the desktop.
            let still_shown =
                !another_is_next && snapshot.front_is_away_from(&profile.target_display_id);
            return pids.is_empty()
                || (is_in_front(pids, snapshot.in_front) == Some(false) && !still_shown);
        }
        pids.is_empty() && profile.automation_rules.restore_on_final_process_exit
    }

    async fn restore_top_layer(&mut self) -> AutomationEvent {
        let top_index = self.layers.len() - 1;
        self.layers[top_index].status = ActiveProfileStatus::Restoring;
        let profile_id = self.layers[top_index].profile_id;
        let target = self.layers[top_index].prior_snapshot.clone();

        // Once the top layer is removed, recovery must unwind every remaining
        // physical layer, so persist the bottom layer's desktop snapshot first.
        if self.layers.len() > 1
            && let Some(baseline) = self.active_baseline()
            && let Err(error) = self.journal.write(&baseline)
        {
            self.layers[top_index].status = ActiveProfileStatus::RestorationFailed;
            self.paused = true;
            return AutomationEvent::Critical {
                profile_id: Some(profile_id),
                error,
            };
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
        // A later restore must leave settings alone that only the finished game changed.
        let updated = match self.active_baseline() {
            Some(remaining) => self.journal.write(&remaining),
            None => self.journal.clear(),
        };
        if let Err(error) = updated {
            self.paused = true;
            return AutomationEvent::Critical {
                profile_id: Some(profile_id),
                error,
            };
        }

        AutomationEvent::Restored { profile_id }
    }
}

fn waited(since: Instant) -> bool {
    since.elapsed() >= WINDOW_WAIT
}

fn running_profiles(matches: &BTreeMap<Uuid, BTreeSet<u32>>) -> BTreeSet<Uuid> {
    let running = matches.iter().filter(|(_, pids)| !pids.is_empty());
    running.map(|(id, _)| *id).collect()
}

/// Whether being in front decides about this game. Where that is not told, running does.
fn follows_front(profile: &GameProfile, in_front: InFront) -> bool {
    profile.automation_rules.only_in_front && in_front != InFront::NotTold
}

/// Whether one of these processes is in front, or `None` while that is unclear.
fn is_in_front(pids: &BTreeSet<u32>, in_front: InFront) -> Option<bool> {
    match in_front {
        InFront::Process(pid) => Some(pids.contains(&pid)),
        InFront::Other => Some(false),
        InFront::Unclear | InFront::NotTold => None,
    }
}

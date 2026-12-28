use std::{
    collections::VecDeque,
    path::{Path, PathBuf},
    sync::{Arc, Mutex},
    time::Duration,
};

use async_trait::async_trait;
use chrono::{DateTime, TimeZone, Utc};
use serde_json::json;
use stretchedx_lib::{
    automation::{AutomationClock, AutomationEngine, AutomationEvent, WINDOW_WAIT},
    backend::DisplayBackend,
    domain::{
        AutomationRules, BackendCapabilities, Display, DisplaySettings, DisplaySnapshot,
        ExecutableMatcher, Game, GameProfile, Resolution, SCHEMA_VERSION, ScalingMode,
    },
    error::AppError,
    process::{
        ExecutableCaseSensitivity, InFront, ProcessInfo, ProcessSnapshot, ProcessWatcher,
        executable_matches, is_passing_window,
    },
    storage::RecoveryJournal,
};
use tempfile::tempdir;
use uuid::Uuid;

struct FixedClock(DateTime<Utc>);

impl AutomationClock for FixedClock {
    fn now(&self) -> DateTime<Utc> {
        self.0
    }
}

#[derive(Clone)]
struct FakeBackend {
    state: Arc<Mutex<FakeState>>,
    journal_path: PathBuf,
}

struct FakeState {
    current: String,
    operations: Vec<String>,
    apply_results: VecDeque<Result<(), AppError>>,
    restore_results: VecDeque<Result<(), AppError>>,
}

impl FakeBackend {
    fn new(journal_path: &Path) -> Self {
        Self {
            state: Arc::new(Mutex::new(FakeState {
                current: "desktop".into(),
                operations: Vec::new(),
                apply_results: VecDeque::new(),
                restore_results: VecDeque::new(),
            })),
            journal_path: journal_path.to_owned(),
        }
    }

    fn operations(&self) -> Vec<String> {
        self.state.lock().unwrap().operations.clone()
    }

    fn fail_next_apply(&self) {
        self.state
            .lock()
            .unwrap()
            .apply_results
            .push_back(Err(AppError::backend("apply_failed", "Apply failed", None)));
    }

    fn fail_next_restore(&self) {
        self.state
            .lock()
            .unwrap()
            .restore_results
            .push_back(Err(AppError::backend(
                "restore_failed",
                "Restore failed",
                None,
            )));
    }
}

#[async_trait]
impl DisplayBackend for FakeBackend {
    async fn capabilities(&self) -> Result<BackendCapabilities, AppError> {
        Ok(BackendCapabilities::all())
    }

    async fn list_displays(&self) -> Result<Vec<Display>, AppError> {
        Ok(Vec::new())
    }

    async fn snapshot(&self, _profile: &GameProfile) -> Result<DisplaySnapshot, AppError> {
        let mut state = self.state.lock().unwrap();
        let current = state.current.clone();
        state.operations.push(format!("snapshot:{current}"));
        Ok(snapshot(&current))
    }

    async fn apply(
        &self,
        profile: &GameProfile,
        _before: &DisplaySnapshot,
    ) -> Result<(), AppError> {
        let mut state = self.state.lock().unwrap();
        state.operations.push(format!(
            "apply:{}:journal={}",
            profile.game.name,
            self.journal_path.exists()
        ));
        if let Some(result) = state.apply_results.pop_front() {
            result?;
        }
        state.current = profile.game.name.clone();
        Ok(())
    }

    async fn restore(&self, snapshot: &DisplaySnapshot) -> Result<(), AppError> {
        let target = snapshot.payload["state"].as_str().unwrap().to_owned();
        let mut state = self.state.lock().unwrap();
        state.operations.push(format!(
            "restore:{target}:journal={}",
            self.journal_path.exists()
        ));
        if let Some(result) = state.restore_results.pop_front() {
            result?;
        }
        state.current = target;
        Ok(())
    }
}

fn snapshot(state: &str) -> DisplaySnapshot {
    DisplaySnapshot {
        schema_version: SCHEMA_VERSION,
        backend_id: "fake".into(),
        captured_at: Utc::now(),
        payload: json!({ "state": state }),
        summary: state.into(),
        driver_scaling: Vec::new(),
        driver_vibrance: Vec::new(),
        hdr: Vec::new(),
        vrr: Vec::new(),
        added_sizes: Vec::new(),
    }
}

fn profile(name: &str, executable: &str, id: u128) -> GameProfile {
    GameProfile {
        preset_id: None,
        preset_name: "Default".into(),
        presets: Vec::new(),
        schema_version: SCHEMA_VERSION,
        id: Uuid::from_u128(id),
        game: Game {
            id: Uuid::from_u128(id + 100),
            name: name.into(),
            steam_app_id: None,
            executable_matchers: vec![ExecutableMatcher {
                executable_name: executable.into(),
            }],
            launcher: None,
            launch: None,
            artwork: None,
        },
        target_display_id: "display-1".into(),
        display_settings: DisplaySettings {
            game_resolution: Resolution::new(1280, 960).unwrap(),
            output_resolution: Resolution::new(1920, 1080).unwrap(),
            refresh_rate_millihertz: Some(120_000),
            scaling_mode: ScalingMode::Stretch,
            fullscreen: true,
            use_driver_scaling: false,
            color_vibrance: None,
            hdr: None,
            vrr: None,
            keep_desktop_scale: false,
            turn_off_other_monitors: false,
        },
        automation_rules: AutomationRules {
            apply_on_process_start: true,
            restore_on_final_process_exit: true,
            only_in_front: false,
            wait_before_switching: false,
            switch_before_launching: false,
        },
        enabled: true,
    }
}

fn processes(entries: &[(u32, &str)]) -> ProcessSnapshot {
    ProcessSnapshot::new(
        entries
            .iter()
            .map(|(pid, executable)| ProcessInfo::new(*pid, *executable))
            .collect(),
    )
}

#[tokio::test]
async fn start_applies_and_final_exit_restores() {
    let directory = tempdir().unwrap();
    let journal_path = directory.path().join("recovery.json");
    let backend = FakeBackend::new(&journal_path);
    let game = profile("A", "game-a.exe", 1);
    let mut engine = AutomationEngine::with_case_sensitivity(
        backend.clone(),
        RecoveryJournal::new(&journal_path),
        vec![game],
        ExecutableCaseSensitivity::Insensitive,
    );

    let started = engine
        .reconcile(processes(&[(10, r"C:\Games\GAME-A.EXE")]))
        .await;

    assert!(matches!(
        started.as_slice(),
        [AutomationEvent::Applied { .. }]
    ));
    assert!(journal_path.exists());

    let stopped = engine.reconcile(ProcessSnapshot::empty()).await;

    assert!(matches!(
        stopped.as_slice(),
        [AutomationEvent::Restored { .. }]
    ));
    assert!(!journal_path.exists());
    assert_eq!(
        backend.operations(),
        vec![
            "snapshot:desktop",
            "apply:A:journal=true",
            "restore:desktop:journal=true"
        ]
    );
}

#[tokio::test]
async fn active_layer_uses_the_injected_timestamp() {
    let directory = tempdir().unwrap();
    let journal_path = directory.path().join("recovery.json");
    let backend = FakeBackend::new(&journal_path);
    let expected = Utc.with_ymd_and_hms(2026, 8, 26, 12, 34, 56).unwrap();
    let mut engine = AutomationEngine::with_clock(
        backend,
        RecoveryJournal::new(&journal_path),
        vec![profile("A", "a.exe", 1)],
        ExecutableCaseSensitivity::Sensitive,
        FixedClock(expected),
    );

    engine.reconcile(processes(&[(1, "a.exe")])).await;

    assert_eq!(engine.active_layers()[0].applied_at, expected);
}

#[tokio::test]
async fn overlapping_profiles_restore_as_a_stack() {
    let directory = tempdir().unwrap();
    let journal_path = directory.path().join("recovery.json");
    let backend = FakeBackend::new(&journal_path);
    let mut engine = AutomationEngine::with_case_sensitivity(
        backend.clone(),
        RecoveryJournal::new(&journal_path),
        vec![profile("A", "a.exe", 1), profile("B", "b.exe", 2)],
        ExecutableCaseSensitivity::Sensitive,
    );

    engine.reconcile(processes(&[(1, "a.exe")])).await;
    engine
        .reconcile(processes(&[(1, "a.exe"), (2, "b.exe")]))
        .await;
    let upper_exit = engine.reconcile(processes(&[(1, "a.exe")])).await;

    assert!(matches!(
        upper_exit.as_slice(),
        [AutomationEvent::Restored { profile_id }] if *profile_id == Uuid::from_u128(2)
    ));
    assert!(journal_path.exists());
    assert_eq!(
        RecoveryJournal::new(&journal_path)
            .load()
            .unwrap()
            .unwrap()
            .payload["state"],
        "desktop"
    );

    engine.reconcile(ProcessSnapshot::empty()).await;

    assert!(!journal_path.exists());
    assert_eq!(
        backend.operations(),
        vec![
            "snapshot:desktop",
            "apply:A:journal=true",
            "snapshot:A",
            "apply:B:journal=true",
            "restore:A:journal=true",
            "restore:desktop:journal=true",
        ]
    );
}

#[tokio::test]
async fn upper_apply_rollback_preserves_the_lower_layers_recovery_baseline() {
    let directory = tempdir().unwrap();
    let journal_path = directory.path().join("recovery.json");
    let backend = FakeBackend::new(&journal_path);
    let mut engine = AutomationEngine::with_case_sensitivity(
        backend.clone(),
        RecoveryJournal::new(&journal_path),
        vec![profile("A", "a.exe", 1), profile("B", "b.exe", 2)],
        ExecutableCaseSensitivity::Sensitive,
    );
    engine.reconcile(processes(&[(1, "a.exe")])).await;
    backend.fail_next_apply();

    let events = engine
        .reconcile(processes(&[(1, "a.exe"), (2, "b.exe")]))
        .await;

    assert!(matches!(
        events.as_slice(),
        [AutomationEvent::ApplyFailed { profile_id, .. }] if *profile_id == Uuid::from_u128(2)
    ));
    assert!(!engine.is_paused());
    assert_eq!(engine.active_layers().len(), 1);
    assert_eq!(engine.active_layers()[0].profile_id, Uuid::from_u128(1));
    assert_eq!(
        RecoveryJournal::new(&journal_path)
            .load()
            .unwrap()
            .unwrap()
            .payload["state"],
        "desktop"
    );
    assert_eq!(
        backend.operations(),
        vec![
            "snapshot:desktop",
            "apply:A:journal=true",
            "snapshot:A",
            "apply:B:journal=true",
            "restore:A:journal=true",
        ]
    );
}

#[tokio::test]
async fn lower_layer_waits_for_the_upper_layer_before_restoring() {
    let directory = tempdir().unwrap();
    let journal_path = directory.path().join("recovery.json");
    let backend = FakeBackend::new(&journal_path);
    let mut engine = AutomationEngine::with_case_sensitivity(
        backend.clone(),
        RecoveryJournal::new(&journal_path),
        vec![profile("A", "a.exe", 1), profile("B", "b.exe", 2)],
        ExecutableCaseSensitivity::Sensitive,
    );
    engine.reconcile(processes(&[(1, "a.exe")])).await;
    engine
        .reconcile(processes(&[(1, "a.exe"), (2, "b.exe")]))
        .await;

    let lower_exit = engine.reconcile(processes(&[(2, "b.exe")])).await;
    assert!(lower_exit.is_empty());

    let final_exit = engine.reconcile(ProcessSnapshot::empty()).await;
    assert!(matches!(
        final_exit.as_slice(),
        [AutomationEvent::Restored { profile_id: upper }, AutomationEvent::Restored { profile_id: lower }]
            if *upper == Uuid::from_u128(2) && *lower == Uuid::from_u128(1)
    ));
    assert_eq!(
        &backend.operations()[4..],
        ["restore:A:journal=true", "restore:desktop:journal=true"]
    );
}

#[tokio::test]
async fn exited_top_layer_restores_before_a_simultaneous_activation() {
    let directory = tempdir().unwrap();
    let journal_path = directory.path().join("recovery.json");
    let backend = FakeBackend::new(&journal_path);
    let mut engine = AutomationEngine::with_case_sensitivity(
        backend.clone(),
        RecoveryJournal::new(&journal_path),
        vec![
            profile("A", "a.exe", 1),
            profile("B", "b.exe", 2),
            profile("C", "c.exe", 3),
        ],
        ExecutableCaseSensitivity::Sensitive,
    );
    engine.reconcile(processes(&[(1, "a.exe")])).await;
    engine
        .reconcile(processes(&[(1, "a.exe"), (2, "b.exe")]))
        .await;

    let transition = engine
        .reconcile(processes(&[(1, "a.exe"), (3, "c.exe")]))
        .await;

    assert!(matches!(
        transition.as_slice(),
        [
            AutomationEvent::Restored { profile_id: restored },
            AutomationEvent::Applied { profile_id: applied, .. },
        ] if *restored == Uuid::from_u128(2) && *applied == Uuid::from_u128(3)
    ));
    assert_eq!(
        backend.operations(),
        vec![
            "snapshot:desktop",
            "apply:A:journal=true",
            "snapshot:A",
            "apply:B:journal=true",
            "restore:A:journal=true",
            "snapshot:A",
            "apply:C:journal=true",
        ]
    );

    let c_exit = engine.reconcile(processes(&[(1, "a.exe")])).await;

    assert!(matches!(
        c_exit.as_slice(),
        [AutomationEvent::Restored { profile_id }] if *profile_id == Uuid::from_u128(3)
    ));
    assert_eq!(
        backend.operations().last().unwrap(),
        "restore:A:journal=true"
    );
}

#[tokio::test]
async fn failed_apply_and_failed_rollback_emit_critical_and_pause() {
    let directory = tempdir().unwrap();
    let journal_path = directory.path().join("recovery.json");
    let backend = FakeBackend::new(&journal_path);
    backend.fail_next_apply();
    backend.fail_next_restore();
    let mut engine = AutomationEngine::with_case_sensitivity(
        backend.clone(),
        RecoveryJournal::new(&journal_path),
        vec![profile("A", "a.exe", 1)],
        ExecutableCaseSensitivity::Sensitive,
    );

    let events = engine.reconcile(processes(&[(1, "a.exe")])).await;

    assert!(matches!(
        events.as_slice(),
        [AutomationEvent::Critical { profile_id: Some(profile_id), .. }]
            if *profile_id == Uuid::from_u128(1)
    ));
    assert!(engine.is_paused());
    assert!(journal_path.exists());
    assert_eq!(
        backend.operations(),
        vec![
            "snapshot:desktop",
            "apply:A:journal=true",
            "restore:desktop:journal=true"
        ]
    );
}

#[tokio::test]
async fn successful_rollback_after_apply_failure_does_not_pause() {
    let directory = tempdir().unwrap();
    let journal_path = directory.path().join("recovery.json");
    let backend = FakeBackend::new(&journal_path);
    backend.fail_next_apply();
    let mut engine = AutomationEngine::with_case_sensitivity(
        backend,
        RecoveryJournal::new(&journal_path),
        vec![profile("A", "a.exe", 1)],
        ExecutableCaseSensitivity::Sensitive,
    );

    let events = engine.reconcile(processes(&[(1, "a.exe")])).await;

    assert!(matches!(
        events.as_slice(),
        [AutomationEvent::ApplyFailed { profile_id, .. }] if *profile_id == Uuid::from_u128(1)
    ));
    assert!(!engine.is_paused());
    assert!(!journal_path.exists());
}

#[tokio::test]
async fn restore_failure_retains_the_journal_and_pauses() {
    let directory = tempdir().unwrap();
    let journal_path = directory.path().join("recovery.json");
    let backend = FakeBackend::new(&journal_path);
    let mut engine = AutomationEngine::with_case_sensitivity(
        backend.clone(),
        RecoveryJournal::new(&journal_path),
        vec![profile("A", "a.exe", 1)],
        ExecutableCaseSensitivity::Sensitive,
    );
    engine.reconcile(processes(&[(1, "a.exe")])).await;
    backend.fail_next_restore();

    let events = engine.reconcile(ProcessSnapshot::empty()).await;

    assert!(matches!(
        events.as_slice(),
        [AutomationEvent::Critical {
            profile_id: Some(profile_id),
            ..
        }] if *profile_id == Uuid::from_u128(1)
    ));
    assert!(engine.is_paused());
    assert!(journal_path.exists());
    assert_eq!(engine.active_layers().len(), 1);
}

#[tokio::test]
async fn two_matching_processes_restore_only_after_both_exit() {
    let directory = tempdir().unwrap();
    let journal_path = directory.path().join("recovery.json");
    let backend = FakeBackend::new(&journal_path);
    let mut engine = AutomationEngine::with_case_sensitivity(
        backend.clone(),
        RecoveryJournal::new(&journal_path),
        vec![profile("A", "a.exe", 1)],
        ExecutableCaseSensitivity::Sensitive,
    );

    engine.reconcile(processes(&[(1, "a.exe")])).await;
    let joined = engine
        .reconcile(processes(&[(1, "a.exe"), (2, "/games/a.exe")]))
        .await;

    assert!(joined.is_empty());
    assert_eq!(engine.active_layers()[0].matching_process_ids.len(), 2);
    assert_eq!(backend.operations().len(), 2);

    let one_exit = engine.reconcile(processes(&[(2, "a.exe")])).await;

    assert!(one_exit.is_empty());
    assert_eq!(engine.active_layers()[0].matching_process_ids.len(), 1);
    assert_eq!(backend.operations().len(), 2);

    engine.reconcile(ProcessSnapshot::empty()).await;
    assert_eq!(backend.operations().len(), 3);
}

#[test]
fn executable_matching_uses_file_name_and_explicit_case_rules() {
    assert!(executable_matches(
        r"C:\Games\RustClient.EXE",
        "rustclient.exe",
        ExecutableCaseSensitivity::Insensitive
    ));
    assert!(!executable_matches(
        "/games/RustClient",
        "rustclient",
        ExecutableCaseSensitivity::Sensitive
    ));
}

#[test]
fn watcher_requires_two_successive_identical_polls_without_sleeping() {
    let empty = ProcessSnapshot::empty();
    let running = processes(&[(7, "game.exe")]);
    let mut watcher = ProcessWatcher::debouncer();

    assert_eq!(watcher.observe(empty.clone()), None);
    assert_eq!(watcher.observe(empty.clone()), Some(empty.clone()));
    assert_eq!(watcher.observe(running.clone()), None);
    assert_eq!(watcher.observe(empty.clone()), None);
    assert_eq!(watcher.observe(running.clone()), None);
    assert_eq!(watcher.observe(running.clone()), Some(running));
}

#[test]
fn watcher_ignores_processes_nobody_is_watching() {
    let watched = ["game.exe"];
    let mut watcher = ProcessWatcher::debouncer();
    let busy = |poll: u32| {
        processes(&[(7, "game.exe"), (100 + poll, "unrelated.exe")])
            .watching(watched, ExecutableCaseSensitivity::Insensitive)
    };

    assert_eq!(watcher.observe(busy(0)), None);
    assert_eq!(
        watcher.observe(busy(1)),
        Some(processes(&[(7, "game.exe")]))
    );
    assert_eq!(watcher.observe(busy(2)), None);
}

#[test]
fn watcher_treats_a_game_with_changing_child_processes_as_still_running() {
    let mut watcher = ProcessWatcher::debouncer();
    let game = |child: u32| processes(&[(7, "game.exe"), (child, "game.exe")]);

    assert_eq!(watcher.observe(game(100)), None);
    assert!(watcher.observe(game(101)).is_some());
    assert_eq!(watcher.observe(game(102)), None);
}

#[test]
fn watcher_looks_less_often_until_a_game_shows_up() {
    let regular = Duration::from_millis(500);
    let slow = Duration::from_secs(1);
    let quick = Duration::from_millis(250);
    let empty = ProcessSnapshot::empty();
    let running = processes(&[(7, "game.exe")]);
    let mut watcher = ProcessWatcher::debouncer();
    let mut wait_after = |seen: &ProcessSnapshot| {
        watcher.observe(seen.clone());
        watcher.next_look(regular)
    };

    assert_eq!(wait_after(&empty), regular, "nothing is certain yet");
    assert_eq!(wait_after(&empty), slow);
    assert_eq!(wait_after(&running), quick, "a game seems to have started");
    assert_eq!(wait_after(&empty), slow, "it was gone again");
    assert_eq!(wait_after(&running), quick);
    assert_eq!(wait_after(&running), regular, "the game runs");
    assert_eq!(
        wait_after(&empty),
        regular,
        "a game that restarts itself needs the time"
    );
    assert_eq!(wait_after(&empty), slow);
}

/// Two games whose settings are only on while they are in front, and what the engine does.
fn in_front_only(directory: &Path) -> (FakeBackend, AutomationEngine<FakeBackend>) {
    let journal_path = directory.join("recovery.json");
    let backend = FakeBackend::new(&journal_path);
    let games = [("A", "game-a.exe", 1), ("B", "game-b.exe", 2)].map(|(name, program, id)| {
        let mut game = profile(name, program, id);
        game.automation_rules.only_in_front = true;
        game
    });
    let engine = AutomationEngine::with_case_sensitivity(
        backend.clone(),
        RecoveryJournal::new(&journal_path),
        games.into(),
        ExecutableCaseSensitivity::Insensitive,
    );
    (backend, engine)
}

fn both_running(in_front: InFront) -> ProcessSnapshot {
    processes(&[(1, "game-a.exe"), (2, "game-b.exe")]).with_in_front(in_front)
}

impl FakeBackend {
    fn screen(&self) -> String {
        self.state.lock().unwrap().current.clone()
    }
}

#[tokio::test]
async fn a_game_that_is_only_switched_for_in_front_follows_every_change_of_window() {
    let directory = tempdir().unwrap();
    let (backend, mut engine) = in_front_only(directory.path());
    let journal = directory.path().join("recovery.json");

    for (in_front, screen) in [
        (InFront::Other, "desktop"),
        (InFront::Process(1), "A"),
        (InFront::Other, "desktop"),
        (InFront::Process(1), "A"),
        // Straight to the other game.
        (InFront::Process(2), "B"),
        // Nothing is known for a moment, so nothing changes.
        (InFront::Unclear, "B"),
        (InFront::Other, "desktop"),
        (InFront::Unclear, "desktop"),
    ] {
        engine.reconcile(both_running(in_front)).await;
        assert_eq!(backend.screen(), screen, "{in_front:?}");
        assert_eq!(journal.exists(), screen != "desktop", "{in_front:?}");
    }
    // The second game never took the first one's screen for the desktop.
    assert!(!backend.operations().contains(&"snapshot:A".to_owned()));
}

/// Both games run, and the window in front is on this monitor. The games' own is "display-1".
fn both_running_on(in_front: InFront, display: &str) -> ProcessSnapshot {
    both_running(in_front).with_front_displays([display.to_owned()].into())
}

#[tokio::test]
async fn a_window_on_another_monitor_leaves_the_screen_of_the_game_as_it_is() {
    let directory = tempdir().unwrap();
    let (backend, mut engine) = in_front_only(directory.path());

    for (in_front, display, screen) in [
        // The desktop stays too, until the game comes to the front.
        (InFront::Other, "display-2", "desktop"),
        (InFront::Process(1), "display-1", "A"),
        (InFront::Other, "display-2", "A"),
        (InFront::Process(1), "display-1", "A"),
        (InFront::Other, "display-2", "A"),
        (InFront::Other, "DISPLAY-1", "desktop"),
        (InFront::Other, "display-2", "desktop"),
        (InFront::Process(1), "display-1", "A"),
        // Another game with its own settings still gets them, from a clean desktop.
        (InFront::Process(2), "display-2", "B"),
        (InFront::Process(1), "display-1", "A"),
    ] {
        engine.reconcile(both_running_on(in_front, display)).await;
        assert_eq!(backend.screen(), screen, "{in_front:?} on {display}");
    }
    assert!(!backend.operations().contains(&"snapshot:A".to_owned()));

    // Two monitors that show the same picture count as one place.
    let both = ["display-1", "display-2"].map(str::to_owned).into();
    let mirrored = both_running(InFront::Other).with_front_displays(both);
    engine.reconcile(mirrored).await;
    assert_eq!(backend.screen(), "desktop");
}

#[tokio::test]
async fn a_game_that_closes_gives_the_desktop_back_also_while_another_monitor_is_used() {
    let directory = tempdir().unwrap();
    let (backend, mut engine) = in_front_only(directory.path());
    engine
        .reconcile(both_running_on(InFront::Process(1), "display-1"))
        .await;
    let closed = processes(&[(2, "game-b.exe")])
        .with_in_front(InFront::Other)
        .with_front_displays(["display-2".to_owned()].into());

    engine.reconcile(closed).await;

    assert_eq!(backend.screen(), "desktop");
}

#[tokio::test(start_paused = true)]
async fn going_on_to_another_monitor_ends_the_wait() {
    let directory = tempdir().unwrap();
    let (backend, mut engine) = first_one_waits(directory.path());
    let away = || both_running_on(InFront::Other, "display-2");
    engine
        .reconcile(both_running_on(InFront::Process(1), "display-1"))
        .await;
    engine
        .reconcile(both_running_on(InFront::Other, "display-1"))
        .await;
    engine.reconcile(away()).await;
    tokio::time::advance(WINDOW_WAIT).await;

    assert!(!engine.wait_is_over(InFront::Other));
    engine.reconcile(away()).await;
    assert_eq!(backend.screen(), "A");
}

#[test]
fn the_alt_tab_switcher_the_taskbar_and_the_start_menu_are_not_another_program() {
    for (program, class) in [
        // Alt+Tab in Windows 11, Windows 10 and the classic one.
        ("explorer.exe", "XamlExplorerHostIslandWindow"),
        ("Explorer.EXE", "MultitaskingViewFrame"),
        ("explorer.exe", "TaskSwitcherWnd"),
        ("explorer.exe", "ForegroundStaging"),
        ("explorer.exe", "Shell_TrayWnd"),
        ("explorer.exe", "Shell_SecondaryTrayWnd"),
        ("StartMenuExperienceHost.exe", "Windows.UI.Core.CoreWindow"),
        ("SearchHost.exe", "Windows.UI.Core.CoreWindow"),
    ] {
        assert!(is_passing_window(program, class), "{program} {class}");
    }
    for (program, class) in [
        ("explorer.exe", "CabinetWClass"),
        ("explorer.exe", "Progman"),
        ("explorer.exe", "WorkerW"),
        ("notepad.exe", "Notepad"),
        ("game.exe", "Windows.UI.Core.CoreWindow"),
    ] {
        assert!(!is_passing_window(program, class), "{program} {class}");
    }
}

#[test]
fn screenshot_tools_are_not_another_program() {
    for program in [
        "SnippingTool.exe",
        "ScreenClippingHost.exe",
        "GameBar.exe",
        "ShareX.exe",
        "Greenshot.exe",
    ] {
        assert!(is_passing_window(program, "AnyWindow"), "{program}");
    }
}

#[test]
fn going_to_an_ignored_program_is_not_leaving_a_game() {
    let directory = tempdir().unwrap();
    let (_, engine) = in_front_only(directory.path());
    let ignored = ["tool.exe".to_owned(), "game-a.exe".to_owned()];
    let watched = |running: &[(u32, &str)], pid| {
        let snapshot = processes(running).with_in_front(InFront::Process(pid));
        engine.watched_processes(snapshot, &ignored).in_front
    };
    let running = [(1, "game-a.exe"), (7, "tool.exe"), (8, "other.exe")];

    assert_eq!(watched(&running, 7), InFront::Unclear);
    assert_eq!(watched(&running, 8), InFront::Other);
    // A game counts as one even if someone names it here too.
    assert_eq!(watched(&running, 1), InFront::Process(1));
    // While no game runs, nobody has to know.
    assert_eq!(watched(&[(7, "tool.exe")], 7), InFront::Other);
}

#[tokio::test]
async fn picking_a_window_switches_only_for_one_on_the_monitor_of_the_game() {
    let directory = tempdir().unwrap();
    let (backend, mut engine) = in_front_only(directory.path());

    for (snapshot, screen) in [
        (both_running_on(InFront::Process(1), "display-1"), "A"),
        (both_running(InFront::Unclear), "A"),
        (both_running_on(InFront::Other, "display-2"), "A"),
        (both_running(InFront::Unclear), "A"),
        (both_running_on(InFront::Other, "display-1"), "desktop"),
        (both_running(InFront::Unclear), "desktop"),
        (both_running_on(InFront::Process(1), "display-1"), "A"),
    ] {
        engine.reconcile(snapshot.clone()).await;
        assert_eq!(backend.screen(), screen, "{snapshot:?}");
    }
}

#[test]
fn watcher_reports_a_change_of_monitor_between_two_other_windows() {
    let directory = tempdir().unwrap();
    let (_, engine) = in_front_only(directory.path());
    let window =
        |display| engine.watched_processes(both_running_on(InFront::Process(77), display), &[]);
    let mut watcher = ProcessWatcher::debouncer();
    watcher.observe(window("display-2"));
    assert!(watcher.observe(window("display-2")).is_some());

    assert_eq!(watcher.observe(window("display-1")), None);
    assert_eq!(
        watcher.observe(window("display-1")),
        Some(window("display-1"))
    );

    // While no game runs, nobody has to know.
    let nothing = processes(&[(77, "explorer.exe")])
        .with_in_front(InFront::Process(77))
        .with_front_displays(["display-1".to_owned()].into());
    let watched = engine.watched_processes(nothing, &[]);
    assert_eq!(
        watched,
        ProcessSnapshot::empty().with_in_front(InFront::Other)
    );
}

#[tokio::test]
async fn a_game_in_front_gives_the_desktop_back_when_it_closes_whatever_the_other_switch_says() {
    let directory = tempdir().unwrap();
    let (backend, mut engine) = in_front_only(directory.path());
    let mut game = profile("A", "game-a.exe", 1);
    game.automation_rules.only_in_front = true;
    game.automation_rules.restore_on_final_process_exit = false;
    engine.update_profiles(vec![game]);

    let snapshot = processes(&[(1, "game-a.exe")]).with_in_front(InFront::Process(1));
    engine.reconcile(snapshot).await;
    assert_eq!(backend.screen(), "A");
    engine
        .reconcile(ProcessSnapshot::empty().with_in_front(InFront::Unclear))
        .await;

    assert_eq!(backend.screen(), "desktop");
}

#[tokio::test]
async fn where_nobody_tells_what_is_in_front_running_counts() {
    let directory = tempdir().unwrap();
    let (backend, mut engine) = in_front_only(directory.path());

    engine.reconcile(processes(&[(1, "game-a.exe")])).await;
    assert_eq!(backend.screen(), "A");
    engine.reconcile(ProcessSnapshot::empty()).await;
    assert_eq!(backend.screen(), "desktop");
}

#[tokio::test]
async fn a_game_that_could_not_be_switched_for_is_tried_again_only_after_a_change() {
    let directory = tempdir().unwrap();
    let (backend, mut engine) = in_front_only(directory.path());
    let front = || both_running(InFront::Process(1));
    let elsewhere = || both_running(InFront::Other);
    backend.fail_next_apply();

    let events = engine.reconcile(front()).await;
    assert!(matches!(events[..], [AutomationEvent::ApplyFailed { .. }]));
    engine.reconcile(elsewhere()).await;
    assert_eq!(engine.reconcile(front()).await, []);

    let mut game = profile("A", "game-a.exe", 1);
    game.automation_rules.only_in_front = true;
    game.display_settings.refresh_rate_millihertz = Some(60_000);
    engine.reconcile(elsewhere()).await;
    engine.update_profiles(vec![game]);
    engine.reconcile(front()).await;
    assert_eq!(backend.screen(), "A");
}

#[tokio::test]
async fn a_game_whose_desktop_was_restored_by_hand_stays_alone_until_it_starts_again() {
    let directory = tempdir().unwrap();
    let (backend, mut engine) = in_front_only(directory.path());
    let front = || processes(&[(1, "game-a.exe")]).with_in_front(InFront::Process(1));
    engine.leave_running(&front());

    engine.reconcile(front()).await;
    assert_eq!(backend.screen(), "desktop");

    engine.reconcile(ProcessSnapshot::empty()).await;
    engine.reconcile(front()).await;
    assert_eq!(backend.screen(), "A");
}

#[test]
fn what_is_in_front_only_matters_for_a_game_that_follows_it() {
    let directory = tempdir().unwrap();
    let (_, mut engine) = in_front_only(directory.path());
    let watched = |engine: &AutomationEngine<FakeBackend>, pid| {
        engine
            .watched_processes(both_running(InFront::Process(pid)), &[])
            .in_front
    };
    assert_eq!(watched(&engine, 1), InFront::Process(1));
    assert_eq!(watched(&engine, 77), InFront::Other);

    engine.update_profiles(vec![profile("A", "game-a.exe", 1)]);
    assert_eq!(watched(&engine, 1), InFront::NotTold);
}

#[test]
fn watcher_reports_another_window_after_two_looks_and_looks_again_sooner() {
    let regular = Duration::from_millis(500);
    let mut watcher = ProcessWatcher::debouncer();
    let game = || both_running(InFront::Process(1));
    let elsewhere = || both_running(InFront::Other);
    watcher.observe(game());
    assert!(watcher.observe(game()).is_some());

    // Passing through another window is not worth a switch.
    assert_eq!(watcher.observe(elsewhere()), None);
    assert_eq!(watcher.next_look(regular), regular / 2);
    assert_eq!(watcher.observe(game()), None);

    assert_eq!(watcher.observe(elsewhere()), None);
    assert_eq!(watcher.observe(elsewhere()), Some(elsewhere()));
    assert_eq!(watcher.next_look(regular), regular);
}

/// The same two games, of which the first one waits.
fn first_one_waits(directory: &Path) -> (FakeBackend, AutomationEngine<FakeBackend>) {
    let (backend, mut engine) = in_front_only(directory);
    let games = [("A", "game-a.exe", 1), ("B", "game-b.exe", 2)].map(|(name, program, id)| {
        let mut game = profile(name, program, id);
        game.automation_rules.only_in_front = true;
        game.automation_rules.wait_before_switching = name == "A";
        game
    });
    engine.update_profiles(games.into());
    (backend, engine)
}

const MOMENT: Duration = Duration::from_secs(1);

#[tokio::test(start_paused = true)]
async fn a_game_that_waits_ignores_a_short_change_of_window_in_both_directions() {
    let directory = tempdir().unwrap();
    let (backend, mut engine) = first_one_waits(directory.path());
    let (game, elsewhere) = (InFront::Process(1), InFront::Other);

    // The first time counts at once.
    engine.reconcile(both_running(game)).await;
    assert_eq!(backend.screen(), "A");

    // Each short visit starts the wait again.
    for _ in 0..5 {
        engine.reconcile(both_running(elsewhere)).await;
        tokio::time::advance(MOMENT).await;
        assert!(!engine.wait_is_over(elsewhere));
        engine.reconcile(both_running(game)).await;
        tokio::time::advance(MOMENT).await;
    }
    assert_eq!(backend.operations().len(), 2, "one snapshot, one switch");

    engine.reconcile(both_running(elsewhere)).await;
    tokio::time::advance(WINDOW_WAIT).await;
    assert!(engine.wait_is_over(elsewhere));
    engine.reconcile(both_running(elsewhere)).await;
    assert_eq!(backend.screen(), "desktop");
    assert!(!engine.wait_is_over(elsewhere));

    engine.reconcile(both_running(game)).await;
    tokio::time::advance(MOMENT).await;
    engine.reconcile(both_running(elsewhere)).await;
    tokio::time::advance(WINDOW_WAIT).await;
    engine.reconcile(both_running(elsewhere)).await;
    assert_eq!(backend.screen(), "desktop");

    engine.reconcile(both_running(game)).await;
    assert_eq!(backend.screen(), "desktop");
    tokio::time::advance(WINDOW_WAIT).await;
    assert!(engine.wait_is_over(game));
    engine.reconcile(both_running(game)).await;
    assert_eq!(backend.screen(), "A");
    assert!(!engine.wait_is_over(game));
}

#[tokio::test(start_paused = true)]
async fn a_game_that_waits_gives_the_desktop_back_at_once_when_it_closes_and_starts_at_once() {
    let directory = tempdir().unwrap();
    let (backend, mut engine) = first_one_waits(directory.path());
    let nothing = || ProcessSnapshot::empty().with_in_front(InFront::Other);

    for _ in 0..2 {
        engine.reconcile(both_running(InFront::Process(1))).await;
        assert_eq!(backend.screen(), "A");
        engine.reconcile(both_running(InFront::Other)).await;
        assert_eq!(backend.screen(), "A");
        engine.reconcile(nothing()).await;
        assert_eq!(backend.screen(), "desktop");
        assert!(!engine.wait_is_over(InFront::Other));
    }
}

#[tokio::test(start_paused = true)]
async fn going_straight_to_another_game_does_not_wait() {
    let directory = tempdir().unwrap();
    let (backend, mut engine) = first_one_waits(directory.path());

    engine.reconcile(both_running(InFront::Process(1))).await;
    engine.reconcile(both_running(InFront::Process(2))).await;

    assert_eq!(backend.screen(), "B");
    // The desktop came back in between, so the second game never took "A" for it.
    assert!(!backend.operations().contains(&"snapshot:A".to_owned()));
}

#[tokio::test(start_paused = true)]
async fn a_wait_goes_on_while_it_is_unclear_what_is_in_front() {
    let directory = tempdir().unwrap();
    let (backend, mut engine) = first_one_waits(directory.path());
    engine.reconcile(both_running(InFront::Process(1))).await;
    engine.reconcile(both_running(InFront::Other)).await;
    engine.reconcile(both_running(InFront::Unclear)).await;
    tokio::time::advance(WINDOW_WAIT).await;

    // Nothing can be decided yet, so nobody has to look at it again and again.
    assert!(!engine.wait_is_over(InFront::Unclear));
    engine.reconcile(both_running(InFront::Unclear)).await;
    assert_eq!(backend.screen(), "A");

    engine.reconcile(both_running(InFront::Other)).await;
    assert_eq!(backend.screen(), "desktop");
}

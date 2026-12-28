#![cfg(target_os = "linux")]
mod support;

use serde_json::{Value, json};
use std::{fs, os::unix::fs::PermissionsExt, time::Duration};
use stretchedx_lib::{
    backend::{DisplayBackend, plasma::Plasma},
    storage::RecoveryJournal,
    switching::switch,
};
use tempfile::TempDir;
use uuid::Uuid;

fn output(name: &str, priority: u32) -> Value {
    json!({"name":name,"id":priority+1,"enabled":priority!=0,"connected":true,
        "pos":{"x":if priority==2 {2048} else {0},"y":0},"scale":1.25,"rotation":1,
        "priority":priority,"clones":[],"replicationSource":0,"preferredModes":["1"],
        "currentModeId":"1","modes":[
        {"id":"1","size":{"width":2560,"height":1440},"refreshRate":143.985},
        {"id":"2","size":{"width":1920,"height":1440},"refreshRate":240.0},
        {"id":"3","size":{"width":1920,"height":1440},"refreshRate":120.0}]})
}

struct Lab(TempDir);
impl Lab {
    fn new() -> Self {
        let lab = Self(tempfile::tempdir().unwrap());
        lab.write(&[output("DP-1", 1)]);
        lab.identity("DP-1", 1);
        lab.script(
            r#"if [ "$1" = --json ]; then cat state; exit; fi
test -s recovery.json || exit 1
echo "$@" >> calls
mode=${1##*.}
sed -i "0,/\"currentModeId\":\"[0-9]*\"/s//\"currentModeId\":\"$mode\"/" state
test ! -e fail"#,
        );
        lab
    }
    fn write(&self, outputs: &[Value]) {
        fs::write(
            self.0.path().join("state"),
            json!({"outputs":outputs}).to_string(),
        )
        .unwrap();
    }
    fn identity(&self, name: &str, serial: u8) {
        let path = self.0.path().join(format!("card0-{name}"));
        fs::create_dir_all(&path).unwrap();
        let mut data = [0u8; 128];
        data[..8].copy_from_slice(&[0, 255, 255, 255, 255, 255, 255, 0]);
        data[12] = serial;
        data[127] = data.iter().fold(0u8, |sum, b| sum.wrapping_sub(*b));
        fs::write(path.join("edid"), data).unwrap();
    }
    fn script(&self, code: &str) {
        let path = self.0.path().join("doctor");
        fs::write(
            &path,
            format!("#!/bin/sh\ncd \"$(dirname \"$0\")\"\n{code}\n"),
        )
        .unwrap();
        fs::set_permissions(path, fs::Permissions::from_mode(0o755)).unwrap();
    }
    fn backend(&self) -> Plasma {
        Plasma::new(
            self.0.path().join("doctor"),
            self.0.path().into(),
            Duration::from_secs(1),
        )
    }
    fn journal(&self) -> RecoveryJournal {
        RecoveryJournal::new(self.0.path().join("recovery.json"))
    }
    async fn game(&self) -> stretchedx_lib::domain::GameProfile {
        let mut game = support::profile(Uuid::new_v4(), "game");
        game.target_display_id = self.backend().list_displays().await.unwrap()[0].id.clone();
        game
    }
}

#[tokio::test]
async fn a_mode_change_is_journalled_verified_and_reversible_across_restarts() {
    let lab = Lab::new();
    let mut second = output("DP-2", 2);
    second["rotation"] = json!(2);
    lab.write(&[output("DP-1", 1), second, output("DP-3", 0)]);
    lab.identity("DP-2", 2);
    lab.identity("DP-3", 3);
    let backend = lab.backend();
    let displays = backend.list_displays().await.unwrap();
    assert_eq!(displays.len(), 2);
    assert_eq!(displays[0].current_mode.refresh_rate_millihertz, 143985);
    let game = lab.game().await;
    let journal = lab.journal();
    let first = switch(&backend, &journal, &game, &[]).await.unwrap();
    let mut next = game.clone();
    next.display_settings.refresh_rate_millihertz = Some(120000);
    switch(&backend, &journal, &next, &[&first]).await.unwrap();
    let saved = journal.load().unwrap().unwrap();
    lab.backend().restore(&saved).await.unwrap();
    lab.backend().restore(&saved).await.unwrap();
    assert_eq!(
        fs::read_to_string(lab.0.path().join("calls")).unwrap(),
        "output.DP-1.mode.2\noutput.DP-1.mode.3\noutput.DP-1.mode.1\n"
    );
}

#[tokio::test]
async fn replacement_monitors_and_manual_repairs_are_never_overwritten() {
    let lab = Lab::new();
    let backend = lab.backend();
    let game = lab.game().await;
    let saved = backend.snapshot(&game).await.unwrap();
    lab.identity("DP-1", 2);
    assert!(backend.apply(&game, &saved).await.is_err());
    assert!(backend.restore(&saved).await.is_err());
    lab.identity("DP-1", 1);
    let mut repaired = output("DP-1", 1);
    repaired["currentModeId"] = json!("3");
    lab.write(&[repaired]);
    assert_eq!(
        backend.restore(&saved).await.unwrap_err().code(),
        "desktop_repaired"
    );
    assert!(!lab.0.path().join("calls").exists());
    lab.write(&[output("DP-1", 1), output("DP-2", 2)]);
    lab.identity("DP-2", 1);
    assert!(backend.list_displays().await.is_err());
}

#[tokio::test]
async fn a_failed_write_is_rolled_back_and_a_stalled_probe_is_bounded() {
    let lab = Lab::new();
    let game = lab.game().await;
    fs::write(lab.0.path().join("fail"), "").unwrap();
    assert!(
        switch(&lab.backend(), &lab.journal(), &game, &[])
            .await
            .is_err()
    );
    assert_eq!(
        lab.backend().list_displays().await.unwrap()[0]
            .current_mode
            .refresh_rate_millihertz,
        143985
    );
    lab.script("exec sleep 30");
    tokio::time::timeout(Duration::from_secs(3), async {
        assert!(lab.backend().list_displays().await.is_err())
    })
    .await
    .unwrap();
}

use std::sync::Arc;
use stretchedx_lib::{
    app::{AppPaths, AppService, BackendDescriptor, BackendKind, NoopEventSink},
    backend::choice::{Choice, Way},
};

impl Lab {
    async fn restart(&self, in_plasma: bool) -> AppService {
        let standard = Way::new(
            Arc::new(support::gamescope(vec![])),
            BackendDescriptor::test("Gamescope"),
        )
        .await
        .unwrap();
        let alternative = if in_plasma {
            Some(
                Way::new(
                    Arc::new(self.backend()),
                    BackendDescriptor {
                        kind: BackendKind::Plasma,
                        name: "Plasma".into(),
                    },
                )
                .await
                .unwrap(),
            )
        } else {
            None
        };
        let app = AppService::with_choice(
            AppPaths::in_directory(self.0.path()),
            Choice::new(standard, alternative),
            Arc::new(NoopEventSink),
        )
        .await
        .unwrap();
        app.recover_at_startup().await;
        app
    }
}

#[tokio::test]
async fn another_session_defers_recovery_and_reconnection_allows_retry_even_with_switching_off() {
    let lab = Lab::new();
    let game = lab.game().await;
    switch(&lab.backend(), &lab.journal(), &game, &[])
        .await
        .unwrap();
    fs::write(
        lab.0.path().join("settings.json"),
        r#"{"switchDesktop":true}"#,
    )
    .unwrap();
    let other = lab.restart(false).await;
    let status = other.get_status().await;
    assert!(status.launch_only() && status.automation_paused && !status.does_not_fit);
    assert!(other.forget_saved_desktop().await.is_err());
    other.shutdown().await.unwrap();
    assert!(lab.journal().load().unwrap().is_some());
    lab.identity("DP-1", 2);
    let app = lab.restart(true).await;
    assert!(app.get_status().await.launch_only());
    assert!(app.restore_desktop().await.is_err());
    lab.identity("DP-1", 1);
    app.restore_desktop().await.unwrap();
    assert!(lab.journal().load().unwrap().is_none());
    assert!(app.get_status().await.launch_only());
    assert_eq!(
        lab.backend().list_displays().await.unwrap()[0]
            .current_mode
            .refresh_rate_millihertz,
        143985
    );
}

#[tokio::test]
async fn restarting_uses_fresh_mode_ids_and_clears_an_already_restored_journal() {
    let lab = Lab::new();
    let game = lab.game().await;
    let saved = switch(&lab.backend(), &lab.journal(), &game, &[])
        .await
        .unwrap();
    let mut renumbered = output("DP-1", 1);
    renumbered["modes"][0]["id"] = json!("7");
    renumbered["currentModeId"] = json!("2");
    lab.write(&[renumbered]);
    lab.restart(true).await;
    assert!(lab.journal().load().unwrap().is_none());
    lab.journal().write(&saved).unwrap();
    lab.restart(true).await;
    assert!(lab.journal().load().unwrap().is_none());
    assert_eq!(
        fs::read_to_string(lab.0.path().join("calls")).unwrap(),
        "output.DP-1.mode.2\noutput.DP-1.mode.7\n"
    );
}

#[tokio::test]
async fn only_a_player_decision_can_replace_or_keep_a_repaired_mode() {
    for replace in [false, true] {
        let lab = Lab::new();
        let game = lab.game().await;
        switch(&lab.backend(), &lab.journal(), &game, &[])
            .await
            .unwrap();
        let mut repaired = output("DP-1", 1);
        repaired["currentModeId"] = json!("3");
        lab.write(&[repaired]);
        let app = lab.restart(true).await;
        assert!(app.restore_desktop().await.is_err());
        assert!(lab.journal().load().unwrap().is_some());
        if replace {
            app.replace_repaired_desktop().await.unwrap();
        } else {
            app.forget_saved_desktop().await.unwrap();
        }
        assert!(lab.journal().load().unwrap().is_none());
        assert_eq!(
            lab.backend().list_displays().await.unwrap()[0]
                .current_mode
                .refresh_rate_millihertz,
            if replace { 143985 } else { 120000 }
        );
    }
}

#[tokio::test]
async fn confirming_a_repair_only_changes_the_game_monitor() {
    let lab = Lab::new();
    lab.identity("DP-2", 2);
    lab.write(&[output("DP-1", 1), output("DP-2", 2)]);
    let game = lab.game().await;
    switch(&lab.backend(), &lab.journal(), &game, &[])
        .await
        .unwrap();
    let mut first = output("DP-1", 1);
    first["currentModeId"] = json!("2");
    let mut neighbour = output("DP-2", 2);
    neighbour["currentModeId"] = json!("3");
    neighbour["scale"] = json!(1.5);
    lab.write(&[first, neighbour]);
    let app = lab.restart(true).await;
    assert_eq!(
        app.get_status().await.recovery_issue,
        Some(stretchedx_lib::backend::choice::RecoveryIssue::Repaired)
    );
    app.replace_repaired_desktop().await.unwrap();
    let displays = lab.backend().list_displays().await.unwrap();
    assert_eq!(displays[1].current_mode.refresh_rate_millihertz, 120000);
    assert_eq!(
        fs::read_to_string(lab.0.path().join("calls")).unwrap(),
        "output.DP-1.mode.2\noutput.DP-1.mode.1\n"
    );
}

#[tokio::test]
async fn invalid_reports_and_unsupported_layouts_never_reach_a_write() {
    let lab = Lab::new();
    let game = lab.game().await;
    for (field, bad) in [
        ("currentModeId", json!("99")),
        ("rotation", json!(0)),
        ("scale", json!(0)),
        ("clones", json!([2])),
        ("priority", json!(0)),
        ("replicationSource", json!(1)),
    ] {
        let mut monitor = output("DP-1", 1);
        monitor[field] = bad;
        lab.write(&[monitor]);
        assert!(lab.backend().snapshot(&game).await.is_err());
    }
    lab.script("echo invalid");
    assert!(lab.backend().list_displays().await.is_err());
    assert!(!lab.0.path().join("calls").exists());
}

#[tokio::test]
async fn a_cancelled_test_and_a_pause_put_back_the_original_mode() {
    use stretchedx_lib::settings::Pause;
    let lab = Lab::new();
    fs::write(
        lab.0.path().join("settings.json"),
        r#"{"switchPlasma":true}"#,
    )
    .unwrap();
    let game = lab.game().await;
    let app = lab.restart(true).await;
    app.save_profile(game.clone()).await.unwrap();
    app.test_profile(game.id).await.unwrap();
    app.revert_test().await.unwrap();
    app.test_profile(game.id).await.unwrap();
    app.set_pause(Some(Pause::Indefinite)).await.unwrap();
    assert!(lab.journal().load().unwrap().is_none());
    assert_eq!(
        lab.backend().list_displays().await.unwrap()[0]
            .current_mode
            .refresh_rate_millihertz,
        143985
    );
    app.shutdown().await.unwrap();
}

#[tokio::test]
async fn game_exit_and_shutdown_both_restore_the_desktop() {
    for quit in [false, true] {
        let lab = Lab::new();
        fs::write(
            lab.0.path().join("settings.json"),
            r#"{"switchPlasma":true,"watcherPollIntervalMs":100}"#,
        )
        .unwrap();
        let game = lab.game().await;
        let app = lab.restart(true).await;
        app.save_profile(game.clone()).await.unwrap();
        let source = Arc::new(support::BusySource::default());
        source.start("game");
        app.start_automation(source.clone()).await.unwrap();
        let wait = async |active: bool| {
            tokio::time::timeout(Duration::from_secs(5), async {
                while app.get_status().await.active_profile_ids.contains(&game.id) != active {
                    tokio::time::sleep(Duration::from_millis(20)).await;
                }
            })
            .await
            .unwrap();
        };
        wait(true).await;
        if !quit {
            source.stop("game");
            wait(false).await;
        }
        app.shutdown().await.unwrap();
        assert!(lab.journal().load().unwrap().is_none());
        assert_eq!(
            lab.backend().list_displays().await.unwrap()[0]
                .current_mode
                .refresh_rate_millihertz,
            143985
        );
    }
}

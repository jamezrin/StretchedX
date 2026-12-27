//! Updates on the settings page.

mod support;

use std::sync::{
    Arc, Mutex,
    atomic::{AtomicUsize, Ordering},
};

use gpui::TestAppContext;
use stretchedx_lib::{
    error::AppError,
    ui::model::{Command, System, Updates},
    update::{Change, ChangeKind, Notes, Program, Release, Update},
};
use support::{
    FakeBackend, profile,
    screen::{Screen, View, open, open_with},
};
use tempfile::TempDir;
use uuid::Uuid;

fn release() -> Release {
    Release {
        version: "9.8.7".into(),
        page: "https://example.com/9.8.7".into(),
        notes: Notes {
            description: Some("Hello.".into()),
            changes: vec![
                Change {
                    kind: ChangeKind::Fixed,
                    text: "A fix.".into(),
                },
                Change {
                    kind: ChangeKind::New,
                    text: "A feature.".into(),
                },
            ],
        },
        program: Program {
            url: String::new(),
            size: 0,
            sha256: String::new(),
        },
        prerelease: false,
    }
}

type Answers<T> = Arc<Mutex<Vec<Result<T, AppError>>>>;

/// What GitHub says each time it is asked, and how often it was.
struct GitHub {
    looks: Arc<AtomicUsize>,
    system: System,
}

fn github(
    looks: Vec<Result<Option<Release>, AppError>>,
    downloads: Vec<Result<(), AppError>>,
) -> GitHub {
    let asked = Arc::new(AtomicUsize::new(0));
    let count = asked.clone();
    let looks: Answers<Option<Release>> = Arc::new(Mutex::new(looks));
    let downloads: Answers<()> = Arc::new(Mutex::new(downloads));
    let updates = Updates {
        look: Arc::new(move |_| {
            count.fetch_add(1, Ordering::Relaxed);
            looks.lock().unwrap().remove(0)
        }),
        download: Arc::new(move |_| downloads.lock().unwrap().remove(0)),
    };
    GitHub {
        looks: asked,
        system: System {
            updates: Some(updates),
            ..support::system()
        },
    }
}

fn offline() -> AppError {
    AppError::backend("update_unreachable", "No route to host.", None)
}

async fn settings(screen: &Screen, cx: &mut TestAppContext) -> View {
    let mut view = screen.window(cx);
    view.cx.update(|window, _| window.activate_window());
    view.press("settings");
    view
}

#[gpui::test]
async fn an_update_is_found_downloaded_and_started(cx: &mut TestAppContext) {
    let github = github(vec![Ok(Some(release()))], vec![Ok(())]);
    let screen = open_with(github.system, FakeBackend::default(), Vec::new(), cx).await;
    let mut view = settings(&screen, cx).await;
    assert!(!view.has("update-available") && !view.says("9.8.7"));
    assert_eq!(github.looks.load(Ordering::Relaxed), 0);

    view.press("check-updates");
    let mut view = screen.see(cx, |view| view.has("download-update")).await;
    assert!(view.says_exactly("Version 9.8.7 is available."));
    let labels = view.all("Label");
    let place = |text: &str| labels.iter().position(|label| label == text).unwrap();
    assert!(place("Hello.") < place("New"));
    assert!(place("New") < place("A feature."));
    assert!(place("A feature.") < place("Fixed"));
    assert!(place("Fixed") < place("A fix."));
    assert!(view.has("update-available"));

    view.press("download-update");
    let mut view = screen.see(cx, |view| view.has("restart")).await;
    assert!(view.says("Version 9.8.7 is ready."));

    view.press("restart");
    screen
        .wait(cx, |_| screen.service.shutdown_complete())
        .await;
}

#[gpui::test]
async fn the_page_of_a_release_opens(cx: &mut TestAppContext) {
    let github = github(vec![Ok(Some(release()))], Vec::new());
    let screen = open_with(github.system, FakeBackend::default(), Vec::new(), cx).await;
    settings(&screen, cx).await.press("check-updates");
    let mut view = screen.see(cx, |view| view.has("release-page")).await;

    view.press("release-page");

    assert_eq!(
        cx.opened_url().as_deref(),
        Some("https://example.com/9.8.7")
    );
}

#[gpui::test]
async fn the_newest_version_says_so(cx: &mut TestAppContext) {
    let github = github(vec![Ok(None)], Vec::new());
    let screen = open_with(github.system, FakeBackend::default(), Vec::new(), cx).await;

    settings(&screen, cx).await.press("check-updates");

    let mut view = screen
        .see(cx, |view| view.says_exactly("You have the newest version."))
        .await;
    assert!(!view.has("update-available"));
}

#[gpui::test]
async fn a_failed_check_or_download_can_be_tried_again(cx: &mut TestAppContext) {
    let github = github(
        vec![Err(offline()), Ok(Some(release()))],
        vec![Err(offline()), Ok(())],
    );
    let screen = open_with(github.system, FakeBackend::default(), Vec::new(), cx).await;

    settings(&screen, cx).await.press("check-updates");
    let mut view = screen.see(cx, |view| view.has("problem")).await;
    assert!(view.the("Alert").contains("couldn’t reach GitHub"));
    assert!(!view.says("No route to host"));

    view.press("check-updates");
    let mut view = screen.see(cx, |view| view.has("download-update")).await;
    assert!(!view.has("problem"));

    view.press("download-update");
    let mut view = screen.see(cx, |view| view.has("problem")).await;
    view.press("download-update");
    let mut view = screen.see(cx, |view| view.has("restart")).await;
    assert!(!view.has("problem"));
}

#[gpui::test]
async fn a_restart_waits_for_the_game(cx: &mut TestAppContext) {
    let game = profile(Uuid::new_v4(), "RustClient.exe");
    let github = github(vec![Ok(Some(release()))], vec![Ok(())]);
    let screen = open_with(github.system, FakeBackend::default(), vec![game], cx).await;
    screen
        .model
        .update(cx, |model, cx| model.look_for_update(cx));
    let found = |model: &stretchedx_lib::ui::model::Model| model.update_state().release().is_some();
    screen.until(cx, found).await;
    screen
        .model
        .update(cx, |model, cx| model.download_update(cx));
    screen
        .until(cx, |model| matches!(model.update_state(), Update::Ready(_)))
        .await;
    screen.watch();
    screen.programs.start("RustClient.exe");
    screen.until(cx, |model| !model.can_restart()).await;
    let mut view = settings(&screen, cx).await;
    assert!(view.says("once your game is closed"));

    view.press("restart");
    cx.run_until_parked();
    assert!(!screen.service.shutdown_complete());

    screen.send(Command::Restore, cx);
    screen.until(cx, |model| model.can_restart()).await;
    screen.window(cx).press("restart");
    screen
        .wait(cx, |_| screen.service.shutdown_complete())
        .await;
}

#[gpui::test]
async fn the_app_only_looks_by_itself_for_those_who_want_that(cx: &mut TestAppContext) {
    let first = github(vec![Ok(None)], Vec::new());
    let screen = open_with(first.system, FakeBackend::default(), Vec::new(), cx).await;
    let mut view = settings(&screen, cx).await;
    assert_eq!(first.looks.load(Ordering::Relaxed), 0);

    view.press("look-for-updates");
    let mut view = screen
        .see(cx, |view| view.says_exactly("You have the newest version."))
        .await;
    screen.until(cx, |model| !model.saving()).await;
    let file = screen.folder.path().join("settings.json");
    assert!(
        std::fs::read_to_string(file)
            .unwrap()
            .contains("\"lookForUpdates\": true")
    );

    // Only once a day, whatever else happens.
    view.press("look-for-updates");
    view.press("look-for-updates");
    screen.until(cx, |model| !model.saving()).await;
    assert_eq!(first.looks.load(Ordering::Relaxed), 1);
}

#[gpui::test]
async fn a_check_nobody_asked_for_fails_quietly(cx: &mut TestAppContext) {
    let folder = TempDir::new().unwrap();
    std::fs::write(
        folder.path().join("settings.json"),
        r#"{"watcherPollIntervalMs": 100, "lookForUpdates": true}"#,
    )
    .unwrap();
    let github = github(vec![Err(offline())], Vec::new());
    let backend = FakeBackend::default();
    let screen = support::screen::open_app(folder, github.system, backend, Vec::new(), 0, cx).await;

    screen.until(cx, |model| !model.problems().is_empty()).await;

    assert!(!screen.window(cx).has("problem"));
    assert_eq!(github.looks.load(Ordering::Relaxed), 1);
}

#[gpui::test]
async fn a_program_that_cannot_update_itself_does_not_offer_it(cx: &mut TestAppContext) {
    let screen = open(FakeBackend::default(), Vec::new(), cx).await;

    let mut view = settings(&screen, cx).await;

    assert!(!view.has("check-updates") && !view.has("look-for-updates"));
}

#[gpui::test]
async fn pre_releases_are_only_looked_for_when_the_switch_is_on(cx: &mut TestAppContext) {
    let asked = Arc::new(Mutex::new(Vec::new()));
    let told = asked.clone();
    let updates = Updates {
        look: Arc::new(move |prereleases| {
            told.lock().unwrap().push(prereleases);
            Ok(prereleases.then(|| Release {
                prerelease: true,
                ..release()
            }))
        }),
        download: Arc::new(|_| Err(AppError::validation("update_replaced", "gone"))),
    };
    let system = System {
        updates: Some(updates),
        ..support::system()
    };
    let screen = open_with(system, FakeBackend::default(), Vec::new(), cx).await;
    settings(&screen, cx).await.press("check-updates");
    let mut view = screen
        .see(cx, |view| view.says_exactly("You have the newest version."))
        .await;

    // What was said before is no answer any more.
    view.press("prereleases");
    let mut view = screen
        .see(cx, |view| !view.says("You have the newest version."))
        .await;
    view.press("check-updates");
    let mut view = screen.see(cx, |view| view.has("download-update")).await;
    assert!(view.says_exactly("Pre-release 9.8.7 is available."));
    assert_eq!(*asked.lock().unwrap(), [false, true]);
    screen.until(cx, |model| !model.saving()).await;
    let file = std::fs::read_to_string(screen.folder.path().join("settings.json")).unwrap();
    assert!(file.contains("\"prereleases\": true"));

    // It cannot be downloaded any more, so the next step is to look again.
    view.press("download-update");
    let mut view = screen.see(cx, |view| view.has("problem")).await;
    assert!(view.the("Alert").contains("Check for updates again"));
    view.press("check-updates");
    let mut view = screen.see(cx, |view| view.has("download-update")).await;

    view.press("prereleases");
    let mut view = screen.see(cx, |view| view.has("check-updates")).await;
    assert!(!view.has("update-available"));
}

#[gpui::test]
async fn an_answer_from_before_the_switch_was_used_does_not_count(cx: &mut TestAppContext) {
    let (answer, answers) = std::sync::mpsc::channel::<()>();
    let answers = Mutex::new(answers);
    let updates = Updates {
        look: Arc::new(move |prereleases| {
            if prereleases {
                let _ = answers.lock().unwrap().recv();
            }
            Ok(prereleases.then(release))
        }),
        download: Arc::new(|_| Ok(())),
    };
    let system = System {
        updates: Some(updates),
        ..support::system()
    };
    let screen = open_with(system, FakeBackend::default(), Vec::new(), cx).await;
    let mut view = settings(&screen, cx).await;
    view.press("prereleases");
    view.press("check-updates");
    view.press("prereleases");
    answer.send(()).unwrap();

    screen
        .until(cx, |model| *model.update_state() == Update::None)
        .await;
}

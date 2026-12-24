//! Wording for system notifications, which are the only feedback while the window is hidden.

use crate::{app::AppEvent, automation::AutomationEvent, error::ErrorCategory};

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Notice {
    pub title: String,
    pub body: String,
}

/// Returns the notification an event deserves, or `None` when it is routine.
pub fn for_event(event: &AppEvent, game: Option<&str>) -> Option<Notice> {
    let (title, body) = match event {
        AppEvent::Automation(payload) => match payload.event {
            AutomationEvent::ApplyFailed { .. } => (
                format!("Couldn't switch for {}", game.unwrap_or("your game")),
                "Your display has its normal settings. Open Stretched X to see what went wrong.",
            ),
            AutomationEvent::Applied { .. }
            | AutomationEvent::Restored { .. }
            | AutomationEvent::Critical { .. } => return None,
        },
        AppEvent::Critical(error) if error.category == ErrorCategory::Storage => (
            "Stretched X had a problem with its saved data".to_owned(),
            "Open Stretched X to see what was affected.",
        ),
        AppEvent::Critical(error) if error.code().starts_with("process_") => (
            "Stretched X can't see which games are running".to_owned(),
            "It keeps trying, and switches your display again as soon as it can.",
        ),
        AppEvent::Critical(_) => (
            "Automatic switching has stopped".to_owned(),
            "Something went wrong with your display. Open Stretched X and restore your desktop to start it again.",
        ),
        AppEvent::DesktopRecovered => (
            "Your desktop is back to normal".to_owned(),
            "Stretched X closed while a game profile was active, so it restored your display.",
        ),
        AppEvent::Status(_) | AppEvent::TestCountdown(_) => return None,
    };
    Some(Notice {
        title,
        body: body.to_owned(),
    })
}

#[cfg(test)]
mod tests {
    use std::collections::BTreeSet;

    use uuid::Uuid;

    use super::for_event;
    use crate::{
        app::{AppEvent, AutomationEventPayload},
        automation::AutomationEvent,
        error::AppError,
    };

    fn automation(event: AutomationEvent) -> AppEvent {
        AppEvent::Automation(AutomationEventPayload { event })
    }

    #[test]
    fn a_failed_switch_names_the_game() {
        let event = automation(AutomationEvent::ApplyFailed {
            profile_id: Uuid::nil(),
            error: AppError::backend("display_failed", "SetDisplayConfig status 87", Some(87)),
        });

        let notice = for_event(&event, Some("Rust")).unwrap();
        assert_eq!(notice.title, "Couldn't switch for Rust");
        assert!(!notice.body.contains("87"));
        assert_eq!(
            for_event(&event, None).unwrap().title,
            "Couldn't switch for your game"
        );
    }

    #[test]
    fn a_critical_display_error_asks_the_user_to_open_the_app() {
        let event = AppEvent::Critical(AppError::recovery("restore_failed", "status 5"));

        let notice = for_event(&event, None).unwrap();
        assert_eq!(notice.title, "Automatic switching has stopped");
        assert!(
            notice
                .body
                .contains("restore your desktop to start it again")
        );
        assert!(!notice.body.contains("status 5"));
    }

    #[test]
    fn a_failing_process_list_is_not_described_as_a_display_problem() {
        for code in ["process_list_failed", "process_source_task_failed"] {
            let event = AppEvent::Critical(AppError::backend(code, "status 5", Some(5)));

            let notice = for_event(&event, None).unwrap();
            assert_eq!(
                notice.title,
                "Stretched X can't see which games are running"
            );
            assert!(notice.body.contains("keeps trying"));
        }
    }

    #[test]
    fn a_damaged_settings_file_is_not_described_as_a_display_problem() {
        let event = AppEvent::Critical(AppError::storage("invalid_settings_document", "line 1"));

        assert_eq!(
            for_event(&event, None).unwrap().title,
            "Stretched X had a problem with its saved data"
        );
    }

    #[test]
    fn a_recovered_desktop_is_explained() {
        assert_eq!(
            for_event(&AppEvent::DesktopRecovered, None).unwrap().title,
            "Your desktop is back to normal"
        );
    }

    #[test]
    fn routine_events_stay_silent() {
        let applied = automation(AutomationEvent::Applied {
            profile_id: Uuid::nil(),
            process_ids: BTreeSet::from([7]),
        });
        // The same failure also arrives as a critical event, which is the one that notifies.
        let critical = automation(AutomationEvent::Critical {
            profile_id: None,
            error: AppError::recovery("restore_failed", "status 5"),
        });

        assert_eq!(for_event(&applied, Some("Rust")), None);
        assert_eq!(for_event(&critical, Some("Rust")), None);
    }
}

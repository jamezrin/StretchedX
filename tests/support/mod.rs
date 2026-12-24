//! A display that only remembers what it was asked to do, and what tests need around it.
#![allow(dead_code, reason = "each test file uses a part of this")]

use std::sync::{
    Arc, Mutex,
    atomic::{AtomicBool, Ordering},
};

use async_trait::async_trait;
use chrono::Utc;
use serde_json::json;
use stretchedx_lib::{
    backend::DisplayBackend,
    domain::{
        AutomationRules, BackendCapabilities, Display, DisplayMode, DisplaySettings,
        DisplaySnapshot, ExecutableMatcher, Game, GameProfile, Resolution, SCHEMA_VERSION,
        ScalingMode,
    },
    error::AppError,
};
use uuid::Uuid;

#[derive(Clone, Default)]
pub struct FakeBackend {
    pub calls: Arc<Mutex<Vec<String>>>,
    pub fail_apply: Arc<AtomicBool>,
    pub fail_restore: Arc<AtomicBool>,
    pub capabilities: Option<BackendCapabilities>,
    pub displays: Option<Arc<Mutex<Vec<Display>>>>,
}

impl FakeBackend {
    pub fn with_displays(displays: Vec<Display>) -> Self {
        Self {
            displays: Some(Arc::new(Mutex::new(displays))),
            ..Self::default()
        }
    }

    pub fn calls(&self) -> Vec<String> {
        self.calls.lock().unwrap().clone()
    }

    pub fn count(&self, call: &str) -> usize {
        self.calls().iter().filter(|made| *made == call).count()
    }

    pub fn fail_restore(&self) {
        self.fail_restore.store(true, Ordering::Release);
    }

    pub fn allow_restore(&self) {
        self.fail_restore.store(false, Ordering::Release);
    }
}

#[async_trait]
impl DisplayBackend for FakeBackend {
    async fn capabilities(&self) -> Result<BackendCapabilities, AppError> {
        Ok(self
            .capabilities
            .clone()
            .unwrap_or_else(BackendCapabilities::all))
    }

    async fn list_displays(&self) -> Result<Vec<Display>, AppError> {
        if let Some(displays) = &self.displays {
            return Ok(displays.lock().unwrap().clone());
        }
        Ok(vec![Display {
            id: "display-1".into(),
            name: "Test Display".into(),
            native_resolution: Resolution::new(2560, 1440)?,
            current_mode: DisplayMode::new(Resolution::new(2560, 1440)?, 240_000)?,
            available_modes: vec![DisplayMode::new(Resolution::new(2560, 1440)?, 240_000)?],
            primary: true,
        }])
    }

    async fn snapshot(&self) -> Result<DisplaySnapshot, AppError> {
        self.calls.lock().unwrap().push("snapshot".into());
        Ok(snapshot("Desktop before Stretched X"))
    }

    async fn apply(&self, profile: &GameProfile) -> Result<(), AppError> {
        self.calls
            .lock()
            .unwrap()
            .push(format!("apply:{}", profile.id));
        if self.fail_apply.load(Ordering::Acquire) {
            return Err(AppError::backend(
                "fake_apply_failed",
                "The fake apply failed.",
                None,
            ));
        }
        Ok(())
    }

    async fn restore(&self, snapshot: &DisplaySnapshot) -> Result<(), AppError> {
        self.calls
            .lock()
            .unwrap()
            .push(format!("restore:{}", snapshot.summary));
        if self.fail_restore.load(Ordering::Acquire) {
            return Err(AppError::backend(
                "fake_restore_failed",
                "The fake restore failed.",
                None,
            ));
        }
        Ok(())
    }
}

pub fn snapshot(summary: &str) -> DisplaySnapshot {
    DisplaySnapshot {
        schema_version: SCHEMA_VERSION,
        backend_id: "fake".into(),
        captured_at: Utc::now(),
        payload: json!({ "mode": "desktop" }),
        summary: summary.into(),
    }
}

pub fn profile(id: Uuid, executable: &str) -> GameProfile {
    GameProfile {
        schema_version: SCHEMA_VERSION,
        id,
        game: Game {
            id,
            name: "Example Game".into(),
            steam_app_id: Some(252_490),
            executable_matchers: vec![ExecutableMatcher {
                executable_name: executable.into(),
            }],
            artwork: None,
        },
        target_display_id: "display-1".into(),
        display_settings: DisplaySettings {
            game_resolution: Resolution::new(1920, 1440).unwrap(),
            output_resolution: Resolution::new(2560, 1440).unwrap(),
            refresh_rate_millihertz: Some(240_000),
            scaling_mode: ScalingMode::Stretch,
            fullscreen: true,
        },
        automation_rules: AutomationRules {
            apply_on_process_start: true,
            restore_on_final_process_exit: true,
        },
        enabled: true,
    }
}

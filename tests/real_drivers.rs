//! Changes the real screen, so it only runs when it is asked for:
//! `cargo test --test real_drivers -- --ignored --nocapture --test-threads=1`
#![cfg(windows)]

mod support;

use std::{
    sync::{Arc, Mutex},
    thread::sleep,
    time::Duration,
};

use stretchedx_lib::{
    backend::{
        DisplayBackend,
        scaling::ScaledBackend,
        sizes::SizedBackend,
        vibrance::VibranceBackend,
        windows::{WindowsDisplayBackend, scaling_drivers, size_drivers, vibrance_drivers},
    },
    domain::{GpuVendor, ScalingMode},
    rules::shapes::largest_with,
};
use support::profile;
use tokio::sync::Mutex as AsyncMutex;
use uuid::Uuid;

/// How long to look at each stretched picture.
const LOOK: Duration = Duration::from_secs(5);
/// Serializes tests that touch the real display so they cannot race each other.
static REAL_SCREEN: AsyncMutex<()> = AsyncMutex::const_new(());

#[tokio::test]
#[ignore = "changes the real screen for some seconds"]
async fn the_real_drivers_stretch_and_are_put_back() {
    let _screen = REAL_SCREEN.lock().await;
    let failures = Arc::new(Mutex::new(Vec::new()));
    let heard = Arc::clone(&failures);
    let backend = ScaledBackend::new(
        WindowsDisplayBackend::new(),
        scaling_drivers(),
        move |error| heard.lock().unwrap().push(error.to_string()),
    );
    let mut tried = 0;
    for display in backend.list_displays().await.unwrap() {
        let native = display.native_resolution;
        let four_to_three = display
            .available_modes
            .iter()
            .map(|mode| mode.resolution)
            .filter(|size| size.width * 3 == size.height * 4 && size.height <= native.height)
            .max_by_key(|size| size.height);
        println!(
            "{}: scaling by {:?}, 4:3 size {four_to_three:?}",
            display.name, display.scaling_driver
        );
        let upright = native.width > native.height
            && display.current_mode.resolution.width > display.current_mode.resolution.height;
        let (Some(_), Some(four_to_three), true) = (display.scaling_driver, four_to_three, upright)
        else {
            continue;
        };
        let mut game = profile(Uuid::new_v4(), "game.exe");
        game.target_display_id = display.id.clone();
        let settings = &mut game.display_settings;
        settings.game_resolution = four_to_three;
        settings.output_resolution = native;
        settings.refresh_rate_millihertz = None;
        settings.scaling_mode = ScalingMode::Stretch;
        settings.use_driver_scaling = true;

        let before = backend.snapshot(&game).await.unwrap();
        let applied = backend.apply(&game, &before).await;
        let during = backend.snapshot(&game).await;
        sleep(LOOK);
        let restored = backend.restore(&before).await;
        let after = backend.snapshot(&game).await.unwrap();

        println!("before {:?}", before.driver_scaling);
        println!("during {:?}", during.map(|during| during.driver_scaling));
        println!("after  {:?}", after.driver_scaling);
        restored.unwrap();
        match applied {
            Err(error) if error.code() == "portrait_monitor" => continue,
            applied => applied.unwrap(),
        }
        // A driver that fills the screen already is not touched.
        assert_eq!(before.driver_scaling.is_empty(), display.scaling_on);
        assert_eq!(after.driver_scaling, before.driver_scaling);
        assert_eq!(after.payload, before.payload);
        tried += 1;
    }
    assert!(failures.lock().unwrap().is_empty(), "{failures:?}");
    assert!(tried > 0, "no monitor could be tried");
}

#[tokio::test]
#[ignore = "changes the real screen's color vibrance for some seconds"]
async fn the_real_drivers_boost_vibrance_and_are_put_back() {
    let _screen = REAL_SCREEN.lock().await;
    let failures = Arc::new(Mutex::new(Vec::new()));
    let heard = Arc::clone(&failures);
    let backend = VibranceBackend::new(
        WindowsDisplayBackend::new(),
        vibrance_drivers(),
        move |error| heard.lock().unwrap().push(error.to_string()),
    );
    let mut tried = 0;
    for display in backend.list_displays().await.unwrap() {
        println!(
            "{}: vibrance by {:?}",
            display.name, display.vibrance_driver
        );
        let Some(vendor) = display.vibrance_driver else {
            continue;
        };
        let mut game = profile(Uuid::new_v4(), "game.exe");
        game.target_display_id = display.id.clone();
        let settings = &mut game.display_settings;
        settings.game_resolution = display.current_mode.resolution;
        settings.output_resolution = display.current_mode.resolution;
        settings.refresh_rate_millihertz = Some(display.current_mode.refresh_rate_millihertz);
        settings.scaling_mode = ScalingMode::Native;
        settings.color_vibrance = Some(85);

        let before = backend.snapshot(&game).await.unwrap();
        let already_at_target = before.driver_vibrance.first().is_some_and(|saved| {
            let expected = match vendor {
                GpuVendor::Nvidia => 85,
                GpuVendor::Amd => 170,
            };
            saved.setting.as_i64() == Some(expected)
        });
        if already_at_target {
            game.display_settings.color_vibrance = Some(65);
        }

        backend.apply(&game, &before).await.unwrap();
        let during = backend.snapshot(&game).await;
        sleep(LOOK);
        let restored = backend.restore(&before).await;
        let after = backend.snapshot(&game).await.unwrap();

        println!("before {:?}", before.driver_vibrance);
        println!("during {:?}", during.as_ref().map(|d| &d.driver_vibrance));
        println!("after  {:?}", after.driver_vibrance);
        restored.unwrap();
        let during = during.unwrap();
        assert!(!before.driver_vibrance.is_empty());
        assert_ne!(during.driver_vibrance, before.driver_vibrance);
        assert_eq!(after.driver_vibrance, before.driver_vibrance);
        tried += 1;
    }
    assert!(failures.lock().unwrap().is_empty(), "{failures:?}");
    assert!(tried > 0, "no monitor could be tried");
}

#[tokio::test]
#[ignore = "adds a size to the real driver and changes the real screen for some seconds"]
async fn the_real_drivers_add_a_size_and_remove_it() {
    let _screen = REAL_SCREEN.lock().await;
    let failures = Arc::new(Mutex::new(Vec::new()));
    let heard = Arc::clone(&failures);
    let backend = SizedBackend::new(WindowsDisplayBackend::new(), size_drivers(), move |error| {
        heard.lock().unwrap().push(error.to_string())
    });
    let mut tried = 0;
    for display in backend.list_displays().await.unwrap() {
        let native = display.native_resolution;
        let shapes = [1.45, 1.47, 1.43].into_iter();
        let mut sizes = shapes.filter_map(|ratio| largest_with(ratio, native));
        let size = sizes.find(|size| !display.lists(*size));
        println!("{}: {size:?} by {:?}", display.name, display.size_driver);
        let (Some(_), Some(size), true) = (display.size_driver, size, native.width > native.height)
        else {
            continue;
        };
        let mut game = profile(Uuid::new_v4(), "game.exe");
        game.target_display_id = display.id.clone();
        let settings = &mut game.display_settings;
        settings.game_resolution = size;
        settings.output_resolution = native;
        settings.refresh_rate_millihertz = None;
        settings.scaling_mode = ScalingMode::Stretch;

        let before = backend.snapshot(&game).await.unwrap();
        let applied = backend.apply(&game, &before).await;
        sleep(LOOK);
        let restored = backend.restore(&before).await;
        let after = backend.snapshot(&game).await.unwrap();
        let displays = backend.list_displays().await.unwrap();

        restored.unwrap();
        applied.unwrap();
        assert_eq!(before.added_sizes.len(), 1);
        assert_eq!(after.payload, before.payload);
        let same = displays.iter().find(|other| other.id == display.id);
        assert!(!same.unwrap().lists(size), "the size is still there");
        tried += 1;
    }
    assert!(failures.lock().unwrap().is_empty(), "{failures:?}");
    assert!(tried > 0, "no monitor could be tried");
}

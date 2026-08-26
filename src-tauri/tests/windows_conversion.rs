use gameresx_lib::backend::windows::conversion::{
    AdapterLuid, ConversionError, ModeCandidate, ModeRecord, ModeRecordKind, PathRecord, Point,
    Rational, Size, SourceMode, TargetKey, TargetMode, TargetRecord, WindowsDisplaySnapshot,
    apply_mode_to_target, millihertz, select_mode, stable_target_id, unrelated_paths_preserved,
};

fn adapter(low_part: u32) -> AdapterLuid {
    AdapterLuid {
        low_part,
        high_part: 0,
    }
}

fn path(adapter_id: AdapterLuid, source_id: u32, target_id: u32, mode_index: u32) -> PathRecord {
    PathRecord {
        source_adapter_id: adapter_id,
        source_id,
        source_mode_info: mode_index,
        source_status_flags: 1,
        target_adapter_id: adapter_id,
        target_id,
        target_mode_info: mode_index + 2,
        output_technology: 5,
        rotation: 1,
        scaling: 2,
        refresh_rate: Rational::new(60_000, 1_001),
        scan_line_ordering: 1,
        target_available: true,
        target_status_flags: 2,
        flags: 1,
    }
}

fn source_mode(
    adapter_id: AdapterLuid,
    source_id: u32,
    width: u32,
    height: u32,
    x: i32,
) -> ModeRecord {
    ModeRecord {
        adapter_id,
        id: source_id,
        kind: ModeRecordKind::Source(SourceMode {
            width,
            height,
            pixel_format: 4,
            position: Point { x, y: 0 },
        }),
    }
}

fn target_mode(adapter_id: AdapterLuid, target_id: u32, width: u32, height: u32) -> ModeRecord {
    ModeRecord {
        adapter_id,
        id: target_id,
        kind: ModeRecordKind::Target(TargetMode {
            pixel_rate: 0,
            horizontal_sync_frequency: Rational::new(0, 0),
            vertical_sync_frequency: Rational::new(60_000, 1_001),
            active_size: Size::new(width, height),
            total_size: Size::new(0, 0),
            video_standard: 0,
            scan_line_ordering: 0,
        }),
    }
}

fn topology() -> WindowsDisplaySnapshot {
    let first_adapter = adapter(11);
    let second_adapter = adapter(22);

    WindowsDisplaySnapshot {
        paths: vec![path(first_adapter, 0, 7, 0), path(second_adapter, 1, 9, 1)],
        modes: vec![
            source_mode(first_adapter, 0, 2_560, 1_440, 0),
            source_mode(second_adapter, 1, 1_920, 1_080, 2_560),
            target_mode(first_adapter, 7, 2_560, 1_440),
            target_mode(second_adapter, 9, 1_920, 1_080),
        ],
        targets: vec![
            TargetRecord {
                key: TargetKey {
                    adapter_id: first_adapter,
                    target_id: 7,
                },
                stable_id: stable_target_id(
                    r"\\?\DISPLAY#ACR0001#5&111111&0&UID4352#{monitor-guid}",
                )
                .unwrap(),
                friendly_name: "Primary panel".into(),
                monitor_device_path: r"\\?\DISPLAY#ACR0001#5&111111&0&UID4352#{monitor-guid}"
                    .into(),
                source_device_name: r"\\.\DISPLAY1".into(),
            },
            TargetRecord {
                key: TargetKey {
                    adapter_id: second_adapter,
                    target_id: 9,
                },
                stable_id: stable_target_id(
                    r"\\?\DISPLAY#DEL0002#5&222222&0&UID4353#{monitor-guid}",
                )
                .unwrap(),
                friendly_name: "Side panel".into(),
                monitor_device_path: r"\\?\DISPLAY#DEL0002#5&222222&0&UID4353#{monitor-guid}"
                    .into(),
                source_device_name: r"\\.\DISPLAY2".into(),
            },
        ],
    }
}

#[test]
fn target_identity_uses_the_case_insensitive_monitor_device_path() {
    let upper = stable_target_id(
        r"\\?\DISPLAY#ACR0001#5&ABCDEF&0&UID4352#{4D36E96E-E325-11CE-BFC1-08002BE10318}",
    );
    let lower = stable_target_id(
        r"\\?\display#acr0001#5&abcdef&0&uid4352#{4d36e96e-e325-11ce-bfc1-08002be10318}",
    );

    assert_eq!(upper, lower);
    assert_eq!(stable_target_id("  "), None);
}

#[test]
fn fractional_refresh_rates_convert_to_integer_millihertz() {
    assert_eq!(millihertz(Rational::new(60_000, 1_001)), Some(59_940));
    assert_eq!(millihertz(Rational::new(u32::MAX, 1)), None);
    assert_eq!(millihertz(Rational::new(60, 0)), None);
}

#[test]
fn mode_selection_requires_an_enumerated_resolution_and_refresh() {
    let modes = vec![
        ModeCandidate::new(1_920, 1_080, Rational::new(60, 1)),
        ModeCandidate::new(2_560, 1_440, Rational::new(60_000, 1_001)),
        ModeCandidate::new(2_560, 1_440, Rational::new(144, 1)),
    ];

    assert_eq!(
        select_mode(&modes, Size::new(2_560, 1_440), 59_940),
        Some(modes[1])
    );
    assert_eq!(select_mode(&modes, Size::new(3_840, 2_160), 60_000), None);
    assert_eq!(select_mode(&modes, Size::new(2_560, 1_440), 75_000), None);
}

#[test]
fn applying_a_mode_preserves_every_unrelated_path_and_mode() {
    let snapshot = topology();
    let unrelated_path = snapshot.paths[1].clone();
    let unrelated_modes = [snapshot.modes[1].clone(), snapshot.modes[3].clone()];
    let target_id = snapshot.targets[0].stable_id.clone();
    let selected_output = ModeCandidate::new(2_560, 1_440, Rational::new(240, 1));

    let changed = apply_mode_to_target(
        &snapshot,
        &target_id,
        Size::new(1_920, 1_440),
        selected_output,
    )
    .unwrap();

    assert_eq!(changed.paths[1], unrelated_path);
    assert_eq!(changed.modes[1], unrelated_modes[0]);
    assert_eq!(changed.modes[3], unrelated_modes[1]);
    assert_eq!(changed.paths[0].rotation, snapshot.paths[0].rotation);
    assert_eq!(changed.paths[0].flags, snapshot.paths[0].flags);
    assert_eq!(changed.paths[0].refresh_rate, Rational::new(240, 1));
    assert_eq!(changed.paths[0].target_mode_info, 4);
    assert_eq!(
        changed.modes[0].kind,
        ModeRecordKind::Source(SourceMode {
            width: 1_920,
            height: 1_440,
            pixel_format: 4,
            position: Point { x: 0, y: 0 },
        })
    );
    assert_eq!(
        changed.modes[4].kind,
        ModeRecordKind::Target(TargetMode {
            pixel_rate: 0,
            horizontal_sync_frequency: Rational::new(0, 0),
            vertical_sync_frequency: Rational::new(240, 1),
            active_size: Size::new(2_560, 1_440),
            total_size: Size::new(0, 0),
            video_standard: 0,
            scan_line_ordering: 0,
        })
    );
    assert!(unrelated_paths_preserved(&snapshot, &changed, &target_id));

    let mut moved_unrelated_display = changed;
    let ModeRecordKind::Source(source) = &mut moved_unrelated_display.modes[1].kind else {
        unreachable!();
    };
    source.position.x = 1_920;
    assert!(!unrelated_paths_preserved(
        &snapshot,
        &moved_unrelated_display,
        &target_id
    ));
}

#[test]
fn changing_a_source_mode_shared_by_a_clone_is_rejected() {
    let mut snapshot = topology();
    snapshot.paths[1].source_adapter_id = snapshot.paths[0].source_adapter_id;
    snapshot.paths[1].source_id = snapshot.paths[0].source_id;
    snapshot.paths[1].source_mode_info = snapshot.paths[0].source_mode_info;
    let target_id = snapshot.targets[0].stable_id.clone();

    let error = apply_mode_to_target(
        &snapshot,
        &target_id,
        Size::new(1_920, 1_440),
        ModeCandidate::new(2_560, 1_440, Rational::new(240, 1)),
    )
    .unwrap_err();

    assert_eq!(error, ConversionError::SharedSourceMode);
}

#[test]
fn complete_windows_snapshot_round_trips_through_json() {
    let snapshot = topology();

    let encoded = serde_json::to_string(&snapshot).unwrap();
    let decoded: WindowsDisplaySnapshot = serde_json::from_str(&encoded).unwrap();

    assert_eq!(decoded, snapshot);
}

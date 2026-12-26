use std::collections::HashSet;

use stretchedx_lib::backend::windows::conversion::{
    AdapterLuid, ConversionError, DesktopImageMode, ModeCandidate, ModeRecord, ModeRecordKind,
    PathRecord, Point, Rational, Rect, RestorePreparation, Size, SourceMode, TargetKey, TargetMode,
    TargetRecord, WindowsDisplaySnapshot, applied_topology_difference, apply_mode_to_target,
    describe_topology, millihertz, mode_refresh_matches, native_scaling_sizes_valid,
    prepare_restore, refused_switch, scaling_for_sizes, select_mode, stable_target_id, undoing,
    unrelated_paths_preserved, with_exact_refresh,
};

fn applied_topology_matches(
    expected: &WindowsDisplaySnapshot,
    actual: &WindowsDisplaySnapshot,
    stable_id: &str,
    output: ModeCandidate,
) -> bool {
    applied_topology_difference(expected, actual, stable_id, output).is_none()
}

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

/// A complete signal, as Windows reports it, with the blanking of a real 2560x1440 monitor.
fn target_mode(adapter_id: AdapterLuid, target_id: u32, width: u32, height: u32) -> ModeRecord {
    let total = Size::new(width + 160, height + 179);
    ModeRecord {
        adapter_id,
        id: target_id,
        kind: ModeRecordKind::Target(TargetMode {
            pixel_rate: u64::from(total.width) * u64::from(total.height) * 60_000 / 1_001,
            horizontal_sync_frequency: Rational::new(60_000 * total.height, 1_001),
            vertical_sync_frequency: Rational::new(60_000, 1_001),
            active_size: Size::new(width, height),
            total_size: total,
            video_standard: 255,
            scan_line_ordering: 1,
        }),
    }
}

fn desktop_mode(adapter_id: AdapterLuid, target_id: u32, width: u32, height: u32) -> ModeRecord {
    let region = Rect {
        left: 0,
        top: 0,
        right: width as i32,
        bottom: height as i32,
    };
    ModeRecord {
        adapter_id,
        id: target_id,
        kind: ModeRecordKind::DesktopImage(DesktopImageMode {
            path_source_size: Size::new(width, height),
            desktop_image_region: region,
            desktop_image_clip: region,
        }),
    }
}

fn topology() -> WindowsDisplaySnapshot {
    let first_adapter = adapter(11);
    let second_adapter = adapter(22);

    WindowsDisplaySnapshot {
        virtual_refresh_rate_aware: true,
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

fn rekeyed_runtime_topology(snapshot: &WindowsDisplaySnapshot) -> WindowsDisplaySnapshot {
    let mut current = snapshot.clone();
    let first_adapter = adapter(111);
    let second_adapter = adapter(222);

    current.paths[0].source_adapter_id = first_adapter;
    current.paths[0].source_id = 10;
    current.paths[0].target_adapter_id = first_adapter;
    current.paths[0].target_id = 70;
    current.paths[1].source_adapter_id = second_adapter;
    current.paths[1].source_id = 11;
    current.paths[1].target_adapter_id = second_adapter;
    current.paths[1].target_id = 90;

    current.modes[0].adapter_id = first_adapter;
    current.modes[0].id = 10;
    current.modes[1].adapter_id = second_adapter;
    current.modes[1].id = 11;
    current.modes[2].adapter_id = first_adapter;
    current.modes[2].id = 70;
    current.modes[3].adapter_id = second_adapter;
    current.modes[3].id = 90;

    current.targets[0].key = TargetKey {
        adapter_id: first_adapter,
        target_id: 70,
    };
    current.targets[0].source_device_name = r"\\.\DISPLAY10".into();
    current.targets[1].key = TargetKey {
        adapter_id: second_adapter,
        target_id: 90,
    };
    current.targets[1].source_device_name = r"\\.\DISPLAY11".into();
    current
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
fn nominal_gdi_refresh_matches_fractional_ccd_rates_without_becoming_exact() {
    let nominal_60 = ModeCandidate::nominal(2_560, 1_440, 60);
    let nominal_120 = ModeCandidate::nominal(2_560, 1_440, 120);
    let exact_60 = ModeCandidate::new(2_560, 1_440, Rational::new(60, 1));
    let modes = [nominal_60, nominal_120, exact_60];

    assert_eq!(
        select_mode(&modes, Size::new(2_560, 1_440), 59_940),
        Some(nominal_60)
    );
    assert_eq!(
        select_mode(&modes, Size::new(2_560, 1_440), 119_880),
        Some(nominal_120)
    );
    let exact_fractional = ModeCandidate::new(2_560, 1_440, Rational::new(60_000, 1_001));
    assert_eq!(
        select_mode(
            &[nominal_60, exact_fractional],
            Size::new(2_560, 1_440),
            59_940,
        ),
        Some(exact_fractional)
    );
    assert!(mode_refresh_matches(
        nominal_60,
        Rational::new(60_000, 1_001)
    ));
    assert!(mode_refresh_matches(
        nominal_120,
        Rational::new(120_000, 1_001)
    ));
    assert!(!mode_refresh_matches(
        exact_60,
        Rational::new(60_000, 1_001)
    ));
}

#[test]
fn native_scaling_requires_identical_source_and_output_sizes() {
    assert!(native_scaling_sizes_valid(
        Size::new(2_560, 1_440),
        Size::new(2_560, 1_440),
        true,
    ));
    assert!(!native_scaling_sizes_valid(
        Size::new(1_920, 1_080),
        Size::new(2_560, 1_440),
        true,
    ));
    assert!(native_scaling_sizes_valid(
        Size::new(1_920, 1_080),
        Size::new(2_560, 1_440),
        false,
    ));
}

#[test]
fn a_monitor_turned_to_portrait_is_refused_without_affecting_its_neighbour() {
    const ROTATE_90: u32 = 2;
    const ROTATE_180: u32 = 3;
    const ROTATE_270: u32 = 4;
    let apply = |rotation: u32, target: usize| {
        let mut snapshot = topology();
        snapshot.paths[0].rotation = rotation;
        let target_id = snapshot.targets[target].stable_id.clone();
        let mode = ModeCandidate::new(1_920, 1_080, Rational::new(60, 1));
        apply_mode_to_target(&snapshot, &target_id, mode.size, mode).map(|_| ())
    };

    assert_eq!(apply(ROTATE_90, 0), Err(ConversionError::PortraitTarget));
    assert_eq!(apply(ROTATE_270, 0), Err(ConversionError::PortraitTarget));
    assert_eq!(apply(ROTATE_180, 0), Ok(()));
    assert_eq!(apply(ROTATE_90, 1), Ok(()));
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
    assert_eq!(changed.modes.len(), snapshot.modes.len());
    assert_eq!(changed.paths[0].target_mode_info, 2);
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
        changed.modes[2].kind,
        ModeRecordKind::Target(TargetMode {
            pixel_rate: 1_056_883_200,
            horizontal_sync_frequency: Rational::new(388_560, 1),
            vertical_sync_frequency: Rational::new(240, 1),
            active_size: Size::new(2_560, 1_440),
            total_size: Size::new(2_720, 1_619),
            video_standard: 255,
            scan_line_ordering: 1,
        })
    );
    let identities = changed
        .modes
        .iter()
        .map(|mode| {
            let kind = match mode.kind {
                ModeRecordKind::Source(_) => 1,
                ModeRecordKind::Target(_) => 2,
                ModeRecordKind::DesktopImage(_) => 3,
            };
            (
                mode.adapter_id.low_part,
                mode.adapter_id.high_part,
                mode.id,
                kind,
            )
        })
        .collect::<HashSet<_>>();
    assert_eq!(identities.len(), changed.modes.len());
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
fn an_unreferenced_existing_target_mode_is_reused_instead_of_duplicated() {
    let mut snapshot = topology();
    snapshot.paths[0].target_mode_info = u32::MAX;
    let target_id = snapshot.targets[0].stable_id.clone();

    let changed = apply_mode_to_target(
        &snapshot,
        &target_id,
        Size::new(2_560, 1_440),
        ModeCandidate::new(2_560, 1_440, Rational::new(120, 1)),
    )
    .unwrap();

    assert_eq!(changed.modes.len(), snapshot.modes.len());
    assert_eq!(changed.paths[0].target_mode_info, 2);
}

#[test]
fn duplicate_mode_identifiers_are_rejected_before_building_a_topology() {
    let mut snapshot = topology();
    snapshot.modes.push(snapshot.modes[2].clone());
    let target_id = snapshot.targets[0].stable_id.clone();

    let error = apply_mode_to_target(
        &snapshot,
        &target_id,
        Size::new(2_560, 1_440),
        ModeCandidate::new(2_560, 1_440, Rational::new(120, 1)),
    )
    .unwrap_err();

    assert_eq!(error, ConversionError::InvalidMode);
}

#[test]
fn packed_virtual_indices_and_desktop_regions_remain_coherent_after_resize() {
    let mut snapshot = topology();
    let selected_adapter = snapshot.paths[0].target_adapter_id;
    snapshot.paths[0].flags |= 0x0000_0008;
    snapshot.paths[0].source_mode_info = 0x002a;
    snapshot.paths[0].target_mode_info = (2 << 16) | 4;
    snapshot
        .modes
        .push(desktop_mode(selected_adapter, 7, 2_560, 1_440));
    let selected_id = snapshot.targets[0].stable_id.clone();

    assert_eq!(snapshot.paths[0].source_mode_index(), Some(0));
    assert_eq!(snapshot.paths[0].clone_group_id(), Some(42));
    assert_eq!(snapshot.paths[0].target_mode_index(), Some(2));
    assert_eq!(snapshot.paths[0].desktop_image_index(), Some(4));

    let changed = apply_mode_to_target(
        &snapshot,
        &selected_id,
        Size::new(1_920, 1_080),
        ModeCandidate::new(2_560, 1_440, Rational::new(120, 1)),
    )
    .unwrap();

    assert_eq!(changed.modes.len(), snapshot.modes.len());
    assert_eq!(changed.paths[0].source_mode_info, 0x002a);
    assert_eq!(changed.paths[0].target_mode_info, (2 << 16) | 4);
    assert_eq!(
        changed.modes[4].kind,
        ModeRecordKind::DesktopImage(DesktopImageMode {
            path_source_size: Size::new(1_920, 1_080),
            desktop_image_region: Rect {
                left: 0,
                top: 0,
                right: 1_920,
                bottom: 1_080,
            },
            desktop_image_clip: Rect {
                left: 0,
                top: 0,
                right: 1_920,
                bottom: 1_080,
            },
        })
    );
}

#[test]
fn refresh_only_virtual_apply_preserves_the_existing_desktop_image() {
    let mut snapshot = topology();
    let selected_adapter = snapshot.paths[0].target_adapter_id;
    snapshot.paths[0].flags |= 0x0000_0008;
    snapshot.paths[0].source_mode_info = 0x002a;
    snapshot.paths[0].target_mode_info = (2 << 16) | 4;
    let mut desktop = desktop_mode(selected_adapter, 7, 2_560, 1_440);
    let ModeRecordKind::DesktopImage(image) = &mut desktop.kind else {
        unreachable!();
    };
    image.desktop_image_region = Rect {
        left: 100,
        top: 50,
        right: 2_500,
        bottom: 1_400,
    };
    snapshot.modes.push(desktop.clone());
    let selected_id = snapshot.targets[0].stable_id.clone();

    let changed = apply_mode_to_target(
        &snapshot,
        &selected_id,
        Size::new(2_560, 1_440),
        ModeCandidate::new(2_560, 1_440, Rational::new(120, 1)),
    )
    .unwrap();

    assert_eq!(changed.modes[4], desktop);
}

#[test]
fn restore_is_a_noop_when_saved_semantics_are_already_active_after_rekeying() {
    let saved = topology();
    let current = rekeyed_runtime_topology(&saved);

    assert_eq!(
        prepare_restore(&saved, &current),
        Ok(RestorePreparation::AlreadyRestored)
    );
}

#[test]
fn restore_remaps_saved_modes_and_paths_to_current_runtime_identifiers() {
    let saved = topology();
    let mut current = rekeyed_runtime_topology(&saved);
    let ModeRecordKind::Source(current_source) = &mut current.modes[0].kind else {
        unreachable!();
    };
    current_source.width = 1_920;

    let RestorePreparation::Apply(remapped) = prepare_restore(&saved, &current).unwrap() else {
        panic!("changed current mode must produce an apply plan");
    };

    assert_eq!(remapped.paths[0].source_adapter_id, adapter(111));
    assert_eq!(remapped.paths[0].source_id, 10);
    assert_eq!(remapped.paths[0].target_adapter_id, adapter(111));
    assert_eq!(remapped.paths[0].target_id, 70);
    assert_eq!(remapped.modes[0].adapter_id, adapter(111));
    assert_eq!(remapped.modes[0].id, 10);
    assert_eq!(remapped.modes[2].adapter_id, adapter(111));
    assert_eq!(remapped.modes[2].id, 70);
    assert_eq!(remapped.targets, current.targets);
    assert_eq!(remapped.modes[0].kind, saved.modes[0].kind);
}

#[test]
fn restore_remaps_packed_virtual_desktop_and_target_mode_identities() {
    let mut saved = topology();
    let selected_adapter = saved.paths[0].target_adapter_id;
    saved.paths[0].flags |= 0x0000_0008;
    saved.paths[0].source_mode_info = 0x002a;
    saved.paths[0].target_mode_info = (2 << 16) | 4;
    saved
        .modes
        .push(desktop_mode(selected_adapter, 7, 2_560, 1_440));
    let mut current = rekeyed_runtime_topology(&saved);
    current.modes[4].adapter_id = adapter(111);
    current.modes[4].id = 70;
    let ModeRecordKind::Source(current_source) = &mut current.modes[0].kind else {
        unreachable!();
    };
    current_source.width = 1_920;

    let RestorePreparation::Apply(remapped) = prepare_restore(&saved, &current).unwrap() else {
        panic!("changed current mode must produce an apply plan");
    };

    assert_eq!(remapped.paths[0].source_mode_index(), Some(0));
    assert_eq!(remapped.paths[0].clone_group_id(), Some(42));
    assert_eq!(remapped.paths[0].target_mode_index(), Some(2));
    assert_eq!(remapped.paths[0].desktop_image_index(), Some(4));
    assert_eq!(remapped.modes[4].adapter_id, adapter(111));
    assert_eq!(remapped.modes[4].id, 70);
    assert_eq!(remapped.modes[4].kind, saved.modes[4].kind);
}

#[test]
fn a_failed_switch_goes_back_to_the_saved_desktop_by_todays_names() {
    let saved = topology();
    let same = rekeyed_runtime_topology(&saved);
    assert_eq!(undoing(&saved, &same), Ok(same.clone()));

    let mut changed = same.clone();
    let ModeRecordKind::Source(source) = &mut changed.modes[0].kind else {
        unreachable!();
    };
    source.width = 1_920;
    let undo = undoing(&saved, &changed).unwrap();
    assert_eq!(undo.modes[0].kind, saved.modes[0].kind);
    assert_eq!(undo.paths[0].target_adapter_id, adapter(111));
}

#[test]
fn a_switch_that_nothing_would_undo_is_refused() {
    let saved = topology();
    let mut another_monitor = rekeyed_runtime_topology(&saved);
    another_monitor.targets[1].monitor_device_path = r"\\?\DISPLAY#NEW0003#changed".into();

    assert_eq!(
        undoing(&saved, &another_monitor),
        Err(ConversionError::ChangedMonitorSet)
    );
}

#[test]
fn restore_refuses_changed_or_ambiguous_monitor_sets() {
    let saved = topology();
    let mut changed_set = rekeyed_runtime_topology(&saved);
    changed_set.targets[1].monitor_device_path = r"\\?\DISPLAY#NEW0003#changed".into();
    changed_set.targets[1].stable_id =
        stable_target_id(&changed_set.targets[1].monitor_device_path).unwrap();
    assert_eq!(
        prepare_restore(&saved, &changed_set),
        Err(ConversionError::ChangedMonitorSet)
    );

    let mut ambiguous = rekeyed_runtime_topology(&saved);
    ambiguous.targets[1].monitor_device_path = ambiguous.targets[0].monitor_device_path.clone();
    ambiguous.targets[1].stable_id = ambiguous.targets[0].stable_id.clone();
    assert_eq!(
        prepare_restore(&saved, &ambiguous),
        Err(ConversionError::AmbiguousTopology)
    );

    let mut incompatible_awareness = rekeyed_runtime_topology(&saved);
    incompatible_awareness.virtual_refresh_rate_aware = false;
    assert_eq!(
        prepare_restore(&saved, &incompatible_awareness),
        Err(ConversionError::VirtualRefreshAwarenessChanged)
    );
}

#[test]
fn restore_refuses_mode_references_that_point_at_the_wrong_endpoint() {
    let mut malformed = topology();
    malformed.paths[0].source_mode_info = 1;
    malformed.paths[1].source_mode_info = 0;

    assert_eq!(
        prepare_restore(&malformed, &malformed),
        Err(ConversionError::AmbiguousTopology)
    );
}

#[test]
fn applied_topology_verification_allows_only_the_selected_mode_intent() {
    let mut original = topology();
    let selected_adapter = original.paths[0].target_adapter_id;
    original.paths[0].flags |= 0x0000_0008;
    original.paths[0].source_mode_info = 0x002a;
    original.paths[0].target_mode_info = (2 << 16) | 4;
    original
        .modes
        .push(desktop_mode(selected_adapter, 7, 2_560, 1_440));
    let selected_id = original.targets[0].stable_id.clone();
    let selected_output = ModeCandidate::nominal(2_560, 1_440, 120);
    let mut expected = apply_mode_to_target(
        &original,
        &selected_id,
        Size::new(1_920, 1_080),
        selected_output,
    )
    .unwrap();
    expected.paths[0].scaling = 3;

    let mut normalized_by_windows = expected.clone();
    normalized_by_windows.paths[0].refresh_rate = Rational::new(120_000, 1_001);
    normalized_by_windows.paths[0].scan_line_ordering = 2;
    let ModeRecordKind::Target(target) = &mut normalized_by_windows.modes[2].kind else {
        unreachable!();
    };
    target.pixel_rate = 497_664_000;
    target.horizontal_sync_frequency = Rational::new(266_000, 1_000);
    target.vertical_sync_frequency = Rational::new(120_000, 1_001);
    target.total_size = Size::new(2_720, 1_525);
    target.video_standard = 16;
    target.scan_line_ordering = 2;

    assert!(applied_topology_matches(
        &expected,
        &normalized_by_windows,
        &selected_id,
        selected_output,
    ));

    let mut wrong = normalized_by_windows.clone();
    wrong.paths.swap(0, 1);
    assert!(!applied_topology_matches(
        &expected,
        &wrong,
        &selected_id,
        selected_output,
    ));

    let mut wrong = normalized_by_windows.clone();
    let ModeRecordKind::Source(selected_source) = &mut wrong.modes[0].kind else {
        unreachable!();
    };
    selected_source.width -= 1;
    assert!(!applied_topology_matches(
        &expected,
        &wrong,
        &selected_id,
        selected_output,
    ));

    let mut wrong = normalized_by_windows.clone();
    let ModeRecordKind::DesktopImage(desktop) = &mut wrong.modes[4].kind else {
        unreachable!();
    };
    desktop.desktop_image_clip.right -= 1;
    assert!(!applied_topology_matches(
        &expected,
        &wrong,
        &selected_id,
        selected_output,
    ));

    let mut wrong = normalized_by_windows;
    let ModeRecordKind::Source(unrelated_source) = &mut wrong.modes[1].kind else {
        unreachable!();
    };
    unrelated_source.width -= 1;
    assert!(!applied_topology_matches(
        &expected,
        &wrong,
        &selected_id,
        selected_output,
    ));
}

// Windows refuses a signal with fields left empty (status 87), so what is already on the wire has
// to be sent back as it is.
#[test]
fn a_smaller_game_picture_keeps_the_monitors_own_signal() {
    let snapshot = topology();
    let selected_id = snapshot.targets[0].stable_id.clone();

    let changed = apply_mode_to_target(
        &snapshot,
        &selected_id,
        Size::new(1_920, 1_440),
        ModeCandidate::new(2_560, 1_440, Rational::new(60_000, 1_001)),
    )
    .unwrap();

    assert_eq!(changed.modes[2], snapshot.modes[2]);
    assert_eq!(
        changed.paths[0].refresh_rate,
        snapshot.paths[0].refresh_rate
    );
    assert_eq!(changed.paths[0].scan_line_ordering, 1);
}

#[test]
fn a_new_refresh_rate_is_sent_as_a_complete_signal() {
    let snapshot = topology();
    let selected_id = snapshot.targets[0].stable_id.clone();
    let rate = Rational::new(119_998, 1_000);

    let changed = apply_mode_to_target(
        &snapshot,
        &selected_id,
        Size::new(2_560, 1_440),
        ModeCandidate::new(2_560, 1_440, rate),
    )
    .unwrap();

    assert_eq!(
        changed.modes[2].kind,
        ModeRecordKind::Target(TargetMode {
            pixel_rate: 528_432_792,
            horizontal_sync_frequency: Rational::new(194_276_762, 1_000),
            vertical_sync_frequency: rate,
            active_size: Size::new(2_560, 1_440),
            total_size: Size::new(2_720, 1_619),
            video_standard: 255,
            scan_line_ordering: 1,
        })
    );
    assert_eq!(changed.paths[0].refresh_rate, rate);
    assert_eq!(changed.paths[0].scan_line_ordering, 1);
}

// Windows does not allow gaps between monitors, so it moves the others when one gets narrower.
#[test]
fn a_neighbour_moved_to_close_the_gap_is_not_a_failed_switch() {
    let original = topology();
    let selected_id = original.targets[0].stable_id.clone();
    let output = ModeCandidate::new(2_560, 1_440, Rational::new(60_000, 1_001));
    let expected =
        apply_mode_to_target(&original, &selected_id, Size::new(1_920, 1_440), output).unwrap();

    let mut actual = expected.clone();
    let ModeRecordKind::Source(neighbour) = &mut actual.modes[1].kind else {
        unreachable!();
    };
    neighbour.position.x = 1_920;

    assert_eq!(
        applied_topology_difference(&expected, &actual, &selected_id, output),
        None
    );
}

// Windows treats scaling as a wish, and a driver may report another value than the one requested.
// Status bits are bookkeeping. Neither is worth undoing a switch that did what was asked.
#[test]
fn only_a_visible_difference_undoes_a_switch() {
    let original = topology();
    let selected_id = original.targets[0].stable_id.clone();
    let output = ModeCandidate::new(2_560, 1_440, Rational::new(60_000, 1_001));
    let expected =
        apply_mode_to_target(&original, &selected_id, Size::new(1_920, 1_440), output).unwrap();

    let mut actual = expected.clone();
    for path in &mut actual.paths {
        path.scaling = 128;
        path.flags |= 0x14;
        path.source_status_flags = 0;
        path.target_status_flags = 0;
    }

    assert_eq!(
        applied_topology_difference(&expected, &actual, &selected_id, output),
        None
    );
}

#[test]
fn a_monitor_that_was_switched_off_is_a_failure() {
    let original = topology();
    let selected_id = original.targets[0].stable_id.clone();
    let output = ModeCandidate::new(2_560, 1_440, Rational::new(60_000, 1_001));
    let expected =
        apply_mode_to_target(&original, &selected_id, Size::new(1_920, 1_440), output).unwrap();

    let mut actual = expected.clone();
    actual.paths[1].flags &= !1;

    assert_eq!(
        applied_topology_difference(&expected, &actual, &selected_id, output),
        Some("the active monitors")
    );
}

#[test]
fn the_log_describes_what_every_monitor_shows() {
    let mut snapshot = topology();
    snapshot.paths[0].scaling = 3;

    assert_eq!(
        describe_topology(&snapshot),
        "\\\\.\\DISPLAY1 2560x1440 at 0,0 on 2560x1440 60000/1001 Hz scaling=3 rotation=1 flags=0x1 status=1/2; \
         \\\\.\\DISPLAY2 1920x1080 at 2560,0 on 1920x1080 60000/1001 Hz scaling=2 rotation=1 flags=0x1 status=1/2"
    );
}

#[test]
fn a_switch_that_changes_the_main_monitor_is_a_failure() {
    let original = topology();
    let selected_id = original.targets[0].stable_id.clone();
    let output = ModeCandidate::new(2_560, 1_440, Rational::new(60_000, 1_001));
    let expected =
        apply_mode_to_target(&original, &selected_id, Size::new(1_920, 1_440), output).unwrap();

    let mut actual = expected.clone();
    for (index, x) in [(0, -1_920), (1, 0)] {
        let ModeRecordKind::Source(source) = &mut actual.modes[index].kind else {
            unreachable!();
        };
        source.position.x = x;
    }

    assert_eq!(
        applied_topology_difference(&expected, &actual, &selected_id, output),
        Some("which monitor is the main one")
    );
}

#[test]
fn a_failed_switch_says_what_windows_did_differently() {
    let original = topology();
    let selected_id = original.targets[0].stable_id.clone();
    let output = ModeCandidate::new(2_560, 1_440, Rational::new(60_000, 1_001));
    let expected =
        apply_mode_to_target(&original, &selected_id, Size::new(1_920, 1_440), output).unwrap();
    let difference = |actual| applied_topology_difference(&expected, &actual, &selected_id, output);

    let mut other_size = expected.clone();
    let ModeRecordKind::Source(source) = &mut other_size.modes[0].kind else {
        unreachable!();
    };
    source.width = 2_560;
    assert_eq!(difference(other_size), Some("the game resolution"));

    let mut other_signal = expected.clone();
    let ModeRecordKind::Target(signal) = &mut other_signal.modes[2].kind else {
        unreachable!();
    };
    signal.active_size = Size::new(1_920, 1_440);
    assert_eq!(
        difference(other_signal),
        Some("the output resolution or refresh rate")
    );

    let mut other_neighbour = expected.clone();
    other_neighbour.paths[1].rotation = 2;
    assert_eq!(difference(other_neighbour), Some("another monitor"));

    let mut monitor_gone = expected.clone();
    monitor_gone.paths.pop();
    assert_eq!(difference(monitor_gone), Some("the active monitors"));
}

// Windows drops the scaling by itself when there is nothing to scale.
#[test]
fn equal_sizes_ask_for_no_scaling() {
    let (stretch, identity) = (3, 1);
    let native = Size::new(2_560, 1_440);

    assert_eq!(scaling_for_sizes(stretch, native, native), identity);
    assert_eq!(
        scaling_for_sizes(stretch, Size::new(1_920, 1_440), native),
        stretch
    );
}

// The mode list says 59, 60 and 120; the monitor runs at 59.951 and 119.998, and Windows only
// accepts those.
#[test]
fn listed_refresh_rates_become_the_monitors_exact_ones() {
    let exact = [
        ModeCandidate::new(2_560, 1_440, Rational::new(59_951, 1_000)),
        ModeCandidate::new(2_560, 1_440, Rational::new(119_998, 1_000)),
        ModeCandidate::new(1_920, 1_080, Rational::new(59_940, 1_000)),
        ModeCandidate::new(1_920, 1_080, Rational::new(60, 1)),
    ];
    let resolve = |width, height, listed, requested| {
        with_exact_refresh(
            ModeCandidate::nominal(width, height, listed),
            requested,
            &exact,
        )
    };

    assert_eq!(resolve(2_560, 1_440, 120, None), exact[1]);
    assert_eq!(resolve(2_560, 1_440, 60, None), exact[0]);
    assert_eq!(resolve(2_560, 1_440, 59, None), exact[0]);
    assert_eq!(resolve(1_920, 1_080, 60, None), exact[3]);
    assert_eq!(resolve(1_920, 1_080, 59, None), exact[2]);
    assert_eq!(resolve(1_920, 1_080, 60, Some(59_940)), exact[2]);
}

#[test]
fn a_rate_without_an_exact_match_is_left_alone() {
    let exact = [ModeCandidate::new(
        2_560,
        1_440,
        Rational::new(119_998, 1_000),
    )];
    let listed = ModeCandidate::nominal(2_560, 1_440, 144);
    let already_exact = ModeCandidate::new(2_560, 1_440, Rational::new(120_500, 1_000));

    assert_eq!(with_exact_refresh(listed, None, &exact), listed);
    assert_eq!(
        with_exact_refresh(already_exact, None, &exact),
        already_exact
    );
}

#[test]
fn a_refused_switch_names_the_settings_and_says_nothing_changed() {
    let error = refused_switch(
        Size::new(1_280, 1_024),
        ModeCandidate::new(2_560, 1_440, Rational::new(119_998, 1_000)),
        1610,
    );

    assert_eq!(error.code(), "windows_refused_display_mode");
    assert_eq!(
        error.message,
        "Windows does not accept a 1280 × 1024 game on a 2560 × 1440 signal at 120 Hz for this monitor. The screen was not changed."
    );
    assert_eq!(error.platform_code, Some(1610));
}

#[test]
fn complete_windows_snapshot_round_trips_through_json() {
    let snapshot = topology();

    let encoded = serde_json::to_string(&snapshot).unwrap();
    let decoded: WindowsDisplaySnapshot = serde_json::from_str(&encoded).unwrap();

    assert_eq!(decoded, snapshot);

    let mut legacy_value = serde_json::to_value(&snapshot).unwrap();
    legacy_value
        .as_object_mut()
        .unwrap()
        .remove("virtualRefreshRateAware");
    let legacy: WindowsDisplaySnapshot = serde_json::from_value(legacy_value).unwrap();
    assert!(!legacy.virtual_refresh_rate_aware);
}

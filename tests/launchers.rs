use stretchedx_lib::integrations::launchers::{Launcher, Target};
#[test]
fn unsafe_identifiers_never_reach_a_launcher() {
    for id in ["", "-help", "../game", "a&b", "foo:bar", "a b"] {
        assert!(Target::new(Launcher::HeroicEpic, id).is_none());
    }
}

use Launcher::*;
use stretchedx_lib::integrations::launchers::Dispatch;

#[test]
fn each_launcher_gets_only_its_own_arguments() {
    for (provider, id, program, args) in [
        (
            HeroicEpic,
            "Quail",
            "heroic",
            vec!["heroic://launch/legendary/Quail"],
        ),
        (HeroicGog, "123", "heroic", vec!["heroic://launch/gog/123"]),
        (Lutris, "42", "lutris", vec!["lutris:rungameid/42"]),
        (
            LutrisFlatpak,
            "42",
            "flatpak",
            vec!["run", "net.lutris.Lutris", "lutris:rungameid/42"],
        ),
        (
            HeroicGogFlatpak,
            "123",
            "flatpak",
            vec![
                "run",
                "com.heroicgameslauncher.hgl",
                "heroic://launch/gog/123",
            ],
        ),
        (
            HeroicEpicFlatpak,
            "Ab",
            "flatpak",
            vec![
                "run",
                "com.heroicgameslauncher.hgl",
                "heroic://launch/legendary/Ab",
            ],
        ),
        (
            BattleNet,
            "Pro",
            "Battle.net.exe",
            vec!["--exec=launch Pro"],
        ),
        (
            Gog,
            "123",
            "GalaxyClient.exe",
            vec![
                "/launchViaAutostart",
                "/gameId=123",
                "/command=runGame",
                "/path=C:\\My Games",
            ],
        ),
    ] {
        let target = Target::new(provider, id).unwrap();
        assert_eq!(
            target.dispatch(Some("C:\\My Games")),
            Some(Dispatch::Command(
                program,
                args.into_iter().map(String::from).collect()
            ))
        );
        let json = serde_json::to_string(&target).unwrap();
        assert_eq!(serde_json::from_str::<Target>(&json).unwrap(), target);
    }
    assert_eq!(
        Target::new(Epic, "ns:item:game").unwrap().dispatch(None),
        Some(Dispatch::Uri(
            "com.epicgames.launcher://apps/ns%3Aitem%3Agame?action=launch&silent=true".into()
        ))
    );
    assert!(Target::new(Gog, "123").unwrap().dispatch(None).is_none());
    assert!(Target::new(BattleNet, "agent").is_none());
    assert!(Target::new(Lutris, "0").is_none());
    assert!(Target::new(Epic, "a::b").is_none());
    assert!(serde_json::from_str::<Target>(r#"{"provider":"Lutris","id":"-x"}"#).is_err());
}

#[test]
fn battle_net_waits_for_a_cold_client_and_never_dispatches_after_timeout() {
    use stretchedx_lib::integrations::launchers::windows::launch_battle;
    for (counts, expected, seconds) in [
        (vec![5], vec![true], 0),
        (vec![3; 31], vec![true], 0),
        (vec![0, 2, 5, 5], vec![false, true], 7),
        (vec![0], vec![false], 30),
        (vec![0, 5, 0], vec![false], 6),
    ] {
        let mut calls = vec![];
        let mut elapsed = 0;
        let mut samples = counts.into_iter();
        let result = launch_battle(
            || Ok(samples.next().unwrap_or(0)),
            |launch| {
                calls.push(launch);
                Ok(())
            },
            |delay| elapsed += delay.as_secs(),
            || false,
        );
        assert_eq!(calls, expected);
        assert_eq!(elapsed, seconds);
        assert_eq!(result.is_ok(), calls.last() == Some(&true));
    }
}

#[test]
fn cancelling_while_battle_net_opens_does_not_send_the_game_request() {
    use stretchedx_lib::integrations::launchers::windows::launch_battle;
    let mut calls = vec![];
    let mut samples = [0, 5, 5].into_iter();
    let elapsed = std::cell::Cell::new(0);
    launch_battle(
        || Ok(samples.next().unwrap()),
        |launch| {
            calls.push(launch);
            Ok(())
        },
        |delay| elapsed.set(elapsed.get() + delay.as_secs()),
        || elapsed.get() >= 2,
    )
    .unwrap();
    assert_eq!(calls, [false]);
    assert_eq!(elapsed.get(), 2);
}

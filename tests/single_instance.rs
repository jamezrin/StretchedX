//! Two copies of the app must never manage the same screen.

use std::{
    fs::File,
    path::Path,
    sync::{Arc, Barrier, mpsc},
    thread,
    time::Duration,
};

use stretchedx_lib::system::single_instance::{Claim, Listener, claim, wait_for_ending_copy};
use tempfile::TempDir;

fn first(data: &Path) -> Listener {
    match claim(data, false, None).unwrap() {
        Claim::First(listener) => listener,
        Claim::AlreadyRunning => panic!("nothing else uses this folder"),
    }
}

/// A running copy, and what it was asked to do.
fn running(data: &Path) -> mpsc::Receiver<Option<String>> {
    let (asked, requests) = mpsc::channel();
    first(data).listen_for_activation(move |request| {
        let Activation::Show(token) = request else {
            panic!()
        };
        asked.send(token).unwrap()
    });
    requests
}

#[test]
fn only_the_first_claim_wins_even_when_both_start_together() {
    for _ in 0..50 {
        let data = TempDir::new().unwrap();
        let together = Arc::new(Barrier::new(2));
        let starts = [(); 2].map(|()| {
            let (together, data) = (Arc::clone(&together), data.path().to_owned());
            thread::spawn(move || {
                together.wait();
                claim(&data, false, None).unwrap()
            })
        });

        // Both results are kept until they are counted, as two running programs would.
        let claims = starts.map(|start| start.join().unwrap());

        let winners = claims.iter().filter(|c| matches!(c, Claim::First(_)));
        assert_eq!(winners.count(), 1);
    }
}

#[test]
fn a_second_start_asks_the_first_to_show_itself() {
    let data = TempDir::new().unwrap();
    let requests = running(data.path());

    for token in [Some("token"), None] {
        let second = claim(data.path(), true, token).unwrap();

        assert!(matches!(second, Claim::AlreadyRunning));
        let asked = requests.recv_timeout(Duration::from_secs(5)).unwrap();
        assert_eq!(asked.as_deref(), token);
    }
}

#[test]
fn a_start_during_the_others_start_up_is_not_lost() {
    let data = TempDir::new().unwrap();
    let listener = first(data.path());
    let second = {
        let data = data.path().to_owned();
        thread::spawn(move || claim(&data, true, Some("early")).unwrap())
    };
    thread::sleep(Duration::from_millis(100));

    let (asked, requests) = mpsc::channel();
    listener.listen_for_activation(move |request| {
        let Activation::Show(token) = request else {
            panic!()
        };
        asked.send(token).unwrap()
    });

    assert!(matches!(second.join().unwrap(), Claim::AlreadyRunning));
    assert_eq!(requests.recv().unwrap().as_deref(), Some("early"));
}

#[test]
fn a_minimised_second_start_stays_silent() {
    let data = TempDir::new().unwrap();
    let requests = running(data.path());

    let second = claim(data.path(), false, None).unwrap();

    assert!(matches!(second, Claim::AlreadyRunning));
    assert_eq!(
        requests.recv_timeout(Duration::from_millis(200)),
        Err(mpsc::RecvTimeoutError::Timeout)
    );
}

#[test]
fn copies_with_different_data_folders_do_not_meet() {
    let (one, other) = (TempDir::new().unwrap(), TempDir::new().unwrap());

    let _one = first(one.path());
    let _other = first(other.path());
}

#[test]
fn a_start_while_the_other_copy_is_ending_takes_over() {
    let data = TempDir::new().unwrap();
    let ending = File::create(data.path().join("running.lock")).unwrap();
    ending.lock().unwrap();
    let second = {
        let data = data.path().to_owned();
        thread::spawn(move || claim(&data, true, None).unwrap())
    };
    thread::sleep(Duration::from_millis(100));

    drop(ending);

    assert!(matches!(second.join().unwrap(), Claim::First(_)));
}

#[test]
fn the_app_can_start_again_after_it_ended() {
    let data = TempDir::new().unwrap();

    drop(first(data.path()));

    drop(first(data.path()));
}

/// What another program on this computer can do to the way in for second starts.
#[cfg(unix)]
mod disturbed {
    use std::{io::Write, os::unix::net::UnixStream};

    use super::*;

    #[test]
    fn a_silent_or_endless_connection_does_not_keep_others_out() {
        let data = TempDir::new().unwrap();
        let requests = running(data.path());
        let socket = data.path().join("running.sock");

        let _silent = UnixStream::connect(&socket).unwrap();
        let mut endless = UnixStream::connect(&socket).unwrap();
        // Stops with an error once the app hangs up.
        while endless.write_all(&[b'a'; 1024]).is_ok() {}
        claim(data.path(), true, Some("token")).unwrap();

        assert_eq!(requests.recv().unwrap().as_deref(), Some("token"));
    }

    #[test]
    fn the_app_starts_even_when_it_cannot_be_reached() {
        let data = TempDir::new().unwrap();
        std::fs::create_dir(data.path().join("running.sock")).unwrap();

        let _first = first(data.path());
    }

    #[test]
    fn a_socket_left_by_a_crash_is_replaced() {
        let data = TempDir::new().unwrap();
        let socket = data.path().join("running.sock");
        drop(std::os::unix::net::UnixListener::bind(&socket).unwrap());
        assert!(socket.exists());

        let requests = running(data.path());
        claim(data.path(), true, None).unwrap();

        assert_eq!(requests.recv().unwrap(), None);
    }
}

/// After an update the new program starts while the old one still ends.
#[test]
fn an_updated_program_waits_until_the_old_one_has_ended() {
    let data = TempDir::new().unwrap();
    wait_for_ending_copy(data.path());
    let ending = first(data.path());
    let folder = data.path().to_owned();
    let started = thread::spawn(move || {
        wait_for_ending_copy(&folder);
        claim(&folder, true, None).unwrap()
    });

    thread::sleep(Duration::from_millis(200));
    assert!(!started.is_finished());
    drop(ending);

    assert!(matches!(started.join().unwrap(), Claim::First(_)));
}

use stretchedx_lib::system::single_instance::{Activation, LaunchPreset, claim_launch};
use uuid::Uuid;

#[test]
fn a_delayed_listener_receives_the_shortcut_once_and_tokens_can_only_show() {
    let data = TempDir::new().unwrap();
    let listener = first(data.path());
    let launch = LaunchPreset::new(Uuid::new_v4(), Uuid::new_v4());
    let second = {
        let data = data.path().to_owned();
        thread::spawn(move || claim_launch(&data, launch).unwrap())
    };
    thread::sleep(Duration::from_millis(100));
    let (sent, received) = mpsc::channel();
    listener.listen_for_activation(move |request| sent.send(request).unwrap());
    assert!(matches!(second.join().unwrap(), Claim::AlreadyRunning));
    assert_eq!(received.recv().unwrap(), Activation::Launch(launch));
    let token = serde_json::to_string(&launch).unwrap();
    claim(data.path(), true, Some(&token)).unwrap();
    assert_eq!(received.recv().unwrap(), Activation::Show(Some(token)));
    assert!(claim(data.path(), true, Some("\0SX1 fake")).is_err());
    assert!(received.try_recv().is_err());
}

#[test]
fn only_two_saved_ids_are_accepted_as_shortcut_arguments() {
    let game = Uuid::new_v4().to_string();
    let preset = Uuid::new_v4().to_string();
    let parse = |args: &[&str]| {
        LaunchPreset::parse(
            &args
                .iter()
                .map(std::ffi::OsString::from)
                .collect::<Vec<_>>(),
        )
    };
    let launch = parse(&["--launch-preset", &game, &preset])
        .unwrap()
        .unwrap();
    assert_eq!(launch.profile.to_string(), game);
    assert_eq!(launch.preset.to_string(), preset);
    for args in [
        vec!["--launch-preset"],
        vec!["--launch-preset", &game, "bad"],
        vec!["--launch-preset", &game, &preset, "anything"],
        vec!["--updated", "--launch-preset", &game, &preset],
    ] {
        assert!(parse(&args).is_err());
    }
    assert!(parse(&["--updated"]).unwrap().is_none());
}

#[cfg(unix)]
#[test]
fn an_old_reply_or_lost_reply_never_resends_the_launch() {
    use std::{
        io::{Read, Write},
        os::unix::net::UnixListener,
    };
    for reply in [b"\n".as_slice(), b""] {
        let data = TempDir::new().unwrap();
        let lock = File::create(data.path().join("running.lock")).unwrap();
        lock.lock().unwrap();
        let server = UnixListener::bind(data.path().join("running.sock")).unwrap();
        let client = {
            let folder = data.path().to_owned();
            thread::spawn(move || {
                claim_launch(&folder, LaunchPreset::new(Uuid::new_v4(), Uuid::new_v4()))
            })
        };
        let (mut stream, _) = server.accept().unwrap();
        let mut bytes = [0; 4096];
        assert!(stream.read(&mut bytes).unwrap() > 0);
        stream.write_all(reply).unwrap();
        drop(stream);
        let Err(error) = client.join().unwrap() else {
            panic!("no receipt")
        };
        if !reply.is_empty() {
            assert!(error.to_string().contains("didn’t launch"));
        }
        server.set_nonblocking(true).unwrap();
        assert!(server.accept().is_err());
    }
}

#[cfg(unix)]
#[test]
fn invalid_or_expired_launch_messages_never_reach_the_window() {
    use std::{
        io::{Read, Write},
        os::unix::net::UnixStream,
    };
    let data = TempDir::new().unwrap();
    let (tx, rx) = mpsc::channel();
    first(data.path()).listen_for_activation(move |request| tx.send(request).unwrap());
    let mut launch = LaunchPreset::new(Uuid::new_v4(), Uuid::new_v4());
    let mut extra = serde_json::json!(launch);
    extra["program"] = serde_json::json!("untrusted");
    launch.expires = 0;
    for message in [
        format!("SX1 {extra}\n"),
        format!("SX1 {}\n", serde_json::json!(launch)),
        "SX2 {}\n".into(),
        "SX1 broken\n".into(),
    ] {
        let mut stream = UnixStream::connect(data.path().join("running.sock")).unwrap();
        stream
            .write_all(&[b"\xff".as_slice(), message.as_bytes()].concat())
            .unwrap();
        assert!(stream.read_exact(&mut [0]).is_err());
    }
    claim(data.path(), true, None).unwrap();
    assert_eq!(rx.recv().unwrap(), Activation::Show(None));
    assert!(rx.try_recv().is_err());
}

#[cfg(unix)]
#[test]
fn an_old_listener_cannot_forward_a_launch_as_a_wayland_token() {
    use std::{
        io::{BufRead, BufReader},
        os::unix::net::UnixListener,
    };
    let data = TempDir::new().unwrap();
    let lock = File::create(data.path().join("running.lock")).unwrap();
    lock.lock().unwrap();
    let server = UnixListener::bind(data.path().join("running.sock")).unwrap();
    let folder = data.path().to_owned();
    let client = thread::spawn(move || {
        claim_launch(&folder, LaunchPreset::new(Uuid::new_v4(), Uuid::new_v4()))
    });
    let (stream, _) = server.accept().unwrap();
    let mut token = String::new();
    let parsed = BufReader::new(stream).read_line(&mut token);
    assert_eq!(parsed.unwrap_err().kind(), std::io::ErrorKind::InvalidData);
    let Err(error) = client.join().unwrap() else {
        panic!("no receipt")
    };
    assert!(error.to_string().contains("older version"));
}

#[test]
fn a_normal_start_takes_over_when_a_connected_listener_exits_without_replying() {
    let data = TempDir::new().unwrap();
    let listener = first(data.path());
    let folder = data.path().to_owned();
    let second = thread::spawn(move || claim(&folder, true, None).unwrap());
    thread::sleep(Duration::from_millis(100));
    drop(listener);
    assert!(matches!(second.join().unwrap(), Claim::First(_)));
}

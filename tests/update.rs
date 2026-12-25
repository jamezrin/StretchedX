//! Getting a new version, from the signed file to the program in its place.

use std::{
    collections::HashMap,
    fs,
    io::{BufRead, BufReader, Write},
    net::TcpListener,
    path::PathBuf,
    thread,
};

use base64::{Engine as _, engine::general_purpose::STANDARD};
use ed25519_dalek::{Signer, SigningKey};
use serde_json::{Value, json};
use sha2::{Digest, Sha256};
use stretchedx_lib::update::{self, ChangeKind, Release, Updater};
use tempfile::TempDir;

const NEW: &[u8] = b"the new program";

/// Answers every request with the file of that name, until the test ends.
fn serve(files: HashMap<String, Vec<u8>>) -> String {
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let address = format!("http://{}", listener.local_addr().unwrap());
    thread::spawn(move || {
        for stream in listener.incoming() {
            let mut stream = stream.unwrap();
            let mut lines = BufReader::new(stream.try_clone().unwrap()).lines();
            let request = lines.next().unwrap().unwrap();
            while lines.next().is_some_and(|line| !line.unwrap().is_empty()) {}
            let (status, body) = match files.get(request.split(' ').nth(1).unwrap()) {
                Some(body) => ("200 OK", body.as_slice()),
                None => ("404 Not Found", &[][..]),
            };
            let length = body.len();
            let _ = write!(
                stream,
                "HTTP/1.1 {status}\r\nContent-Length: {length}\r\nConnection: close\r\n\r\n"
            );
            let _ = stream.write_all(body);
        }
    });
    address
}

fn signer() -> SigningKey {
    SigningKey::from_bytes(&[1; 32])
}

fn signed(payload: &Value) -> Vec<u8> {
    let payload = payload.to_string();
    let signature = STANDARD.encode(signer().sign(payload.as_bytes()).to_bytes());
    json!({ "payload": payload, "signature": signature })
        .to_string()
        .into_bytes()
}

struct Setup {
    folder: TempDir,
    updater: Updater,
}

impl Setup {
    /// A program of version 1.2.0, and a server that has `feed` and `program`.
    fn new(feed: Vec<u8>, program: &[u8]) -> Self {
        let folder = TempDir::new().unwrap();
        let running = folder.path().join("stretchedx.exe");
        fs::write(&running, "the old program").unwrap();
        let address = serve(HashMap::from([
            ("/latest.json".into(), feed),
            ("/program".into(), program.to_vec()),
        ]));
        let updater = Updater {
            feed: format!("{address}/latest.json"),
            key: STANDARD.encode(signer().verifying_key().to_bytes()),
            platform: "linux-x64",
            version: "1.2.0",
            program: running,
        };
        Self { folder, updater }
    }

    fn release(&self) -> Release {
        let mut release = offer("1.10.0").look().unwrap();
        release.program.url = self.updater.feed.replace("latest.json", "program");
        release
    }

    fn program(&self) -> PathBuf {
        self.updater.program.clone()
    }

    fn files(&self) -> Vec<String> {
        let files = fs::read_dir(self.folder.path()).unwrap();
        let mut names: Vec<_> = files
            .map(|file| file.unwrap().file_name().into_string().unwrap())
            .collect();
        names.sort();
        names
    }
}

struct Offer(Vec<u8>);

fn offer(version: &str) -> Offer {
    let sha256: String = Sha256::digest(NEW)
        .iter()
        .map(|byte| format!("{byte:02x}"))
        .collect();
    Offer(signed(&json!({
        "version": version,
        "page": "https://example.com/release",
        "programs": {
            "linux-x64": { "url": "https://example.com", "size": NEW.len(), "sha256": sha256 },
        },
    })))
}

impl Offer {
    fn look(self) -> Option<Release> {
        Setup::new(self.0, NEW).updater.look().unwrap()
    }
}

#[test]
fn the_app_reads_what_the_release_script_writes() {
    let made: Value = serde_json::from_str(include_str!("fixtures/latest.json")).unwrap();
    let mut setup = Setup::new(made["feed"].to_string().into_bytes(), NEW);
    setup.updater.key = made["key"].as_str().unwrap().into();

    let release = setup.updater.look().unwrap().unwrap();

    assert_eq!(release.version, "9.8.7");
    assert_eq!(
        release.page,
        "https://github.com/jamezrin/StretchedX/releases/tag/v9.8.7"
    );
    assert_eq!(release.notes.description.as_deref(), Some("Hello."));
    let kinds: Vec<_> = release.notes.changes.iter().map(|c| c.kind).collect();
    assert_eq!(kinds, [ChangeKind::Fixed, ChangeKind::New]);
    assert_eq!(release.program.size, 5);
    assert!(release.program.url.ends_with("-9.8.7-linux-x64.update"));
}

#[test]
fn only_a_higher_version_is_an_update() {
    for (version, newer) in [
        ("1.2.0", false),
        ("1.1.9", false),
        ("0.9.0", false),
        ("1.2.1", true),
        ("1.10.0", true),
        ("2.0.0", true),
    ] {
        assert_eq!(offer(version).look().is_some(), newer, "{version}");
    }
}

#[test]
fn nothing_without_the_projects_signature_is_believed() {
    let good: Value = serde_json::from_slice(&offer("1.10.0").0).unwrap();
    let mut changed = good.clone();
    changed["payload"] = good["payload"]
        .as_str()
        .unwrap()
        .replace("1.10.0", "1.11.0")
        .into();
    let mut unsigned = good.clone();
    unsigned["signature"] = "".into();
    for file in [changed, unsigned] {
        let error = Setup::new(file.to_string().into_bytes(), NEW)
            .updater
            .look()
            .unwrap_err();
        assert_eq!(error.code(), "update_not_signed");
    }

    let mut other = Setup::new(good.to_string().into_bytes(), NEW);
    other.updater.key =
        STANDARD.encode(SigningKey::from_bytes(&[2; 32]).verifying_key().to_bytes());
    let error = other.updater.look().unwrap_err();
    assert_eq!(error.code(), "update_not_signed");
}

#[test]
fn a_missing_release_and_a_missing_connection_are_told_apart() {
    let mut setup = Setup::new(Vec::new(), NEW);
    setup.updater.feed = setup.updater.feed.replace("latest", "other");
    assert_eq!(
        setup.updater.look().unwrap_err().code(),
        "update_not_published"
    );
    // Nobody listens on a port that was just given back.
    let port = TcpListener::bind("127.0.0.1:0")
        .and_then(|listener| listener.local_addr())
        .unwrap()
        .port();
    setup.updater.feed = format!("http://127.0.0.1:{port}/latest.json");
    assert_eq!(
        setup.updater.look().unwrap_err().code(),
        "update_unreachable"
    );
}

#[test]
fn a_new_version_takes_over_when_the_app_ends() {
    let setup = Setup::new(Vec::new(), NEW);
    let program = setup.program();

    setup.updater.download(&setup.release()).unwrap();
    assert_eq!(fs::read(&program).unwrap(), b"the old program");

    assert!(update::finish(&program).unwrap());
    assert_eq!(fs::read(&program).unwrap(), NEW);
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        let mode = fs::metadata(&program).unwrap().permissions().mode();
        assert_eq!(mode & 0o777, 0o755);
    }
    update::clean_up(&program);
    assert_eq!(setup.files(), ["stretchedx.exe"]);
    assert!(!update::finish(&program).unwrap());
}

#[test]
fn a_damaged_or_cut_off_download_changes_nothing() {
    for program in [&b"another program"[..], &NEW[..4]] {
        let setup = Setup::new(Vec::new(), program);

        let error = setup.updater.download(&setup.release()).unwrap_err();

        assert_eq!(error.code(), "update_damaged");
        assert_eq!(setup.files(), ["stretchedx.exe"]);
        assert!(!update::finish(&setup.program()).unwrap());
    }
}

#[test]
fn a_program_in_a_folder_it_cannot_write_to_says_so() {
    let mut setup = Setup::new(Vec::new(), NEW);
    // Also true for someone who may write everywhere, unlike a protected folder.
    setup.updater.program = setup.folder.path().join("gone").join("stretchedx.exe");

    let error = setup.updater.download(&setup.release()).unwrap_err();

    assert_eq!(error.code(), "update_folder_closed");
}

#[test]
fn an_update_that_was_never_used_is_deleted_at_the_next_start() {
    let setup = Setup::new(Vec::new(), NEW);
    setup.updater.download(&setup.release()).unwrap();
    assert_eq!(setup.files().len(), 2);

    update::clean_up(&setup.program());

    assert_eq!(setup.files(), ["stretchedx.exe"]);
}

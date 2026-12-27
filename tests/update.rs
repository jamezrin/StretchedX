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
    serve_on(listener, files);
    address
}

fn serve_on(listener: TcpListener, files: HashMap<String, Vec<u8>>) {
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
}

fn signer() -> SigningKey {
    SigningKey::from_bytes(&[1; 32])
}

/// Signs pre-releases.
fn tester() -> SigningKey {
    SigningKey::from_bytes(&[3; 32])
}

fn signed(payload: &Value) -> Vec<u8> {
    signed_by(&signer(), payload)
}

fn signed_by(key: &SigningKey, payload: &Value) -> Vec<u8> {
    let payload = payload.to_string();
    let signature = STANDARD.encode(key.sign(payload.as_bytes()).to_bytes());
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
            list: format!("{address}/releases"),
            prerelease_key: STANDARD.encode(tester().verifying_key().to_bytes()),
            version: "1.2.0",
            build: None,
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
        Setup::new(self.0, NEW).updater.look(false).unwrap()
    }
}

#[test]
fn the_app_reads_what_the_release_script_writes() {
    let made: Value = serde_json::from_str(include_str!("fixtures/latest.json")).unwrap();
    let mut setup = Setup::new(made["feed"].to_string().into_bytes(), NEW);
    setup.updater.key = made["key"].as_str().unwrap().into();

    let release = setup.updater.look(false).unwrap().unwrap();

    assert_eq!(release.version, "9.8.7");
    assert!(!release.prerelease);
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
            .look(false)
            .unwrap_err();
        assert_eq!(error.code(), "update_not_signed");
    }

    let mut other = Setup::new(good.to_string().into_bytes(), NEW);
    other.updater.key =
        STANDARD.encode(SigningKey::from_bytes(&[2; 32]).verifying_key().to_bytes());
    let error = other.updater.look(false).unwrap_err();
    assert_eq!(error.code(), "update_not_signed");
}

#[test]
fn a_missing_release_and_a_missing_connection_are_told_apart() {
    let mut setup = Setup::new(Vec::new(), NEW);
    setup.updater.feed = setup.updater.feed.replace("latest", "other");
    assert_eq!(
        setup.updater.look(false).unwrap_err().code(),
        "update_not_published"
    );
    // Nobody listens on a port that was just given back.
    let port = TcpListener::bind("127.0.0.1:0")
        .and_then(|listener| listener.local_addr())
        .unwrap()
        .port();
    setup.updater.feed = format!("http://127.0.0.1:{port}/latest.json");
    assert_eq!(
        setup.updater.look(false).unwrap_err().code(),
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

/// The version and the build of something that was built.
type Built = (&'static str, u64);

/// What someone who runs `running` is offered, as its version, its build and whether it is a
/// pre-release.
fn offered(
    running: (&'static str, Option<u64>),
    released: Built,
    candidates: &[Built],
    include: bool,
) -> Option<(String, String, bool)> {
    let payload = |(version, build): Built| {
        json!({
            "version": version,
            "build": build,
            "page": "",
            "programs": { "linux-x64": { "url": build.to_string(), "size": 1, "sha256": "" } },
        })
    };
    let mut files = HashMap::from([("/latest.json".into(), signed(&payload(released)))]);
    for candidate in candidates {
        let file = signed_by(&tester(), &payload(*candidate));
        files.insert(format!("/{}", candidate.0), file);
    }
    let listing = TcpListener::bind("127.0.0.1:0").unwrap();
    let address = format!("http://{}", listing.local_addr().unwrap());
    let candidates = candidates.iter().map(|(version, _)| {
        json!({ "tag_name": format!("v{version}"), "prerelease": true, "assets": [
            { "name": "SHA256SUMS", "browser_download_url": "" },
            { "name": "prerelease.json", "browser_download_url": format!("{address}/{version}") },
        ]})
    });
    // One that is out already, and one that was never signed for the app.
    let others = [
        json!({ "tag_name": "v99.0.0", "prerelease": true, "assets": [] }),
        json!({ "tag_name": "v98.0.0", "prerelease": false, "assets": [
            { "name": "prerelease.json", "browser_download_url": "" },
        ]}),
    ];
    let list: Vec<_> = others.into_iter().chain(candidates).collect();
    files.insert("/releases".into(), json!(list).to_string().into_bytes());
    serve_on(listing, files);
    let mut setup = Setup::new(Vec::new(), NEW);
    setup.updater.feed = format!("{address}/latest.json");
    setup.updater.list = format!("{address}/releases");
    (setup.updater.version, setup.updater.build) = running;
    let release = setup.updater.look(include).unwrap()?;
    Some((release.version, release.program.url, release.prerelease))
}

fn found(version: &str, build: u64, prerelease: bool) -> Option<(String, String, bool)> {
    Some((version.into(), build.to_string(), prerelease))
}

#[test]
fn only_those_who_want_pre_releases_are_offered_them() {
    let running = ("1.1.0", Some(10));
    let released = ("1.1.0", 10);
    let candidates = [("1.2.0", 20)];

    assert_eq!(offered(running, released, &candidates, false), None);
    assert_eq!(
        offered(running, released, &candidates, true),
        found("1.2.0", 20, true)
    );
}

#[test]
fn a_pre_release_moves_on_to_the_next_one_of_its_version() {
    let released = ("1.1.0", 10);
    let running = ("1.2.0", Some(20));

    assert_eq!(
        offered(running, released, &[("1.2.0", 21)], true),
        found("1.2.0", 21, true)
    );
    for build in [19, 20] {
        assert_eq!(offered(running, released, &[("1.2.0", build)], true), None);
    }
}

#[test]
fn a_pre_release_moves_on_to_the_release_of_its_version() {
    let running = ("1.2.0", Some(20));
    for include in [true, false] {
        // An older run that was started again can leave a release with the lower number.
        for build in [19, 21] {
            assert_eq!(
                offered(running, ("1.2.0", build), &[], include),
                found("1.2.0", build, false)
            );
        }
        // The release is the last candidate itself.
        assert_eq!(offered(running, ("1.2.0", 20), &[], include), None);
    }
}

#[test]
fn a_pre_release_moves_on_to_whatever_has_the_highest_version() {
    let running = ("1.2.0", Some(20));

    assert_eq!(
        offered(running, ("1.3.0", 30), &[("1.2.0", 21)], true),
        found("1.3.0", 30, false)
    );
    assert_eq!(
        offered(
            running,
            ("1.2.0", 21),
            &[("1.2.1", 31), ("1.10.0", 30)],
            true
        ),
        found("1.10.0", 30, true)
    );
    // What is out goes before a candidate of the same version that is still listed.
    assert_eq!(
        offered(running, ("1.3.0", 30), &[("1.3.0", 31)], true),
        found("1.3.0", 30, false)
    );
    assert_eq!(offered(running, ("1.1.0", 40), &[], true), None);
}

#[test]
fn a_program_that_someone_built_is_not_replaced_by_the_same_version() {
    let running = ("1.2.0", None);

    assert_eq!(
        offered(running, ("1.2.0", 20), &[("1.2.0", 21)], true),
        None
    );
}

#[test]
fn the_key_for_pre_releases_cannot_sign_a_release() {
    let payload = json!({ "version": "9.0.0", "page": "", "programs": {} });
    let setup = Setup::new(signed_by(&tester(), &payload), NEW);

    let error = setup.updater.look(false).unwrap_err();

    assert_eq!(error.code(), "update_not_signed");
}

#[test]
fn a_release_is_still_offered_when_the_list_cannot_be_read() {
    // The server has no list.
    let setup = Setup::new(offer("1.10.0").0, NEW);
    assert!(setup.updater.look(true).unwrap().is_some());

    let setup = Setup::new(offer("1.2.0").0, NEW);
    assert!(setup.updater.look(true).is_err());
}

#[test]
fn a_pre_release_that_was_replaced_since_says_so() {
    let setup = Setup::new(Vec::new(), b"a newer build");
    let mut release = setup.release();
    release.prerelease = true;
    let error = setup.updater.download(&release).unwrap_err();
    assert_eq!(error.code(), "update_replaced");

    release.program.url.push_str("-gone");
    let error = setup.updater.download(&release).unwrap_err();
    assert_eq!(error.code(), "update_replaced");
    assert_eq!(setup.files(), ["stretchedx.exe"]);
}

//! The real updater plugin with the settings of tauri.conf.json, against a
//! server on this machine. The files are in test/fixtures/updater. No test
//! starts an installer, and setup.bin could not run.

use std::{
    fs,
    io::{BufRead, BufReader, Write},
    net::TcpListener,
    path::Path,
    sync::{Arc, Mutex},
    thread,
};

use huddle_core::snapshot::Launch;
use serde_json::{Value, json};
use tauri::{
    App,
    test::{MockRuntime, mock_builder},
};
use token_huddle::{refresh::Refresher, releases::Releases, updates::Updater};

fn fixture(name: &str) -> Vec<u8> {
    let folder = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../test/fixtures/updater");
    fs::read(folder.join(name)).unwrap()
}

fn text(name: &str) -> String {
    String::from_utf8(fixture(name)).unwrap()
}

type Requests = Arc<Mutex<Vec<String>>>;

struct Server {
    address: String,
    /// The head of every request.
    requests: Requests,
}

impl Server {
    /// `answer` gives the status and the body for a path.
    fn new(answer: impl Fn(&str) -> (u16, Vec<u8>) + Send + 'static) -> Self {
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let address = format!("http://{}", listener.local_addr().unwrap());
        let requests = Requests::default();
        let log = requests.clone();
        thread::spawn(move || {
            for stream in listener.incoming() {
                let mut stream = stream.unwrap();
                let lines = BufReader::new(stream.try_clone().unwrap()).lines();
                let head: Vec<String> = lines
                    .map_while(Result::ok)
                    .take_while(|line| !line.is_empty())
                    .collect();
                let path = head[0].split(' ').nth(1).unwrap().to_owned();
                log.lock().unwrap().push(head.join("\n"));
                let (status, body) = answer(&path);
                let head = format!(
                    "HTTP/1.1 {status} X\r\nContent-Length: {}\r\nConnection: close\r\n\r\n",
                    body.len()
                );
                let _ = stream.write_all(&[head.as_bytes(), &body].concat());
            }
        });
        Self { address, requests }
    }

    fn paths(&self) -> Vec<String> {
        let requests = self.requests.lock().unwrap();
        let path = |head: &String| head.split(' ').nth(1).unwrap().to_owned();
        requests.iter().map(path).collect()
    }
}

/// A release of `version` whose installer has this signature.
#[derive(Clone)]
struct Release {
    version: &'static str,
    signature: &'static str,
    /// Where latest.json says that the installer is.
    folder: &'static str,
    installer: Vec<u8>,
    /// Releases of 0.1.x have no latest.json.
    has_latest_json: bool,
}

fn release() -> Release {
    Release {
        version: "99.0.0",
        signature: "setup-99.0.0.sig",
        folder: "releases/download/v99.0.0",
        installer: fixture("setup.bin"),
        has_latest_json: true,
    }
}

/// The app at `current`, and a server like GitHub with only this release.
struct Huddle {
    releases: Releases<MockRuntime>,
    server: Server,
    _app: App<MockRuntime>,
    _dir: tempfile::TempDir,
}

fn huddle(current: &str, release: Release) -> Huddle {
    let host = Arc::new(Mutex::new(String::new()));
    let address = host.clone();
    let server = Server::new(move |path| {
        let Release {
            version,
            signature,
            folder,
            installer,
            has_latest_json,
        } = &release;
        match path {
            "/releases/latest/download/latest.json" if *has_latest_json => {
                let host = host.lock().unwrap();
                let file = json!({
                    "signature": text(signature),
                    "url": format!("{host}/{folder}/setup.exe"),
                });
                let latest = json!({ "version": version, "platforms": { "windows-x86_64": file } });
                (200, latest.to_string().into_bytes())
            }
            path if path.ends_with("/setup.exe") => (200, installer.clone()),
            _ => (404, Vec::new()),
        }
    });
    address.lock().unwrap().clone_from(&server.address);

    let mut context = tauri::generate_context!();
    context.package_info_mut().version = current.parse().unwrap();
    let config = context.config_mut().plugins.0.get_mut("updater").unwrap();
    // Only the server and the key differ from the app's own settings.
    let endpoint = config["endpoints"][0].as_str().unwrap();
    let path = endpoint
        .strip_prefix("https://github.com/arkaslittlemind/token-huddle/")
        .unwrap();
    config["endpoints"] = json!([format!("{}/{path}", server.address)]);
    config["pubkey"] = Value::from(text("public-key.txt"));
    let dir = tempfile::tempdir().unwrap();
    let app = token_huddle::builder_with(
        mock_builder().plugin(tauri_plugin_updater::Builder::new().build()),
        dir.path().join("settings.json"),
        Launch::default(),
        Refresher::new(Vec::new()),
    )
    .build(context)
    .unwrap();
    Huddle {
        releases: Releases::new(app.handle()),
        server,
        _app: app,
        _dir: dir,
    }
}

#[test]
fn a_newer_release_is_found_and_only_a_download_fetches_its_signed_installer() {
    let huddle = huddle("0.2.0", release());
    assert_eq!(huddle.releases.check(), Ok(Some("99.0.0".into())));
    let latest = "/releases/latest/download/latest.json";
    assert_eq!(huddle.server.paths(), [latest]);

    let percent = Mutex::new(Vec::new());
    let progress = |now| percent.lock().unwrap().push(now);
    assert!(huddle.releases.download("99.0.0", &progress).is_ok());
    assert_eq!(percent.lock().unwrap().last(), Some(&100.0));
    let setup = "/releases/download/v99.0.0/setup.exe";
    assert_eq!(huddle.server.paths(), [latest, setup]);
}

#[test]
fn the_requests_say_nothing_about_the_user_or_the_installed_version() {
    let huddle = huddle("0.2.0", release());
    huddle.releases.check().unwrap();
    assert!(huddle.releases.download("99.0.0", &|_| {}).is_ok());
    assert_eq!(huddle.server.paths().len(), 2);
    for head in huddle.server.requests.lock().unwrap().iter() {
        let mut names: Vec<String> = head
            .lines()
            .skip(1)
            .map(|line| line.split(':').next().unwrap().to_lowercase())
            .collect();
        names.sort();
        assert_eq!(names, ["accept", "host", "user-agent"], "{head}");
        assert!(head.contains("tauri-plugin-updater/"), "{head}");
        assert!(!head.contains("0.2.0"), "{head}");
    }
}

#[test]
fn an_installer_that_is_not_signed_for_this_version_with_this_key_is_refused() {
    let mut changed = release();
    changed.installer[0] ^= 1;
    for (what, release, error) in [
        ("a changed file", changed, "signature"),
        (
            "another key",
            Release {
                signature: "setup-other-key.sig",
                ..release()
            },
            "key",
        ),
        (
            "an old release that is offered as new",
            Release {
                signature: "setup-98.0.0.sig",
                ..release()
            },
            "signed for version 98.0.0",
        ),
        (
            "a signature without a version",
            Release {
                signature: "setup-no-version.sig",
                ..release()
            },
            "does not specify the version",
        ),
    ] {
        let huddle = huddle("0.2.0", release);
        assert_eq!(huddle.releases.check(), Ok(Some("99.0.0".into())), "{what}");
        let refused = huddle.releases.download("99.0.0", &|_| {}).err();
        let refused = refused.unwrap_or_else(|| panic!("{what} was accepted"));
        assert!(refused.contains(error), "{what}: {refused}");
    }
}

#[test]
fn only_a_newer_version_is_offered_and_a_pre_release_only_to_a_pre_release() {
    let at = |version| Release {
        version,
        ..release()
    };
    let folder = |version, folder| Release {
        version,
        folder,
        ..release()
    };
    for (current, release, offered) in [
        ("99.0.0", at("99.0.0"), None),
        ("99.0.1", at("99.0.0"), None),
        ("99.0.0-rc.1", at("99.0.0"), Some("99.0.0")),
        ("0.2.0", at("99.0.0-rc.1"), None),
        (
            "99.0.0-rc.1",
            folder("99.0.0-rc.2", "releases/download/v99.0.0-rc.2"),
            Some("99.0.0-rc.2"),
        ),
    ] {
        let found = huddle(current, release.clone()).releases.check();
        let offered = Ok(offered.map(str::to_owned));
        assert_eq!(found, offered, "{current} to {}", release.version);
    }
}

#[test]
fn an_installer_outside_the_release_of_its_version_is_never_offered() {
    for folder in [
        "other/releases/download/v99.0.0",
        "releases/download/v98.0.0",
        "releases/download/v99.0.0/../../../evil",
    ] {
        let release = Release {
            folder,
            ..release()
        };
        let huddle = huddle("0.2.0", release);
        assert!(huddle.releases.check().is_err(), "{folder}");
        assert!(huddle.releases.download("99.0.0", &|_| {}).is_err());
        assert_eq!(huddle.server.paths().len(), 1, "{folder}");
    }
}

/// What a check gets while the newest release is one of 0.1.x.
#[test]
fn a_release_without_latest_json_is_an_error() {
    let release = Release {
        has_latest_json: false,
        ..release()
    };
    assert!(huddle("0.2.0", release).releases.check().is_err());
}

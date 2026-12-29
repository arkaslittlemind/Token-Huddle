//! When the app removes the download cache of 0.1.x at its start, with
//! throwaway folders and a throwaway registry key. `reg.exe` prepares the key.
//! What is removed is in core/tests/updater_cache.rs.
#![cfg(windows)]

use std::{
    env, fs,
    path::{Path, PathBuf},
    process::Command,
    sync::atomic::{AtomicU32, Ordering},
};

use huddle_core::snapshot::Launch;
use tempfile::TempDir;
use token_huddle::updater_cache::{Start, remove};

/// The keys of 0.1.4 on a real computer.
const ELECTRON: [&str; 2] = [
    r"03d69dd4-444d-501f-93fc-56f85b5301e8",
    r"Microsoft\Windows\CurrentVersion\Uninstall\03d69dd4-444d-501f-93fc-56f85b5301e8",
];
const TAURI: &str = r"Microsoft\Windows\CurrentVersion\Uninstall\Token Huddle";

fn reg(args: &[&str]) {
    let output = Command::new("reg").args(args).output().unwrap();
    assert!(output.status.success(), "{output:?}");
}

/// A computer after the move: the Tauri build is installed, 0.1.x is gone, and
/// its cache is still there.
struct Computer {
    local_app_data: TempDir,
    /// Stands in for `HKCU\Software`.
    software: String,
}

impl Computer {
    fn new() -> Self {
        static COUNT: AtomicU32 = AtomicU32::new(0);
        let count = COUNT.fetch_add(1, Ordering::Relaxed);
        let computer = Self {
            // Not a plain name, as in a real user folder.
            local_app_data: tempfile::Builder::new()
                .prefix("Jürgen 漢 ")
                .tempdir()
                .unwrap(),
            software: format!(
                r"Software\Token Huddle test cache {} {count}",
                std::process::id()
            ),
        };
        for file in [
            "Token Huddle/token-huddle.exe",
            "Another folder/token-huddle.exe",
            "token-huddle-updater/installer.exe",
        ] {
            let file = computer.path(file);
            fs::create_dir_all(file.parent().unwrap()).unwrap();
            fs::write(file, "x").unwrap();
        }
        computer.register(&computer.path("Token Huddle"));
        computer
    }

    fn path(&self, name: &str) -> PathBuf {
        self.local_app_data.path().join(name)
    }

    fn key(&self, name: &str) -> String {
        format!(r"HKCU\{}\{name}", self.software)
    }

    /// As Tauri's setup writes it: the folder in quotes.
    fn register(&self, folder: &Path) {
        let folder = format!(r#"\"{}\""#, folder.display());
        let key = self.key(TAURI);
        // `reg.exe` reads its own command line, so the quotes need these.
        use std::os::windows::process::CommandExt;
        let output = Command::new("reg")
            .raw_arg(format!(
                r#"add "{key}" /v InstallLocation /t REG_SZ /d "{folder}" /f"#
            ))
            .output()
            .unwrap();
        assert!(output.status.success(), "{output:?}");
    }

    /// A normal start of the installed app.
    fn start(&self) -> Start {
        Start {
            debug: false,
            portable: false,
            launch: Launch::default(),
            exe: self.path("Token Huddle/token-huddle.exe"),
            local_app_data: self.local_app_data.path().to_owned(),
            software: self.software.clone(),
        }
    }

    fn has_cache(&self) -> bool {
        self.path("token-huddle-updater/installer.exe").exists()
    }
}

impl Drop for Computer {
    fn drop(&mut self) {
        reg(&["delete", &format!(r"HKCU\{}", self.software), "/f"]);
    }
}

#[test]
fn a_start_of_the_installed_app_removes_the_cache() {
    let computer = Computer::new();

    remove(&computer.start());

    assert!(!computer.has_cache());
    assert!(computer.path("Token Huddle/token-huddle.exe").exists());
}

#[test]
fn the_path_may_be_written_in_another_way() {
    let computer = Computer::new();
    let exe = computer.path("TOKEN HUDDLE/../token huddle/Token-Huddle.EXE");

    remove(&Start {
        exe,
        ..computer.start()
    });

    assert!(!computer.has_cache());
}

/// Either key can be what is left of an uninstall that failed.
#[test]
fn the_cache_stays_while_0_1_x_is_installed() {
    for key in ELECTRON {
        let computer = Computer::new();
        reg(&["add", &computer.key(key), "/f"]);

        remove(&computer.start());

        assert!(computer.has_cache(), "{key}");

        reg(&["delete", &computer.key(key), "/f"]);
        remove(&computer.start());

        assert!(!computer.has_cache(), "{key}");
    }
}

#[test]
fn no_other_kind_of_run_removes_it() {
    let computer = Computer::new();
    let launch = |demo, force_local| Launch { demo, force_local };
    for (run, start) in [
        (
            "debug build",
            Start {
                debug: true,
                ..computer.start()
            },
        ),
        (
            "portable",
            Start {
                portable: true,
                ..computer.start()
            },
        ),
        (
            "demo",
            Start {
                launch: launch(true, false),
                ..computer.start()
            },
        ),
        // scripts/profile-tauri.js starts the app like this.
        (
            "memory gate",
            Start {
                launch: launch(false, true),
                ..computer.start()
            },
        ),
        (
            "a release build that is not the installed one",
            Start {
                exe: computer.path("Another folder/token-huddle.exe"),
                ..computer.start()
            },
        ),
        (
            "a file that does not exist",
            Start {
                exe: computer.path("Nowhere/token-huddle.exe"),
                ..computer.start()
            },
        ),
    ] {
        remove(&start);

        assert!(computer.has_cache(), "{run}");
    }
}

#[test]
fn without_a_registered_install_it_stays() {
    let computer = Computer::new();
    computer.register(&computer.path("Nowhere"));
    remove(&computer.start());
    assert!(computer.has_cache(), "another folder is registered");

    reg(&["delete", &computer.key(TAURI), "/f"]);
    remove(&computer.start());
    assert!(computer.has_cache(), "nothing is registered");
}

/// What `run()` hands over: the real places, and that this is a debug build.
#[cfg(debug_assertions)]
#[test]
fn this_run_is_a_debug_build_with_the_real_places() {
    let start = Start::this_run(Launch::default()).unwrap();

    assert!(start.debug);
    assert_eq!(start.portable, cfg!(feature = "portable"));
    assert_eq!(start.exe, env::current_exe().unwrap());
    assert_eq!(start.software, "Software");
    assert_eq!(
        start.local_app_data,
        PathBuf::from(env::var_os("LOCALAPPDATA").unwrap())
    );
}

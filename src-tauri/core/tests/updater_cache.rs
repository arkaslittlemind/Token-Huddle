//! What is removed of the download cache of 0.1.x. When it is, is in
//! app/tests/updater_cache.rs.

use std::{fs, path::Path};

use huddle_core::updater_cache::remove;
use tempfile::TempDir;

/// A `%LOCALAPPDATA%` with the cache as 0.1.4 leaves it, and other folders.
fn local_app_data() -> TempDir {
    let dir = tempfile::tempdir().unwrap();
    for file in [
        "token-huddle-updater/current.blockmap",
        "token-huddle-updater/installer.exe",
        "token-huddle-updater/pending/Token-Huddle-Setup-0.2.0.exe",
        "token-huddle-updater/pending/update-info.json",
        "token-huddle-updater-2/installer.exe",
        "Token Huddle/token-huddle.exe",
        "Programs/token-huddle/Token Huddle.exe",
    ] {
        let file = dir.path().join(file);
        fs::create_dir_all(file.parent().unwrap()).unwrap();
        fs::write(file, "x").unwrap();
    }
    dir
}

fn names(dir: &Path) -> Vec<String> {
    let mut names: Vec<_> = fs::read_dir(dir)
        .unwrap()
        .map(|entry| entry.unwrap().file_name().into_string().unwrap())
        .collect();
    names.sort();
    names
}

#[test]
fn the_cache_goes_and_the_folders_beside_it_stay() {
    let dir = local_app_data();

    remove(dir.path());

    assert_eq!(
        names(dir.path()),
        ["Programs", "Token Huddle", "token-huddle-updater-2"]
    );
    assert!(dir.path().join("Token Huddle/token-huddle.exe").exists());
    assert!(
        dir.path()
            .join("Programs/token-huddle/Token Huddle.exe")
            .exists()
    );

    remove(dir.path());
}

/// A file with this name is not the folder of the updater.
#[test]
fn a_file_with_the_name_of_the_cache_stays() {
    let dir = tempfile::tempdir().unwrap();
    let file = dir.path().join("token-huddle-updater");
    fs::write(&file, "x").unwrap();

    remove(dir.path());

    assert!(file.exists());
}

/// `%LOCALAPPDATA%` can be missing. The working folder must not stand in for it.
#[test]
fn nothing_is_removed_without_a_full_path() {
    let dir = tempfile::Builder::new()
        .prefix("updater-cache-")
        .tempdir_in(".")
        .unwrap();
    let base = Path::new(dir.path().file_name().unwrap());
    let cache = base.join("token-huddle-updater");
    fs::create_dir(&cache).unwrap();

    remove(base);

    assert!(cache.exists());
}

#[cfg(windows)]
mod windows {
    use std::{fs::OpenOptions, os::windows::fs::OpenOptionsExt, process::Command};

    use super::*;

    fn junction(link: &Path, target: &Path) {
        let output = Command::new("cmd")
            .args(["/c", "mklink", "/J"])
            .args([link, target])
            .output()
            .unwrap();
        assert!(output.status.success(), "{output:?}");
    }

    #[test]
    fn a_file_in_use_stays_until_a_later_try() {
        let dir = local_app_data();
        let cache = dir.path().join("token-huddle-updater");
        let setup = cache.join("pending/Token-Huddle-Setup-0.2.0.exe");
        // As Windows opens the file of a running program: others can only read it.
        let running = OpenOptions::new()
            .read(true)
            .share_mode(1)
            .open(&setup)
            .unwrap();

        remove(dir.path());

        assert!(setup.exists());
        assert!(!cache.join("installer.exe").exists());
        drop(running);

        remove(dir.path());

        assert!(!cache.exists());
    }

    #[test]
    fn a_junction_in_place_of_the_cache_is_not_followed() {
        let dir = tempfile::tempdir().unwrap();
        let elsewhere = local_app_data();
        let link = dir.path().join("token-huddle-updater");
        junction(&link, elsewhere.path());

        remove(dir.path());

        assert_eq!(names(elsewhere.path()).len(), 4);
        assert!(link.exists());
    }

    #[test]
    fn a_junction_inside_the_cache_is_not_followed() {
        let dir = local_app_data();
        let elsewhere = tempfile::tempdir().unwrap();
        fs::write(elsewhere.path().join("keep.txt"), "x").unwrap();
        let cache = dir.path().join("token-huddle-updater");
        junction(&cache.join("pending").join("link"), elsewhere.path());

        remove(dir.path());

        assert!(!cache.exists());
        assert_eq!(names(elsewhere.path()), ["keep.txt"]);
    }
}

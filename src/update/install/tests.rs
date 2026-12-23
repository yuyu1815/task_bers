//! These tests exercise the real filesystem, ZIP, plist, flock, exec and
//! rollback paths even on hosts without a signing service. The certificate
//! suite below also runs the entire install with the real Security APIs.
use super::*;
use crate::update::{network, signature};
use std::os::unix::fs::{PermissionsExt, symlink};

fn temp() -> Scratch {
    Scratch::new(&std::env::temp_dir().canonicalize().unwrap()).unwrap()
}

fn bundle(parent: &Path, contents: &[u8]) -> PathBuf {
    let app = parent.join(NAME);
    fs::create_dir_all(app.join("Contents/MacOS")).unwrap();
    fs::copy("bundle/Info.plist", app.join("Contents/Info.plist")).unwrap();
    fs::write(app.join(EXECUTABLE), contents).unwrap();
    app
}

fn client(parent: &Path, version: Version, failed: bool) -> PathBuf {
    compile_client(parent, version, failed.then_some("-DEXIT_BEFORE_READY"))
}

fn compile_client(parent: &Path, version: Version, flag: Option<&str>) -> PathBuf {
    let app = bundle(parent, b"");
    let mut cc = Command::new("/usr/bin/clang");
    cc.arg(format!("-DTENBAR_VERSION=\"{version}\""));
    if let Some(flag) = flag {
        cc.arg(flag);
    }
    assert!(
        cc.args(["-arch", "arm64", "tests/update-client.c", "-o"])
            .arg(app.join(EXECUTABLE))
            .status()
            .unwrap()
            .success()
    );
    app
}

fn pack(root: &Path, app: &Path) -> Vec<u8> {
    let path = root.join("fixture.zip");
    command(
        Command::new("/usr/bin/ditto")
            .args(["-c", "-k", "--norsrc", "--noextattr", "--keepParent"])
            .arg(app)
            .arg(&path),
    )
    .unwrap();
    fs::read(path).unwrap()
}

// The release script rechecks the signature of this exact extraction. Keeping
// this entry point in the test binary leaves the shipped app with no switches
// for local archives, endpoints or signing requirements.
#[test]
#[ignore = "run by ./build archive on the newly built release assets"]
fn release_archive() {
    objc2::rc::autoreleasepool(|_| {
        let dir = PathBuf::from(std::env::var_os("TENBAR_ARCHIVE_DIR").unwrap());
        let version = Version::current();
        let zip = fs::read(dir.join(version.filename())).unwrap();
        let sum = fs::read(dir.join(format!("{}.sha256", version.filename()))).unwrap();
        let expected = network::expected_digest(version, &sum).unwrap();
        network::integrity(expected, &zip).unwrap();
        let out = dir.join("unpacked");
        fs::create_dir(&out).unwrap();
        archive::extract(&zip, &out).unwrap();
        signature::metadata(&out.join(NAME), version).unwrap();
    });
}

#[test]
fn release_script_requires_the_published_leaf_and_checks_the_actual_signature() {
    let root = temp();
    let scripts = root.path.join("scripts");
    fs::create_dir(&scripts).unwrap();
    for script in ["archive.sh", "identity.sh"] {
        fs::copy(Path::new("scripts").join(script), scripts.join(script)).unwrap();
    }
    let dist = root.path.join("dist");
    let app = client(&dist, Version::current(), false);
    for (leaf, error) in [
        (
            "aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa",
            "Expected the published TenBar certificate",
        ),
        (
            "f213f6f86dece057300f573f744d85f1f260c52d",
            "Invalid release signature",
        ),
    ] {
        // A self-declared requirement alone must never authorize publication.
        let dr = format!(
            r#"=designated => identifier "dev.yuyu1815.TenBar" and certificate leaf = H"{leaf}""#
        );
        command(
            Command::new("/usr/bin/codesign")
                .args(["--force", "--sign", "-", "--requirements", &dr])
                .arg(&app),
        )
        .unwrap();
        let result = Command::new("/bin/bash")
            .arg(scripts.join("archive.sh"))
            .env("HOME", &root.path)
            .env("CFFIXED_USER_HOME", &root.path)
            .output()
            .unwrap();
        assert!(!result.status.success());
        assert!(String::from_utf8_lossy(&result.stderr).contains(error));
        assert_eq!(fs::read_dir(&dist).unwrap().count(), 1);
    }
}

#[test]
fn real_archive_backup_plist_and_apple_silicon_checks() {
    objc2::rc::autoreleasepool(|_| {
        let root = temp();
        let app = client(&root.path, Version::current(), false);
        assert_eq!(location::destination(&app.join(EXECUTABLE)).unwrap(), app);
        let saved = backup(&app, &root.path).unwrap();
        let zip = fs::read(saved.temp.path.join("previous.zip")).unwrap();
        let stage = Scratch::new(&root.path).unwrap();
        assert_eq!(stage.dir.metadata().unwrap().mode() & 0o777, 0o700);
        archive::extract(&zip, &stage.path).unwrap();
        let unpacked = stage.path.join(NAME);
        assert_eq!(
            fs::read(app.join(EXECUTABLE)).unwrap(),
            fs::read(unpacked.join(EXECUTABLE)).unwrap()
        );
        let current = Version::current();
        assert!(signature::metadata(&unpacked, current).is_ok());
        assert!(signature::metadata(&unpacked, Version([9, 8, 7])).is_err());
        let plist = unpacked.join("Contents/Info.plist");
        let original = fs::read_to_string(&plist).unwrap();
        for invalid in [
            original.replace("dev.yuyu1815.TenBar", "dev.other.Bar"),
            original.replace("14.0", "999.0"),
            original.replace("14.0", "14.invalid"),
            original.replace("<string>TenBar</string>", "<string>other</string>"),
        ] {
            fs::write(&plist, invalid).unwrap();
            assert!(signature::metadata(&unpacked, current).is_err());
        }
        fs::write(&plist, original).unwrap();
        let exe = unpacked.join(EXECUTABLE);
        let mut bytes = fs::read(&exe).unwrap();
        bytes[4] = 7; // x86_64
        fs::write(&exe, bytes).unwrap();
        assert!(signature::metadata(&unpacked, current).is_err());
    });
}

#[test]
fn hostile_zip_names_symlinks_headers_and_limits_cannot_escape() {
    let root = temp();
    let app = bundle(&root.path, b"test");
    let bytes = pack(&root.path, &app);
    let change = |from: &[u8], to: &[u8], both: bool| {
        assert_eq!(from.len(), to.len());
        let mut changed = bytes.clone();
        let offsets = bytes
            .windows(from.len())
            .enumerate()
            .filter(|(_, v)| *v == from)
            .map(|(i, _)| i);
        for i in offsets.take(if both { usize::MAX } else { 1 }) {
            changed[i..i + from.len()].copy_from_slice(to);
        }
        assert_ne!(bytes, changed);
        changed
    };
    let mut count = bytes.clone();
    let end = count.len() - 22;
    count[end + 8..end + 12].fill(0xff);
    let mut size = bytes.clone();
    let item = bytes.windows(4).rposition(|v| v == b"PK\x01\x02").unwrap();
    size[item + 24..item + 28].fill(0xff);
    for bad in [
        change(b"TenBar.app/", b"../outside/", true),
        change(b"TenBar.app/", b"/absolute_/", true),
        change(b"TenBar.app/", b"Otherx.app/", true),
        change(b"Contents/MacOS/TenBar", b"Contents/../xx/TenBar", true),
        change(b"Info.plist", b"evil.plist", false),
        count,
        size,
        bytes[..bytes.len() - 1].to_vec(),
    ] {
        let stage = Scratch::new(&root.path).unwrap();
        assert!(archive::extract(&bad, &stage.path).is_err());
        assert!(!root.path.join("outside").exists());
    }
    let link = app.join("Contents/MacOS/danger");
    symlink("../../../../outside", &link).unwrap();
    let stage = Scratch::new(&root.path).unwrap();
    assert!(archive::extract(&pack(&root.path, &app), &stage.path).is_err());
    assert!(
        !stage
            .path
            .join(NAME)
            .join("Contents/MacOS/danger")
            .is_symlink()
    );
    let target = Scratch::new(&root.path).unwrap();
    let linked = Scratch::new(&root.path).unwrap();
    symlink(&target.path, linked.path.join(NAME)).unwrap();
    assert!(archive::extract(&bytes, &linked.path).is_err());
    assert!(fs::read_dir(&target.path).unwrap().next().is_none());
}

#[test]
fn reject_linked_and_unwritable_locations_and_linked_backups() {
    let root = temp();
    let real = root.path.join("real");
    let app = bundle(&real, b"old");
    symlink(&real, root.path.join("link")).unwrap();
    assert!(location::destination(&root.path.join("link").join(NAME).join(EXECUTABLE)).is_err());
    symlink(&app, root.path.join(NAME)).unwrap();
    assert!(location::destination(&root.path.join(NAME).join(EXECUTABLE)).is_err());
    symlink(&real, root.path.join("Backups")).unwrap();
    assert!(backup(&app, &root.path).is_err());
    if unsafe { libc::geteuid() } != 0 {
        fs::set_permissions(&real, fs::Permissions::from_mode(0o555)).unwrap();
        assert!(location::destination(&app.join(EXECUTABLE)).is_err());
        fs::set_permissions(&real, fs::Permissions::from_mode(0o755)).unwrap();
    }
}

#[test]
fn sync_checks_files_and_empty_directories_without_following_replacements() {
    let root = temp();
    let app = bundle(&root.path, b"code");
    fs::create_dir_all(app.join("Contents/Resources/empty")).unwrap();
    let stage = Scratch::new(&root.path).unwrap();
    let extracted = archive::extract(&pack(&root.path, &app), &stage.path).unwrap();
    extracted.sync_all().unwrap();
    let unpacked = stage.path.join(NAME);
    let empty = unpacked.join("Contents/Resources/empty");
    fs::remove_dir(&empty).unwrap();
    assert!(extracted.sync_all().is_err());
    fs::create_dir(empty).unwrap();
    extracted.sync_all().unwrap();
    let exe = unpacked.join(EXECUTABLE);
    fs::remove_file(&exe).unwrap();
    assert!(extracted.sync_all().is_err());
    symlink(app.join(EXECUTABLE), exe).unwrap();
    assert!(extracted.sync_all().is_err());
}

#[test]
fn sync_failure_after_swap_rolls_back_before_launch_and_syncs_both_parents_again() {
    let root = temp();
    let app = bundle(&root.path, b"old");
    let old = File::open(&app).unwrap();
    let stage = Scratch::new(&root.path).unwrap();
    let staged = bundle(&stage.path, b"new");
    let mut change = Exchange::new(&app, stage).unwrap();
    let mut syncs = Vec::new();
    let result = change.replace_with_sync(
        || panic!("must not launch before both syncs succeed"),
        |dir| {
            let live_parent = same(dir, &root.path);
            assert!(live_parent || same(dir, staged.parent().unwrap()));
            syncs.push(live_parent);
            if syncs.len() == 2 {
                assert!(same(&old, &staged));
                return Err(std::io::Error::other("sync error"));
            }
            dir.sync_all()
        },
    );
    assert_eq!(result, Err(SYNC));
    assert_eq!(syncs, [false, true, false, true]);
    assert!(same(&old, &app));
    assert_eq!(fs::read(app.join(EXECUTABLE)).unwrap(), b"old");
}

#[test]
fn interrupted_exchange_restores_old_inode_and_serializes_writers() {
    let root = temp();
    let app = bundle(&root.path, b"old");
    let old = File::open(&app).unwrap();
    let stage = Scratch::new(&root.path).unwrap();
    bundle(&stage.path, b"new");
    let mut change = Exchange::new(&app, stage).unwrap();
    assert!(directory(&root.path).unwrap().try_lock().is_err());
    let error = change.replace(|| {
        assert_eq!(fs::read(app.join(EXECUTABLE)).unwrap(), b"new");
        Err("fault after swap")
    });
    assert_eq!(error, Err("fault after swap"));
    assert!(same(&old, &app));
    assert_eq!(fs::read(app.join(EXECUTABLE)).unwrap(), b"old");
    // Exchange refuses to rename a substituted file even under the same name.
    let exe = change.stage.path.join(NAME).join(EXECUTABLE);
    fs::rename(&exe, change.stage.path.join("moved")).unwrap();
    fs::write(exe, b"other").unwrap();
    assert_eq!(change.replace(|| panic!("unexpected swap")), Err(CHANGED));
    assert!(same(&old, &app));
}

#[test]
fn keep_the_verified_backup_even_if_both_rollback_and_publication_are_blocked() {
    let root = temp();
    let app = bundle(&root.path, b"old");
    let dest = root.path.join("Backups/TenBar-previous.zip");
    let mut saved = backup(&app, &root.path).unwrap();
    let zip = fs::read(saved.temp.path.join("previous.zip")).unwrap();
    fs::write(&dest, "previous backup").unwrap();
    let stage = Scratch::new(&root.path).unwrap();
    bundle(&stage.path, b"new");
    let mut change = Exchange::new(&app, stage).unwrap();
    let original = change.stage.path.join(NAME);
    let old_exe = original.join(EXECUTABLE);
    let error = change.replace(|| {
        fs::rename(&old_exe, old_exe.with_file_name("moved")).unwrap();
        Err(CHANGED)
    });
    assert_eq!(error, Err(RECOVERY));
    assert_eq!(fs::read(&dest).unwrap(), b"previous backup");
    assert_eq!(saved.rescue(), RECOVERY);
    assert_eq!(fs::read(&dest).unwrap(), zip);
    saved.publish().unwrap(); // idempotent after a later launch failure
    drop(change);
    assert!(original.is_dir());
    let mut obstructed = backup(&app, &root.path).unwrap();
    let rescue = obstructed.temp.path.join("previous.zip");
    fs::remove_file(&dest).unwrap();
    fs::create_dir(&dest).unwrap();
    assert_eq!(obstructed.rescue(), RESCUE);
    drop(obstructed);
    assert!(rescue.is_file() && dest.is_dir());
}

#[test]
fn missing_new_directory_is_recovered_without_a_second_exchange_target() {
    let root = temp();
    let app = bundle(&root.path, b"old");
    let old = File::open(&app).unwrap();
    let stage = Scratch::new(&root.path).unwrap();
    bundle(&stage.path, b"new");
    let mut change = Exchange::new(&app, stage).unwrap();
    let result = change.replace(|| {
        fs::rename(&app, root.path.join("moved.app")).unwrap();
        Err(CHANGED)
    });
    assert_eq!(result, Err(CHANGED));
    assert!(same(&old, &app));
}

#[test]
fn stalled_launch_and_wrong_version_are_stopped_before_rollback() {
    use std::time::{Duration, Instant};
    let root = temp();
    let app = bundle(&root.path, b"old");
    let old = File::open(&app).unwrap();
    let lock = File::create_new(root.path.join("instance.lock")).unwrap();
    lock.try_lock().unwrap();
    for flag in [None, Some("-DSTALL_BEFORE_READY")] {
        let stage = Scratch::new(&root.path).unwrap();
        compile_client(&stage.path, Version([9, 8, 7]), flag);
        let mut change = Exchange::new(&app, stage).unwrap();
        let start = Instant::now();
        let result = change.replace(|| {
            handoff::launch_with_timeout(
                &app,
                Version([9, 8, 8]),
                &lock,
                false,
                Duration::from_millis(300),
            )
            .map_err(|_| RESTORED)
        });
        assert_eq!(result, Err(RESTORED));
        if flag.is_some() {
            assert!(start.elapsed() >= Duration::from_millis(250));
        }
        assert!(same(&old, &app));
        assert_eq!(fs::read(app.join(EXECUTABLE)).unwrap(), b"old");
    }
}

#[test]
fn after_ready_only_an_abnormal_exit_rolls_back_and_blocks_the_version() {
    let root = temp();
    let app = bundle(&root.path, b"old");
    let old = File::open(&app).unwrap();
    let lockfile = root.path.join("instance.lock");
    let lock = File::create_new(&lockfile).unwrap();
    lock.try_lock().unwrap();
    for (patch, flag, normal) in [
        (1, "-DEXIT_AFTER_READY=7", false),
        (2, "-DSIGNAL_AFTER_READY", false),
        (3, "-DEXIT_AFTER_READY=0", true),
    ] {
        let version = Version([9, 8, patch]);
        let stage = Scratch::new(&root.path).unwrap();
        compile_client(&stage.path, version, Some(flag));
        let mut change = Exchange::new(&app, stage).unwrap();
        let result = change.replace(|| launch_candidate(&app, &root.path, version, &lock));
        assert!(File::open(&lockfile).unwrap().try_lock().is_err());
        if normal {
            assert_eq!(result, Ok(()));
            assert!(!same(&old, &app));
            assert!(!failure_marker(&root.path, version).exists());
        } else {
            assert_eq!(result, Err(RESTORED));
            assert!(same(&old, &app));
            assert_eq!(fs::read(app.join(EXECUTABLE)).unwrap(), b"old");
            assert_eq!(eligible(&root.path, version), Err(BLOCKED));
        }
    }
}

#[test]
fn healthy_and_failed_children_share_the_lock_and_rollback_restarts_old_code() {
    let root = temp();
    let old = Version::current();
    let app = client(&root.path, old, false);
    let old_file = File::open(&app).unwrap();
    let home = root.path.join("Library/Application Support/TenBar");
    fs::create_dir_all(&home).unwrap();
    let lockfile = home.join("instance.lock");
    let (lock, _) = handoff::instance(&lockfile, false).unwrap();
    assert!(crate::power::acquire(&lock, false));
    assert_eq!(eligible(&home, old), Ok(false));
    assert_eq!(eligible(&home, Version([0, 1, 0])), Ok(false));
    for (failed, next) in [(true, Version([9, 8, 6])), (false, Version([9, 8, 7]))] {
        assert_eq!(eligible(&home, next), Ok(true));
        let stage = Scratch::new(&root.path).unwrap();
        client(&stage.path, next, failed);
        let mut change = Exchange::new(&app, stage).unwrap();
        let started = std::time::Instant::now();
        let result = std::thread::scope(|scope| {
            let worker =
                scope.spawn(|| change.replace(|| launch_candidate(&app, &home, next, &lock)));
            if !failed {
                // While the new bar is running, an independent opener must
                // still be excluded by both the instance and directory locks.
                std::thread::sleep(std::time::Duration::from_millis(500));
                assert!(!worker.is_finished());
                assert!(File::open(&lockfile).unwrap().try_lock().is_err());
                assert!(directory(&root.path).unwrap().try_lock().is_err());
            }
            worker.join().unwrap()
        });
        if failed {
            assert_eq!(result, Err(RESTORED));
            assert_eq!(eligible(&home, next), Err(BLOCKED));
            assert!(same(&old_file, &app));
            handoff::launch(&app, old, &lock, true).unwrap();
        } else {
            assert_eq!(result, Ok(()));
            assert!(started.elapsed() >= std::time::Duration::from_secs(5));
            assert!(!failure_marker(&home, next).exists());
            assert!(!same(&old_file, &app));
        }
        assert!(File::open(&lockfile).unwrap().try_lock().is_err());
    }
    let attempt = Command::new("/bin/bash")
        .arg("scripts/install.sh")
        .arg(&app)
        .env("HOME", &root.path)
        .output()
        .unwrap();
    assert!(!attempt.status.success());
    assert!(String::from_utf8_lossy(&attempt.stderr).contains("wait for any update"));
    assert!(!root.path.join("Applications").exists());
}

#[test]
#[ignore = "run bash tests/update.sh with disposable signed apps"]
fn signed_releases() {
    objc2::rc::autoreleasepool(|_| {
        // The shell runner signs a COPY of this test executable. Both the
        // designated requirement and installed version come from the real
        // process via the production path, never from the candidate.
        let root = PathBuf::from(std::env::var_os("TENBAR_TEST_ROOT").unwrap());
        assert!(root.starts_with("/private/tmp"));
        let installed = Installed::current().unwrap();
        assert_eq!(installed.app, root.join("Applications/TenBar.app"));
        assert_eq!(
            installed.home,
            root.join("Library/Application Support/TenBar")
        );
        let lock = File::create_new(installed.home.join("instance.lock")).unwrap();
        lock.try_lock().unwrap();
        let old = File::open(&installed.app).unwrap();
        let load = |label: &str, version| {
            let zip = fs::read(root.join(format!("{label}.zip"))).unwrap();
            let sum = fs::read(root.join(format!("{label}.sha256"))).unwrap();
            network::integrity(network::expected_digest(version, &sum).unwrap(), &zip).unwrap();
            Package { version, zip }
        };
        let next = Version([9, 8, 7]);
        assert!(!installed.eligible(Version::current()).unwrap());
        let mut ancient = load("good", next);
        ancient.version = Version([0, 1, 0]);
        assert!(installed.validate(&ancient).is_err());
        for label in [
            "foreign",
            "adhoc",
            "tampered",
            "wrong-version",
            "wrong-build",
            "too-new",
            "link",
        ] {
            let package = load(label, next);
            assert!(installed.validate(&package).is_err(), "{label}");
            assert!(same(&old, &installed.app));
        }
        let good = load("good", next);
        installed.validate(&good).unwrap();
        assert!(matches!(
            installed.install(&good, &lock, || false),
            Ok(Outcome::Deferred)
        ));
        assert!(same(&old, &installed.app));
        // The app must be revalidated after confirmation, even if a second
        // zip with matching checksum was already verified earlier.
        assert!(
            installed
                .install(&good, &lock, || {
                    let parent = installed.app.parent().unwrap();
                    let stage = fs::read_dir(parent)
                        .unwrap()
                        .flatten()
                        .find(|e| {
                            e.file_name()
                                .as_encoded_bytes()
                                .starts_with(b".tenbar-update.")
                        })
                        .unwrap();
                    fs::write(
                        stage.path().join(NAME).join("Contents/Info.plist"),
                        b"changed",
                    )
                    .unwrap();
                    true
                })
                .is_err()
        );
        assert!(same(&old, &installed.app));
        let broken = load("crash", Version([9, 8, 6]));
        // The restored copy is this test runner (which rejects --relaunch).
        // The original UI process remains available for Action::Resume.
        assert!(matches!(
            installed.install(&broken, &lock, || true),
            Err(RESTORED)
        ));
        assert_eq!(installed.eligible(broken.version), Err(BLOCKED));
        assert!(same(&old, &installed.app));
        assert!(matches!(
            installed.install(&good, &lock, || true),
            Ok(Outcome::Launched)
        ));
        assert!(!same(&old, &installed.app));
        let restore = Scratch::new(&root).unwrap();
        archive::extract(
            &fs::read(installed.home.join("Backups/TenBar-previous.zip")).unwrap(),
            &restore.path,
        )
        .unwrap();
        assert_eq!(
            installed
                .identity
                .installed(&restore.path.join(NAME))
                .unwrap(),
            installed.build
        );
    });
}

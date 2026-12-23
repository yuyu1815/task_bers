//! A transaction always has a bootable old bundle. The only change to the
//! live path is one same-volume atomic directory exchange, reversible in kind.
#[cfg(test)]
mod tests;
use super::{
    Result, archive, handoff,
    location::{self, CHANGED, NAME, Scratch, directory, no_links, same},
    policy::Version,
    signature::{EXECUTABLE, Identity},
};
use std::{
    fs::{self, File},
    os::{
        fd::AsRawFd,
        unix::fs::{MetadataExt, OpenOptionsExt},
    },
    path::{Path, PathBuf},
    process::{Command, Stdio},
};

const BACKUP: &str = "旧版を退避できません。空き容量と Backups の権限を確認してください";
const BUSY: &str = "ほかのインストールが進行中です";
const SWAP: &str = "入れ替えができません。権限とボリュームを確認してください";
const SYNC: &str = "入れ替え先をディスクに同期できないため、元の版に戻しました";
const RECOVERY: &str = "自動復元できません。Backups の ZIP から手動で戻してください";
const RESCUE: &str = "自動復元できません。Backups 内の隠しフォルダに previous.zip を残しました";
pub const BLOCKED: &str = "起動に失敗した版です。この版への再更新を停止しました";
pub const RESTORED: &str = "新版を起動できなかったため、元の版に戻しました";

pub struct Package {
    pub version: Version,
    pub zip: Vec<u8>,
}

pub struct Installed {
    app: PathBuf,
    home: PathBuf,
    identity: Identity,
    build: u32,
}

fn failure_marker(home: &Path, version: Version) -> PathBuf {
    home.join(format!("failed-update-v{version}"))
}

fn eligible(home: &Path, version: Version) -> Result<bool> {
    if version <= Version::current() {
        return Ok(false);
    }
    if failure_marker(home, version)
        .try_exists()
        .map_err(|_| BACKUP)?
    {
        return Err(BLOCKED);
    }
    Ok(true)
}

fn launch_candidate(app: &Path, home: &Path, version: Version, lock: &File) -> Result<()> {
    // Write before launching. A crash or hang cannot create a loop.
    let marker = failure_marker(home, version);
    let pending = File::options()
        .write(true)
        .create_new(true)
        .mode(0o600)
        .open(&marker)
        .map_err(|_| BACKUP)?;
    if pending.sync_all().is_err() {
        let _ = fs::remove_file(&marker);
        return Err(BACKUP);
    }
    handoff::launch(app, version, lock, false).map_err(|_| RESTORED)?;
    let _ = fs::remove_file(&marker);
    Ok(())
}

impl Installed {
    pub fn current() -> Result<Self> {
        let app = location::running()?;
        let identity = Identity::current()?;
        let build = identity.installed(&app)?;
        Ok(Self {
            app,
            home: crate::home(),
            identity,
            build,
        })
    }

    pub fn eligible(&self, version: Version) -> Result<bool> {
        eligible(&self.home, version)
    }

    fn unpack(&self, package: &Package) -> Result<(Scratch, archive::Extracted)> {
        if !self.eligible(package.version)? {
            return Err("古い版には戻せません");
        }
        let stage = Scratch::new(self.app.parent().ok_or(CHANGED)?)?;
        let tree = archive::extract(&package.zip, &stage.path)?;
        self.identity
            .candidate(&stage.path.join(NAME), package.version, self.build)?;
        Ok((stage, tree))
    }

    pub fn validate(&self, package: &Package) -> Result<()> {
        // While waiting for an idle bar keep only the bounded ZIP in memory.
        // No persistent unpacked app or untrusted path survives this check.
        self.unpack(package).map(drop)
    }

    pub fn install(
        &self,
        package: &Package,
        lock: &File,
        confirm: impl FnOnce() -> bool,
    ) -> Result<Outcome> {
        let (stage, tree) = self.unpack(package)?;
        tree.sync_all()?;
        let mut change = Exchange::new(&self.app, stage)?;
        let mut backup = backup(&self.app, &self.home)?;
        if !confirm() {
            return Ok(Outcome::Deferred);
        }
        if location::running()? != self.app || self.identity.installed(&self.app)? != self.build {
            return Err(CHANGED);
        }
        let version = package.version;
        let candidate = change.stage.path.join(NAME);

        // Check the exact object we will rename, not just a previously
        // downloaded copy. Reopen it under its final name before executing.
        self.identity.candidate(&candidate, version, self.build)?;
        let result = change.replace(|| {
            self.identity.candidate(&self.app, version, self.build)?;
            backup.publish()?;
            launch_candidate(&self.app, &self.home, version, lock)
        });
        match result {
            Ok(()) => Ok(Outcome::Launched),
            Err(RECOVERY) => Err(backup.rescue()),
            Err(RESTORED) => {
                self.identity.installed(&self.app)?;
                // The hidden original is still alive if even this exec fails.
                handoff::launch(&self.app, Version::current(), lock, true).map_err(|_| RESTORED)?;
                Ok(Outcome::Launched)
            }
            Err(e) => Err(e),
        }
    }
}

pub enum Outcome {
    Deferred,
    Launched,
}

fn command(command: &mut Command) -> Result<()> {
    if command
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .status()
        .is_ok_and(|s| s.success())
    {
        Ok(())
    } else {
        Err(BACKUP)
    }
}

struct Backup {
    temp: Scratch,
    backups: File,
    zip: File,
}
impl Backup {
    fn publish(&self) -> Result<()> {
        let parent = self.temp.path.parent().ok_or(BACKUP)?;
        let dest = parent.join("TenBar-previous.zip");
        if !same(&self.backups, parent) {
            return Err(BACKUP);
        }
        if same(&self.zip, &dest) {
            return Ok(());
        }
        if !same(&self.temp.dir, &self.temp.path)
            || !same(&self.zip, &self.temp.path.join("previous.zip"))
            || fs::symlink_metadata(&dest).is_ok_and(|m| !m.is_file())
        {
            return Err(BACKUP);
        }
        let result = unsafe {
            libc::renameat(
                self.temp.dir.as_raw_fd(),
                c"previous.zip".as_ptr(),
                self.backups.as_raw_fd(),
                c"TenBar-previous.zip".as_ptr(),
            )
        };
        if result != 0 {
            return Err(BACKUP);
        }
        self.backups.sync_all().map_err(|_| BACKUP)
    }

    // If rollback itself was obstructed, keep *both* original and ZIP,
    // even when the normal backup filename also became unavailable.
    fn rescue(&mut self) -> &'static str {
        if self.publish().is_ok() {
            RECOVERY
        } else {
            self.temp.preserve = true;
            RESCUE
        }
    }
}

fn backup(app: &Path, home: &Path) -> Result<Backup> {
    no_links(home)?;
    let backups = home.join("Backups");
    match fs::create_dir(&backups) {
        Ok(()) => (),
        Err(e) if e.kind() == std::io::ErrorKind::AlreadyExists => (),
        _ => return Err(BACKUP),
    }
    let dest = backups.join("TenBar-previous.zip");
    if !backups.is_dir() || fs::symlink_metadata(&dest).is_ok_and(|m| !m.is_file()) {
        return Err(BACKUP);
    }
    let dir = directory(&backups)?;
    let temp = Scratch::new(&backups)?;
    let zip = temp.path.join("previous.zip");
    command(
        Command::new("/usr/bin/ditto")
            .args(["-c", "-k", "--norsrc", "--noextattr", "--keepParent"])
            .arg(app)
            .arg(&zip),
    )?;
    command(Command::new("/usr/bin/unzip").arg("-tq").arg(&zip))?;
    let zip = File::open(zip).map_err(|_| BACKUP)?;
    zip.sync_all().map_err(|_| BACKUP)?;
    Ok(Backup {
        temp,
        backups: dir,
        zip,
    })
}

struct Bundle {
    dir: File,
    exe: File,
}
impl Bundle {
    fn pin(path: &Path) -> Result<Self> {
        let executable = path.join(EXECUTABLE);
        no_links(&executable)?;
        let exe = File::options()
            .read(true)
            .custom_flags(libc::O_NOFOLLOW)
            .open(executable)
            .map_err(|_| CHANGED)?;
        Ok(Self {
            dir: directory(path)?,
            exe,
        })
    }
    fn matches(&self, path: &Path) -> bool {
        same(&self.dir, path) && same(&self.exe, &path.join(EXECUTABLE))
    }
}

struct Exchange<'a> {
    app: &'a Path,
    parent: File,
    old: Bundle,
    new: Bundle,
    stage: Scratch,
}

impl<'a> Exchange<'a> {
    fn new(app: &'a Path, stage: Scratch) -> Result<Self> {
        let parent = directory(app.parent().ok_or(CHANGED)?)?;
        // Also serialize updates by different users of a shared /Applications.
        parent.try_lock().map_err(|_| BUSY)?;
        let old = Bundle::pin(app)?;
        let new = Bundle::pin(&stage.path.join(NAME))?;
        if old.dir.metadata().map_err(|_| CHANGED)?.dev()
            != new.dir.metadata().map_err(|_| CHANGED)?.dev()
        {
            return Err(SWAP);
        }
        Ok(Self {
            app,
            parent,
            old,
            new,
            stage,
        })
    }

    fn paths_match(&self, live: &Bundle, staged: &Bundle) -> bool {
        self.app.parent().is_some_and(|p| same(&self.parent, p))
            && same(&self.stage.dir, &self.stage.path)
            && live.matches(self.app)
            && staged.matches(&self.stage.path.join(NAME))
    }

    fn rename(&self, flags: u32) -> bool {
        // renameatx_np pins both parents even if a path above either moves.
        unsafe {
            libc::renameatx_np(
                self.stage.dir.as_raw_fd(),
                c"TenBar.app".as_ptr(),
                self.parent.as_raw_fd(),
                c"TenBar.app".as_ptr(),
                flags,
            ) == 0
        }
    }

    fn replace(&mut self, finish: impl FnOnce() -> Result<()>) -> Result<()> {
        self.replace_with_sync(finish, File::sync_all)
    }

    fn replace_with_sync(
        &mut self,
        finish: impl FnOnce() -> Result<()>,
        mut sync: impl FnMut(&File) -> std::io::Result<()>,
    ) -> Result<()> {
        if !self.paths_match(&self.old, &self.new) {
            return Err(CHANGED);
        }
        if !self.rename(libc::RENAME_SWAP) {
            return Err(SWAP);
        }
        // From here on the scratch directory contains the original. In
        // particular a failed rollback must NEVER remove that directory.
        self.stage.preserve = true;
        // The swap changes two directories. Persist both before launching
        // any child or allowing cleanup to remove the old bundle.
        let mut sync_parents = || sync(&self.stage.dir).and_then(|()| sync(&self.parent));
        let result = if self.paths_match(&self.new, &self.old) {
            sync_parents().map_err(|_| SYNC).and_then(|()| finish())
        } else {
            Err(CHANGED)
        };
        if result.is_err() {
            // If the new directory disappeared, restore the original into
            // the empty slot without clobbering anything that raced us.
            if !self.old.matches(&self.stage.path.join(NAME))
                || !(self.rename(libc::RENAME_SWAP) || self.rename(libc::RENAME_EXCL))
                || !self.old.matches(self.app)
                || sync_parents().is_err()
            {
                return Err(RECOVERY);
            }
            self.stage.preserve = self.stage.path.join(NAME).exists()
                && !same(&self.new.dir, &self.stage.path.join(NAME));
        } else {
            self.stage.preserve = false;
        }
        result
    }
}

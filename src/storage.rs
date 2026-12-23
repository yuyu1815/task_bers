//! Persist a whole settings snapshot. Do not replace unreadable settings
//! until the original bytes have been backed up successfully.
use crate::model::Config;
use std::{
    fs,
    io::{self, Write},
    path::{Path, PathBuf},
    sync::atomic::{AtomicU64, Ordering},
};

#[derive(Default)]
pub struct Store {
    path: PathBuf,
    protect: bool,
    pub dirty: bool,
    pub fresh: bool,
    // A successful backup clears protect, but doesn't make this a first run.
    pub unreadable: bool,
}
impl Store {
    pub fn open(path: PathBuf) -> (Config, Self) {
        let mut store = Self {
            path,
            ..Self::default()
        };
        match Config::load(&store.path) {
            Ok(c) => (c, store),
            Err(e) => {
                // A dangling settings symlink can also produce NotFound.
                // Only a genuinely missing file gets the first-run opt-in.
                let missing = e.kind() == io::ErrorKind::NotFound
                    && matches!(fs::symlink_metadata(&store.path), Err(e) if e.kind() == io::ErrorKind::NotFound);
                store.fresh = missing;
                store.unreadable = !missing;
                store.protect = !missing;
                if store.protect && store.backup().is_err() {
                    store.dirty = true;
                }
                let config = Config {
                    auto_update: missing,
                    ..Config::default()
                };
                (config, store)
            }
        }
    }
    fn backup(&mut self) -> io::Result<()> {
        let bytes = fs::read(&self.path)?;
        write_private(&self.path, "invalid.json", &bytes)?;
        self.protect = false;
        Ok(())
    }
    pub fn put(&mut self, config: &Config) -> io::Result<()> {
        self.dirty = true;
        if self.protect {
            self.backup()?;
        }
        config.save(&self.path)?;
        self.dirty = false;
        Ok(())
    }
}
fn write_private(path: &Path, suffix: &str, bytes: &[u8]) -> io::Result<PathBuf> {
    use std::os::unix::fs::OpenOptionsExt;
    static SEQ: AtomicU64 = AtomicU64::new(0);
    let pid = std::process::id();
    loop {
        let n = SEQ.fetch_add(1, Ordering::Relaxed);
        let tmp = path.with_extension(format!("{pid}-{n}.{suffix}"));
        let mut out = match fs::OpenOptions::new()
            .create_new(true)
            .write(true)
            .mode(0o600)
            .open(&tmp)
        {
            Err(e) if e.kind() == io::ErrorKind::AlreadyExists => continue,
            result => result?,
        };
        if let Err(e) = out.write_all(bytes).and_then(|_| out.sync_all()) {
            drop(out);
            let _ = fs::remove_file(&tmp);
            return Err(e);
        }
        return Ok(tmp);
    }
}
pub(crate) fn replace(path: &Path, bytes: &[u8]) -> io::Result<()> {
    let tmp = write_private(path, "tmp", bytes)?;
    if let Err(error) = fs::rename(&tmp, path) {
        let _ = fs::remove_file(&tmp);
        return Err(error);
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn a_replacement_without_settings_uses_the_upgrade_delay_and_recommendations() {
        use crate::setup::{Facts, Open, Startup};
        use std::time::Duration;

        let path = std::env::temp_dir()
            .join(format!("tenbar-no-settings-{}", std::process::id()))
            .join("settings.json");
        let (mut config, store) = Store::open(path);
        assert!(store.fresh && !store.unreadable && config.auto_update);
        let missing = Facts::default();
        let mut startup = Startup::new(&config.setup, store.fresh, store.unreadable, missing);
        startup.relaunched(false);
        assert!(!startup.due(Duration::from_secs(1)));
        assert!(startup.due(Duration::from_secs(6)));
        assert_eq!(
            startup.take(missing, &mut config.setup),
            Some(Open::Upgrade)
        );
        let complete = Facts {
            ax: true,
            capture: true,
            ..missing
        };
        let mut startup = Startup::new(&config.setup, store.fresh, store.unreadable, complete);
        startup.relaunched(false);
        assert_eq!(startup.take(complete, &mut config.setup), None);
    }

    #[test]
    fn only_absent_or_valid_legacy_settings_default_to_auto_update() {
        let dir = std::env::temp_dir().join(format!("tenbar-autoupdate-{}", std::process::id()));
        fs::create_dir(&dir).unwrap();
        let path = dir.join("settings.json");
        let read = || Store::open(path.clone()).0;
        assert!(read().auto_update);
        assert!(Store::open(path.clone()).1.fresh);
        fs::write(&path, br#"{"seconds":true}"#).unwrap();
        assert!(read().auto_update);
        // Minimal settings file documented for recovery without the UI.
        fs::write(&path, br#"{"auto_update": false}"#).unwrap();
        let (config, store) = Store::open(path.clone());
        assert!(!config.auto_update && !store.dirty);
        assert!(!store.fresh && !store.unreadable);
        fs::write(&path, br#"{"auto_update":false,"seconds":true}"#).unwrap();
        let config = read();
        assert!(!config.auto_update && config.seconds);
        for invalid in [b"".as_slice(), b"{", br#"{"auto_update":"yes"}"#] {
            fs::write(&path, invalid).unwrap();
            let (config, store) = Store::open(path.clone());
            assert!(!config.auto_update && !store.dirty);
            assert!(store.unreadable && !store.fresh);
            assert_eq!(fs::read(&path).unwrap(), invalid);
        }
        fs::remove_file(&path).unwrap();
        std::os::unix::fs::symlink(dir.join("missing"), &path).unwrap();
        assert!(!read().auto_update);
        fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn backup_failure_preserves_paths_until_retry_succeeds() {
        let dir = std::env::temp_dir().join(format!("tenbar-write-{}", std::process::id()));
        fs::create_dir(&dir).unwrap();
        let path = dir.join("settings.json");
        // A directory stands in for a temporarily unreadable file, even
        // when the test is run as a privileged user.
        fs::create_dir(&path).unwrap();
        let (mut c, mut store) = Store::open(path.clone());
        assert!(!c.auto_update);
        c.seconds = true;
        assert!(store.dirty && store.put(&c).is_err() && path.is_dir());
        fs::remove_dir(&path).unwrap();
        fs::write(&path, b"old settings").unwrap();
        store.put(&c).unwrap();
        assert!(!store.dirty);
        assert_eq!(Config::load(&path).unwrap(), c);
        let files: Vec<_> = fs::read_dir(&dir)
            .unwrap()
            .flatten()
            .map(|f| f.path())
            .collect();
        assert_eq!(files.len(), 2);
        assert!(
            files
                .iter()
                .any(|f| fs::read(f).unwrap() == b"old settings")
        );
        assert!(replace(&dir, b"test").is_err());
        fs::remove_dir_all(dir).unwrap();
    }
}

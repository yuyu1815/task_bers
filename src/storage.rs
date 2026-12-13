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
                store.protect = e.kind() != io::ErrorKind::NotFound;
                if store.protect && store.backup().is_err() {
                    store.dirty = true;
                }
                (Config::default(), store)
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
    fn backup_failure_preserves_paths_until_retry_succeeds() {
        let dir = std::env::temp_dir().join(format!("tenbar-write-{}", std::process::id()));
        fs::create_dir(&dir).unwrap();
        let path = dir.join("settings.json");
        // A directory stands in for a temporarily unreadable file, even
        // when the test is run as a privileged user.
        fs::create_dir(&path).unwrap();
        let (mut c, mut store) = Store::open(path.clone());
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

use super::{Result, signature::EXECUTABLE};
use std::{
    ffi::{CString, OsString},
    fs::{self, File},
    os::{
        fd::AsRawFd,
        unix::{
            ffi::{OsStrExt, OsStringExt},
            fs::{MetadataExt, OpenOptionsExt},
        },
    },
    path::{Component, Path, PathBuf},
};

pub const NAME: &str = "TenBar.app";
pub const CHANGED: &str = "検証中にアプリまたは保存場所が変わりました";
const LINK: &str = "シンボリックリンクを通る場所では更新できません";
const DEV: &str = "開発用の target・dist から起動しています";
const INVALID: &str = "インストール済みの TenBar.app から起動してください";
const NO_WRITE: &str = "インストール先に書き込む権限がありません";
const TEMP: &str = "非公開の一時フォルダを作成できません";

pub fn directory(path: &Path) -> Result<File> {
    File::options()
        .read(true)
        .custom_flags(libc::O_NOFOLLOW | libc::O_DIRECTORY)
        .open(path)
        .map_err(|_| NO_WRITE)
}

pub fn same(file: &File, path: &Path) -> bool {
    file.metadata()
        .ok()
        .zip(fs::symlink_metadata(path).ok())
        .is_some_and(|(a, b)| a.dev() == b.dev() && a.ino() == b.ino())
}

pub fn no_links(path: &Path) -> Result<()> {
    if !path.is_absolute()
        || path
            .components()
            .any(|c| matches!(c, Component::ParentDir | Component::CurDir))
    {
        return Err(LINK);
    }
    for p in path.ancestors() {
        if fs::symlink_metadata(p).map_err(|_| CHANGED)?.is_symlink() {
            return Err(LINK);
        }
    }
    Ok(())
}

unsafe extern "C" {
    fn _NSGetExecutablePath(buf: *mut libc::c_char, size: *mut u32) -> libc::c_int;
}

// Only a transient or read-only volume should block the permission tour.
// A managed installation may run normally even when the updater cannot write.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Problem {
    Translocated,
    ReadOnly,
    UpdateOnly(&'static str),
}
impl From<&'static str> for Problem {
    fn from(reason: &'static str) -> Self {
        Self::UpdateOnly(reason)
    }
}
impl Problem {
    fn message(self) -> &'static str {
        match self {
            Self::Translocated => {
                "macOS がアプリを隔離した場所で実行しています（App Translocation）"
            }
            Self::ReadOnly => "インストール先は読み取り専用です",
            Self::UpdateOnly(reason) => reason,
        }
    }
}

pub fn running() -> Result<PathBuf> {
    inspect().map_err(Problem::message)
}

// Inspect the launch spelling too. Canonicalizing first would hide a linked
// .app or Applications directory. _NSGetExecutablePath is the dyld public API.
pub fn inspect() -> std::result::Result<PathBuf, Problem> {
    let mut size = 0;
    unsafe { _NSGetExecutablePath(std::ptr::null_mut(), &mut size) };
    if size == 0 || size > 65536 {
        return Err(INVALID.into());
    }
    let mut path = vec![0u8; size as usize];
    if unsafe { _NSGetExecutablePath(path.as_mut_ptr().cast(), &mut size) } != 0 {
        return Err(INVALID.into());
    }
    let path = std::ffi::CStr::from_bytes_until_nul(&path).map_err(|_| INVALID)?;
    let exe = PathBuf::from(OsString::from_vec(path.to_bytes().to_vec()));
    let app = destination(&exe)?;
    if let Some(arg) = std::env::args_os().next() {
        let original = Path::new(&arg);
        if original.is_absolute() && original != exe {
            no_links(original)?;
            if original.canonicalize().ok() != exe.canonicalize().ok() {
                return Err(CHANGED.into());
            }
        }
    }
    Ok(app)
}

pub fn destination(exe: &Path) -> std::result::Result<PathBuf, Problem> {
    for part in exe.iter() {
        let bytes = part.as_bytes();
        if bytes.eq_ignore_ascii_case(b"AppTranslocation") {
            return Err(Problem::Translocated);
        }
        if bytes.eq_ignore_ascii_case(b"target") || bytes.eq_ignore_ascii_case(b"dist") {
            return Err(DEV.into());
        }
    }
    let app = exe.ancestors().nth(3).ok_or(INVALID)?;
    if !app.ends_with(NAME) || app.join(EXECUTABLE) != exe {
        return Err(INVALID.into());
    }
    no_links(exe)?;
    let parent = app.parent().ok_or(INVALID)?;
    let folder = directory(parent)?;
    let mut stats = std::mem::MaybeUninit::<libc::statfs>::uninit();
    if unsafe { libc::fstatfs(folder.as_raw_fd(), stats.as_mut_ptr()) } != 0 {
        return Err(NO_WRITE.into());
    }
    if unsafe { stats.assume_init() }.f_flags & libc::MNT_RDONLY as u32 != 0 {
        return Err(Problem::ReadOnly);
    }
    for path in [parent, app] {
        let c = CString::new(path.as_os_str().as_bytes()).map_err(|_| INVALID)?;
        if unsafe { libc::access(c.as_ptr(), libc::W_OK | libc::X_OK) } != 0 {
            return Err(NO_WRITE.into());
        }
    }
    if folder.metadata().map_err(|_| NO_WRITE)?.dev()
        != fs::metadata(app).map_err(|_| NO_WRITE)?.dev()
    {
        return Err("アプリと親フォルダのボリュームが異なります".into());
    }
    Ok(app.to_owned())
}

/// Scratch space is always a fresh sibling on the destination filesystem.
pub struct Scratch {
    pub path: PathBuf,
    pub dir: File,
    pub preserve: bool,
}
impl Scratch {
    pub fn new(parent: &Path) -> Result<Self> {
        no_links(parent)?;
        let template = parent.join(".tenbar-update.XXXXXXXX");
        let mut bytes = CString::new(template.as_os_str().as_bytes())
            .map_err(|_| TEMP)?
            .into_bytes_with_nul();
        if unsafe { libc::mkdtemp(bytes.as_mut_ptr().cast()) }.is_null() {
            return Err(TEMP);
        }
        bytes.pop();
        let path = PathBuf::from(OsString::from_vec(bytes));
        let dir = directory(&path)?;
        let scratch = Self {
            path,
            dir,
            preserve: false,
        };
        let meta = scratch.dir.metadata().map_err(|_| TEMP)?;
        if meta.uid() != unsafe { libc::geteuid() }
            || meta.mode() & 0o777 != 0o700
            || meta.dev() != fs::metadata(parent).map_err(|_| TEMP)?.dev()
        {
            return Err(TEMP);
        }
        Ok(scratch)
    }
}
impl Drop for Scratch {
    fn drop(&mut self) {
        if !self.preserve && same(&self.dir, &self.path) {
            let _ = fs::remove_dir_all(&self.path);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn exclude_development_and_translocated_bundles_before_any_write() {
        for path in [
            "/x/target/release/tenbar",
            "/x/DIST/TenBar.app/Contents/MacOS/TenBar",
        ] {
            assert_eq!(destination(Path::new(path)), Err(DEV.into()));
        }
        assert!(
            destination(Path::new(
                "/x/AppTranslocation/a/TenBar.app/Contents/MacOS/TenBar"
            ))
            .unwrap_err()
                == Problem::Translocated
        );
        assert_eq!(
            destination(Path::new("/a/Other.app/Contents/MacOS/TenBar")),
            Err(INVALID.into())
        );
    }
}

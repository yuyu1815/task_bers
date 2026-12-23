//! Deliberately small ZIP32 subset for the --norsrc --noextattr ditto archive.
//! The same parser checks names and creates files. Never hand an unchecked
//! archive to a second extractor with different rules for links or paths.
use super::{Result, policy::ZIP_LIMIT};
use std::{
    ffi::{CString, c_void},
    fs::File,
    io::Write,
    os::{
        fd::{AsRawFd, FromRawFd},
        unix::fs::OpenOptionsExt,
    },
    path::Path,
    ptr,
};

const BAD: &str = "ZIP の形式またはパスが不正です";
const LARGE: &str = "更新ファイルが大きすぎます";
const WRITE: &str = "展開できません。空き容量と書き込み権限を確認してください";
const SYNC: &str = "展開したアプリをディスクに同期できません";
const MAX_ITEMS: usize = 2048;
const MAX_BYTES: usize = 128 * 1024 * 1024;
const DEFLATE: u32 = 0x205; // COMPRESSION_ZLIB, raw RFC 1951 stream

#[link(name = "compression")]
unsafe extern "C" {
    fn compression_decode_buffer(
        dst: *mut u8,
        len: usize,
        src: *const u8,
        size: usize,
        scratch: *mut c_void,
        algorithm: u32,
    ) -> usize;
}
#[link(name = "z")]
unsafe extern "C" {
    fn crc32(initial: libc::c_ulong, bytes: *const u8, length: u32) -> libc::c_ulong;
}

fn valid_path(name: &str) -> bool {
    let path = name.strip_suffix('/').unwrap_or(name);
    name.len() <= 768
        && name.starts_with("TenBar.app/")
        && !name.contains(['\\', ':'])
        && !name.chars().any(char::is_control)
        && path.split('/').count() <= 32
        && path
            .split('/')
            .all(|s| !matches!(s, "" | "." | "..") && s.len() <= 255)
}

struct Reader<'a>(&'a [u8]);
impl<'a> Reader<'a> {
    fn take(&mut self, n: usize) -> Result<&'a [u8]> {
        let (head, tail) = self.0.split_at_checked(n).ok_or(BAD)?;
        self.0 = tail;
        Ok(head)
    }
    fn short(&mut self) -> Result<usize> {
        Ok(u16::from_le_bytes(self.take(2)?.try_into().unwrap()) as usize)
    }
    fn long(&mut self) -> Result<usize> {
        Ok(u32::from_le_bytes(self.take(4)?.try_into().unwrap()) as usize)
    }
    fn expect(&mut self, value: &[u8]) -> Result<()> {
        (self.take(value.len())? == value).then_some(()).ok_or(BAD)
    }
}

// Record only entries we created, including implicit parent directories.
// Keep one pinned root instead of holding up to MAX_ITEMS descriptors open.
pub struct Extracted {
    root: File,
    entries: Vec<CString>,
}

impl Extracted {
    fn record(&mut self, name: &str) -> Result<()> {
        if self.entries.len() >= MAX_ITEMS {
            return Err(LARGE);
        }
        self.entries.push(CString::new(name).map_err(|_| BAD)?);
        Ok(())
    }

    pub fn sync_all(&self) -> Result<()> {
        // Every child was created after its parent. Flush in reverse so that
        // directory entries follow their contents, including empty folders.
        for name in self.entries.iter().rev() {
            let flags = libc::O_RDONLY | libc::O_NOFOLLOW_ANY | libc::O_NONBLOCK | libc::O_CLOEXEC;
            let fd = unsafe { libc::openat(self.root.as_raw_fd(), name.as_ptr(), flags) };
            if fd < 0 {
                return Err(SYNC);
            }
            let file = unsafe { File::from_raw_fd(fd) };
            let meta = file.metadata().map_err(|_| SYNC)?;
            if !(meta.is_file() || meta.is_dir())
                || meta.is_dir() != name.as_bytes().ends_with(b"/")
            {
                return Err(SYNC);
            }
            file.sync_all().map_err(|_| SYNC)?;
        }
        self.root.sync_all().map_err(|_| SYNC)
    }
}

// Pin each parent directory and never follow a symlink. Create regular files
// exclusively. Archive owners, ACLs, special bits and extended attributes
// are intentionally not restored.
fn create(tree: &mut Extracted, name: &str, executable: bool) -> Result<Option<File>> {
    let mut dir = tree.root.try_clone().map_err(|_| WRITE)?;
    let mut end = 0;
    for component in name.split_inclusive('/') {
        end += component.len();
        let part = CString::new(component.trim_end_matches('/')).map_err(|_| BAD)?;
        let fd = dir.as_raw_fd();
        let flags = libc::O_NOFOLLOW | libc::O_CLOEXEC;
        if !component.ends_with('/') {
            tree.record(name)?;
            let mode = if executable { 0o755 } else { 0o644 };
            let file = unsafe {
                libc::openat(
                    fd,
                    part.as_ptr(),
                    flags | libc::O_WRONLY | libc::O_CREAT | libc::O_EXCL,
                    mode,
                )
            };
            if file < 0 {
                return Err(WRITE);
            }
            return Ok(Some(unsafe { File::from_raw_fd(file) }));
        }
        if unsafe { libc::mkdirat(fd, part.as_ptr(), 0o755) } == 0 {
            tree.record(&name[..end])?;
        } else if std::io::Error::last_os_error().raw_os_error() != Some(libc::EEXIST) {
            return Err(WRITE);
        }
        let next = unsafe {
            libc::openat(
                fd,
                part.as_ptr(),
                flags | libc::O_RDONLY | libc::O_DIRECTORY,
            )
        };
        if next < 0 {
            return Err(BAD);
        }
        dir = unsafe { File::from_raw_fd(next) };
    }
    Ok(None)
}

fn decode(method: usize, input: &[u8], size: usize) -> Result<Vec<u8>> {
    if method == 0 && input.len() == size {
        return Ok(input.to_vec());
    }
    if method != 8 || size == 0 || input.is_empty() {
        return Err(BAD);
    }
    // A full destination also means truncation. Give the decoder one extra
    // byte to distinguish a forged small size from a complete, exact fit.
    let mut out = vec![0; size + 1];
    let written = unsafe {
        compression_decode_buffer(
            out.as_mut_ptr(),
            out.len(),
            input.as_ptr(),
            input.len(),
            ptr::null_mut(),
            DEFLATE,
        )
    };
    if written != size {
        return Err(BAD);
    }
    out.truncate(size);
    Ok(out)
}

pub fn extract(bytes: &[u8], destination: &Path) -> Result<Extracted> {
    if bytes.len() > ZIP_LIMIT {
        return Err(LARGE);
    }
    let root = File::options()
        .read(true)
        .custom_flags(libc::O_NOFOLLOW | libc::O_DIRECTORY)
        .open(destination)
        .map_err(|_| WRITE)?;
    let (data, end) = bytes
        .split_at_checked(bytes.len().saturating_sub(22))
        .ok_or(BAD)?;
    let mut end = Reader(end);
    end.expect(b"PK\x05\x06\0\0\0\0")?; // single disk
    let entries = end.short()?;
    if entries == 0 || entries > MAX_ITEMS || entries != end.short()? {
        return Err(BAD);
    }
    let len = end.long()?;
    let offset = end.long()?;
    if end.short()? != 0 || offset + len != data.len() {
        return Err(BAD);
    }
    let (local, central) = data.split_at(offset);
    let (mut records, mut index) = (Reader(local), Reader(central));
    let mut total = 0;
    let mut tree = Extracted {
        root,
        entries: Vec::new(),
    };
    for _ in 0..entries {
        index.expect(b"PK\x01\x02")?;
        index.take(4)?;
        let flags = index.short()?;
        let method = index.short()?;
        index.take(4)?;
        let crc = index.long()?;
        let packed = index.long()?;
        let size = index.long()?;
        let name_len = index.short()?;
        let extra = index.short()?;
        let comment = index.short()?;
        if index.short()? != 0 || flags & !0x80e != 0 {
            return Err(BAD);
        }
        index.take(2)?;
        let mode = index.long()? >> 16;
        if index.long()? != offset - records.0.len() {
            return Err(BAD);
        }
        let name = std::str::from_utf8(index.take(name_len)?).map_err(|_| BAD)?;
        index.take(extra + comment)?;
        let dir = name.ends_with('/');
        let kind = mode & 0o170000;
        if !valid_path(name)
            || (kind != 0 && kind != if dir { 0o040000 } else { 0o100000 })
            || dir && (size != 0 || packed != 0)
        {
            return Err(BAD);
        }
        total += size;
        if total > MAX_BYTES {
            return Err(LARGE);
        }

        // Every central entry must describe the very next local record,
        // including its raw name, compression method and size descriptor.
        records.expect(b"PK\x03\x04")?;
        records.take(2)?;
        if records.short()? != flags || records.short()? != method {
            return Err(BAD);
        }
        records.take(4)?;
        let fields = [records.long()?, records.long()?, records.long()?];
        let descriptor = flags & 8 != 0;
        if fields != [crc, packed, size] && !(descriptor && fields == [0; 3]) {
            return Err(BAD);
        }
        if records.short()? != name_len {
            return Err(BAD);
        }
        let extra = records.short()?;
        records.expect(name.as_bytes())?;
        records.take(extra)?;
        let content = records.take(packed)?;
        if descriptor {
            records.expect(b"PK\x07\x08")?;
            if [records.long()?, records.long()?, records.long()?] != [crc, packed, size] {
                return Err(BAD);
            }
        }
        let out = decode(method, content, size)?;
        if unsafe { crc32(0, out.as_ptr(), out.len() as u32) } as usize != crc {
            return Err(BAD);
        }
        if let Some(mut file) = create(&mut tree, name, mode & 0o111 != 0)? {
            file.write_all(&out).map_err(|_| WRITE)?;
        }
    }
    if !index.0.is_empty() || !records.0.is_empty() {
        return Err(BAD);
    }
    Ok(tree)
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn only_paths_within_one_application() {
        for name in [
            "TenBar.app/",
            "TenBar.app/Contents/MacOS/TenBar",
            "TenBar.app/Resources/画像 1.png",
        ] {
            assert!(valid_path(name));
        }
        for name in [
            "",
            "TenBar.app",
            "/TenBar.app/x",
            "TenBar.app/../x",
            "TenBar.app/Contents/../../escape",
            "TenBar.app/./foo",
            "TenBar.app//",
            "TenBar.app/x\\..\\y",
            "__MACOSX/TenBar.app/",
            "TenBar.app/Contents\0/x",
            "TenBar.app/x\ny",
            "Another.app/",
            "TenBar.app/C:/secret",
            "TenBar.app.evil/file",
        ] {
            assert!(!valid_path(name), "{name:?}");
        }
    }

    #[test]
    fn reject_truncation_and_forged_inflated_size() {
        // Raw DEFLATE for a single 'a'.
        let data = [0x4b, 0x04, 0x00];
        assert_eq!(decode(8, &data, 1).unwrap(), b"a");
        assert!(decode(8, &data, 2).is_err());
        assert!(decode(8, &[0x4b, 0x4c, 0x04, 0x00], 1).is_err());
        assert!(decode(0, &data, 1).is_err());
    }
}

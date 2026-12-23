//! Use the running code's designated requirement as the sole pin. No Team ID,
//! externally supplied requirement or network lookup participates in an update.
use super::{
    Result,
    policy::{Version, number},
};
use crate::mac::{self, Id, ns};
use objc2::{class, msg_send, runtime::AnyObject};
use objc2_foundation::{NSOperatingSystemVersion, NSProcessInfo, NSString, NSURL};
use std::{ffi::c_void, fs::File, io::Read, os::unix::fs::PermissionsExt, path::Path, ptr};

pub const EXECUTABLE: &str = "Contents/MacOS/TenBar";
const IDENTIFIER: &str = "dev.yuyu1815.TenBar";
const SIGNATURE: &str = "コード署名が一致しないか、アプリが変更されています";
const ADHOC: &str = "アドホック署名では更新元を確認できません";
const UNPINNED: &str = "署名要件が証明書を指定していません（cdhash だけの署名など）";
const PLIST: &str = "アプリの情報が正しくありません";
const ARCH: &str = "Apple シリコン用の実行ファイルではありません";
const MINIMUM: &str = "この Mac の macOS では新しい版を使用できません";

// SecStaticCode.h / CSCommon.h
const ALL_ARCHITECTURES: u32 = 1 << 0;
const NESTED: u32 = 1 << 3;
const STRICT: u32 = 1 << 4;
const RESTRICT_SYMLINKS: u32 = 1 << 7;
const OFFLINE: u32 = 1 << 29;
const CHECKS: u32 = STRICT | ALL_ARCHITECTURES | NESTED | RESTRICT_SYMLINKS | OFFLINE;
const ADHOC_FLAG: u32 = 2;

type Ptr = *const c_void;
#[link(name = "Security", kind = "framework")]
unsafe extern "C" {
    fn SecCodeCopySelf(flags: u32, out: *mut Ptr) -> i32;
    fn SecCodeCheckValidity(code: Ptr, flags: u32, requirement: Ptr) -> i32;
    fn SecCodeCopySigningInformation(code: Ptr, flags: u32, out: *mut Ptr) -> i32;
    fn SecCodeCopyDesignatedRequirement(code: Ptr, flags: u32, out: *mut Ptr) -> i32;
    fn SecRequirementCopyString(requirement: Ptr, flags: u32, out: *mut Ptr) -> i32;
    fn SecStaticCodeCreateWithPath(url: &NSURL, flags: u32, out: *mut Ptr) -> i32;
    fn SecStaticCodeCheckValidity(code: Ptr, flags: u32, requirement: Ptr) -> i32;
    static kSecCodeInfoFlags: Ptr;
    static kSecCodeInfoUnique: Ptr;
}
#[link(name = "CoreFoundation", kind = "framework")]
unsafe extern "C" {
    fn CFRelease(value: Ptr);
    fn CFDictionaryGetValue(dictionary: Ptr, key: Ptr) -> Ptr;
    fn CFEqual(first: Ptr, second: Ptr) -> u8;
}

struct Owned(Ptr);
impl Drop for Owned {
    fn drop(&mut self) {
        unsafe { CFRelease(self.0) };
    }
}
fn copy(f: impl FnOnce(*mut Ptr) -> i32) -> Result<Owned> {
    let mut value = ptr::null();
    if f(&mut value) != 0 || value.is_null() {
        return Err(SIGNATURE);
    }
    Ok(Owned(value))
}

fn url(app: &Path) -> Result<objc2::rc::Retained<NSURL>> {
    Ok(NSURL::fileURLWithPath(&ns(app.to_str().ok_or(PLIST)?)))
}

fn on_disk(app: &Path) -> Result<Owned> {
    let path = url(app)?;
    copy(|out| unsafe { SecStaticCodeCreateWithPath(&path, 0, out) })
}

fn information(code: &Owned) -> Result<Owned> {
    copy(|out| unsafe { SecCodeCopySigningInformation(code.0, 0, out) })
}

fn pinned(text: &str) -> bool {
    text.strip_prefix("identifier \"dev.yuyu1815.TenBar\" and certificate leaf = H\"")
        .and_then(|value| value.strip_suffix('"'))
        .is_some_and(|hash| hash.len() == 40 && hash.bytes().all(|b| b.is_ascii_hexdigit()))
}

fn designated(code: &Owned) -> Result<(Owned, String)> {
    let info = information(code)?;
    let flags = unsafe { CFDictionaryGetValue(info.0, kSecCodeInfoFlags) };
    if flags.is_null() {
        return Err(SIGNATURE);
    }
    let flags: u32 = unsafe { msg_send![&*flags.cast::<AnyObject>(), unsignedIntValue] };
    if flags & ADHOC_FLAG != 0 {
        return Err(ADHOC);
    }
    let requirement = copy(|out| unsafe { SecCodeCopyDesignatedRequirement(code.0, 0, out) })?;
    let text = copy(|out| unsafe { SecRequirementCopyString(requirement.0, 0, out) })?;
    let text = unsafe { (&*text.0.cast::<NSString>()).to_string() };
    if !pinned(&text) {
        return Err(UNPINNED);
    }
    Ok((requirement, text))
}

pub struct Identity {
    requirement: Owned,
    description: String,
    info: Owned,
}

impl Identity {
    pub fn current() -> Result<Self> {
        let running = copy(|out| unsafe { SecCodeCopySelf(0, out) })?;
        let (requirement, description) = designated(&running)?;
        if unsafe { SecCodeCheckValidity(running.0, OFFLINE, requirement.0) } != 0 {
            return Err(SIGNATURE);
        }
        Ok(Self {
            requirement,
            description,
            info: information(&running)?,
        })
    }

    // Always create a fresh SecStaticCode, including immediately before rename.
    fn verify(&self, app: &Path) -> Result<Owned> {
        let code = on_disk(app)?;
        if unsafe { SecStaticCodeCheckValidity(code.0, CHECKS, self.requirement.0) } != 0 {
            return Err(SIGNATURE);
        }
        // Require the next updater to pin the same identifier and leaf as well.
        if designated(&code)?.1 != self.description {
            return Err(SIGNATURE);
        }
        Ok(code)
    }

    pub fn installed(&self, app: &Path) -> Result<u32> {
        let code = self.verify(app)?;
        let info = information(&code)?;
        // Don't overwrite a different build that replaced the running one.
        unsafe {
            let this = CFDictionaryGetValue(self.info.0, kSecCodeInfoUnique);
            let disk = CFDictionaryGetValue(info.0, kSecCodeInfoUnique);
            if this.is_null() || disk.is_null() || CFEqual(this, disk) == 0 {
                return Err("起動中にアプリが変更されました。TenBar を開き直してください");
            }
        }
        metadata(app, Version::current())
    }

    pub fn candidate(&self, app: &Path, version: Version, build: u32) -> Result<()> {
        if version <= Version::current() {
            return Err("今の版より新しい更新ではありません");
        }
        self.verify(app)?;
        if metadata(app, version)? <= build {
            return Err("ビルド番号が今の版より新しくありません");
        }
        Ok(())
    }
}

fn minimum(s: &str) -> Option<NSOperatingSystemVersion> {
    let mut parts = s.split('.');
    let mut next = || number(parts.next().unwrap_or("0")).map(|n| n as isize);
    let v = NSOperatingSystemVersion {
        majorVersion: next()?,
        minorVersion: next()?,
        patchVersion: next()?,
    };
    (v.majorVersion > 0 && parts.next().is_none()).then_some(v)
}

pub(super) fn metadata(app: &Path, expected: Version) -> Result<u32> {
    let path = url(&app.join("Contents/Info.plist"))?;
    let mut error: *mut AnyObject = ptr::null_mut();
    let plist: Option<Id> = unsafe {
        msg_send![class!(NSDictionary),dictionaryWithContentsOfURL:&*path,error:&mut error]
    };
    let plist = plist.ok_or(PLIST)?;
    let field = |name| {
        let value = mac::get(&plist, name).ok_or(PLIST)?;
        value
            .downcast::<NSString>()
            .map(|s| s.to_string())
            .map_err(|_| PLIST)
    };
    if field("CFBundleIdentifier")? != IDENTIFIER
        || field("CFBundleExecutable")? != "TenBar"
        || field("CFBundlePackageType")? != "APPL"
    {
        return Err(PLIST);
    }
    if field("CFBundleShortVersionString")? != expected.to_string() {
        return Err("アプリの版と公開タグが一致しません");
    }
    let build = number(&field("CFBundleVersion")?)
        .filter(|&n| n > 0)
        .ok_or(PLIST)?;
    let os = minimum(&field("LSMinimumSystemVersion")?).ok_or(PLIST)?;
    if !NSProcessInfo::processInfo().isOperatingSystemAtLeastVersion(os) {
        return Err(MINIMUM);
    }

    // A thin little-endian Mach-O, CPU_TYPE_ARM64, CPU_SUBTYPE_ARM64_ALL, MH_EXECUTE.
    let mut file = File::open(app.join(EXECUTABLE)).map_err(|_| ARCH)?;
    let meta = file.metadata().map_err(|_| ARCH)?;
    let mut header = [0u8; 16];
    if !meta.is_file()
        || meta.permissions().mode() & 0o111 == 0
        || file.read_exact(&mut header).is_err()
        || header != *b"\xcf\xfa\xed\xfe\x0c\0\0\x01\0\0\0\0\x02\0\0\0"
    {
        return Err(ARCH);
    }
    Ok(build)
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn strict_validation_detects_a_changed_resource_and_rejects_adhoc_as_a_root() {
        use crate::update::location::{NAME, Scratch};
        use std::{fs, process::Command};
        objc2::rc::autoreleasepool(|_| {
            let root = Scratch::new(&std::env::temp_dir().canonicalize().unwrap()).unwrap();
            let app = root.path.join(NAME);
            let file = app.join("Contents/Resources/sample");
            fs::create_dir_all(file.parent().unwrap()).unwrap();
            fs::create_dir_all(app.join("Contents/MacOS")).unwrap();
            fs::write(&file, b"original").unwrap();
            fs::copy("bundle/Info.plist", app.join("Contents/Info.plist")).unwrap();
            fs::copy(std::env::current_exe().unwrap(), app.join(EXECUTABLE)).unwrap();
            assert!(
                Command::new("/usr/bin/codesign")
                    .args(["-fs", "-"])
                    .arg(&app)
                    .output()
                    .unwrap()
                    .status
                    .success()
            );
            let code = on_disk(&app).unwrap();
            assert!(matches!(designated(&code), Err(ADHOC)));
            let requirement =
                copy(|out| unsafe { SecCodeCopyDesignatedRequirement(code.0, 0, out) }).unwrap();
            let check = || unsafe {
                SecStaticCodeCheckValidity(on_disk(&app).unwrap().0, CHECKS, requirement.0)
            };
            assert_eq!(check(), 0);
            fs::write(file, b"tampered").unwrap();
            assert_ne!(check(), 0);
        });
    }
    #[test]
    fn only_the_fixed_identifier_and_leaf_are_eligible() {
        let leaf = format!(
            "identifier \"dev.yuyu1815.TenBar\" and certificate leaf = H\"{}\"",
            "ab".repeat(20)
        );
        assert!(pinned(&leaf));
        for other in [
            "cdhash H\"1234\"",
            "identifier \"dev.yuyu1815.TenBar\"",
            &format!("{leaf} or true"),
            &leaf.replace("TenBar", "Other"),
        ] {
            assert!(!pinned(other));
        }
    }

    #[test]
    fn system_version_is_numeric_and_bounded() {
        assert_eq!(minimum("14.1").unwrap().patchVersion, 0);
        assert_eq!(minimum("15.2.3").unwrap().patchVersion, 3);
        for bad in ["", "0", "-1", "14..2", "14.0+", "14.0.0.1"] {
            assert!(minimum(bad).is_none());
        }
    }
}

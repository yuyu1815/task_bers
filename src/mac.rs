//! AppKit bridge. All AppKit objects live on the main thread.
use objc2::{class, msg_send, rc::Retained, runtime::AnyObject};
use objc2_foundation::{NSPoint, NSRect, NSSize, NSString};
use std::{collections::HashSet, path::Path};
use tenbar::{
    layout::{Rect, r},
    model::App,
};

pub type Id = Retained<AnyObject>;
pub fn ns(s: &str) -> Retained<NSString> {
    NSString::from_str(s)
}
pub fn rect(a: Rect) -> NSRect {
    NSRect::new(NSPoint::new(a.x, a.y), NSSize::new(a.w, a.h))
}
pub fn bounds(a: NSRect) -> Rect {
    r(a.origin.x, a.origin.y, a.size.width, a.size.height)
}
pub fn array(a: &AnyObject) -> Vec<Id> {
    unsafe {
        let n: usize = msg_send![a, count];
        (0..n).map(|i| msg_send![a,objectAtIndex:i]).collect()
    }
}
pub fn get(dict: &AnyObject, key: &str) -> Option<Id> {
    unsafe { msg_send![dict,objectForKey:&*ns(key)] }
}
pub fn string(s: &AnyObject) -> String {
    unsafe {
        let d: Retained<NSString> = msg_send![s, description];
        d.to_string()
    }
}
pub fn app() -> Id {
    unsafe { msg_send![class!(NSApplication), sharedApplication] }
}
pub fn workspace() -> Id {
    unsafe { msg_send![class!(NSWorkspace), sharedWorkspace] }
}
pub fn mouse() -> (f64, f64) {
    unsafe {
        let p: NSPoint = msg_send![class!(NSEvent), mouseLocation];
        (p.x, p.y)
    }
}
pub fn screens() -> Vec<(u32, String, Rect)> {
    unsafe {
        let displays: Id = msg_send![class!(NSScreen), screens];
        array(&displays)
            .iter()
            .map(|s| {
                let info: Id = msg_send![s, deviceDescription];
                let id: u32 = msg_send![&*get(&info, "NSScreenNumber").unwrap(), unsignedIntValue];
                let title: Retained<NSString> = msg_send![s, localizedName];
                let screen = bounds(msg_send![s, frame]);
                let area = bounds(msg_send![s, visibleFrame]);
                // Stay below the menu bar, even while macOS hides the Dock.
                (
                    id,
                    title.to_string(),
                    r(screen.x, screen.y, screen.w, area.y + area.h - screen.y),
                )
            })
            .collect()
    }
}
pub fn open_url(s: &str) -> bool {
    unsafe {
        let url: Option<Id> = msg_send![class!(NSURL),URLWithString:&*ns(s)];
        url.is_some_and(|u| msg_send![&*workspace(),openURL:&*u])
    }
}
pub fn place(name: &str) -> bool {
    let Some(home) = std::env::var_os("HOME") else {
        return false;
    };
    let dir = Path::new(&home).join(name);
    if !dir.is_dir() {
        return false;
    }
    unsafe {
        let url: Id = msg_send![class!(NSURL),fileURLWithPath:&*ns(&dir.to_string_lossy())];
        msg_send![&*workspace(),openURL:&*url]
    }
}
pub fn launch(path: &str, new: bool) -> bool {
    if !path.ends_with(".app") || !Path::new(path).is_dir() {
        return false;
    }
    unsafe {
        let url: Id = msg_send![class!(NSURL),fileURLWithPath:&*ns(path)];
        if !new {
            return msg_send![&*workspace(),openURL:&*url];
        }
        let opts: Id = msg_send![class!(NSWorkspaceOpenConfiguration), configuration];
        let _: () = msg_send![&*opts,setCreatesNewApplicationInstance:true];
        let _: () = msg_send![&*workspace(),openApplicationAtURL:&*url,configuration:&*opts,completionHandler:std::ptr::null::<block2::DynBlock<dyn Fn(*mut AnyObject,*mut AnyObject)>>()];
        true
    }
}
pub fn icon(path: &str) -> Id {
    let resolved = Path::new(path).canonicalize().ok();
    let actual = resolved.as_deref().and_then(Path::to_str).unwrap_or(path);
    unsafe { msg_send![&*workspace(), iconForFile:&*ns(actual)] }
}
pub(crate) fn process_path(obj: &AnyObject) -> Option<String> {
    unsafe {
        let url: Option<Id> = msg_send![obj, bundleURL];
        let url = url?;
        let p: Retained<NSString> = msg_send![&*url, path];
        Some(p.to_string())
    }
}
pub fn process(a: &App) -> Option<Id> {
    if !a.running() || a.pid == std::process::id() as i32 {
        return None;
    }
    unsafe {
        let p: Option<Id> =
            msg_send![class!(NSRunningApplication),runningApplicationWithProcessIdentifier:a.pid];
        p.filter(|p| process_path(p).as_deref() == Some(&a.path))
    }
}
pub fn activate(a: &App) -> bool {
    unsafe {
        if let Some(p) = process(a) {
            let _: bool = msg_send![&*p, unhide];
            let ok: bool = msg_send![&*p,activateWithOptions:2usize];
            if ok {
                return true;
            }
        }
        launch(&a.path, false)
    }
}
pub fn hide(a: &App) -> bool {
    process(a).is_some_and(|p| unsafe { msg_send![&*p, hide] })
}
pub fn unhide(a: &App) {
    if let Some(p) = process(a) {
        unsafe {
            let _: bool = msg_send![&*p, unhide];
        }
    }
}
pub fn can_quit(a: &App) -> bool {
    a.running()
        && a.path != "/System/Library/CoreServices/Finder.app"
        && a.pid != std::process::id() as i32
}
/// Cancellation is a normal outcome. Surface a stale target or a rejected
/// termination request to the caller without touching any other instance.
pub fn quit(a: &App, force: bool) -> Result<(), &'static str> {
    if !can_quit(a) {
        return Err("このアプリは終了できません");
    }
    if force
        && !confirm(
            &format!("「{}」を強制終了しますか？", a.name),
            &format!(
                "対象のプロセス番号は {} です。保存していない変更は失われます。通常の終了ができない場合に使ってください。",
                a.pid
            ),
            "強制終了",
        )
    {
        return Ok(());
    }
    let target = process(a).ok_or("選択したアプリはすでに終了しています")?;
    let requested: bool = unsafe {
        if force {
            msg_send![&*target, forceTerminate]
        } else {
            msg_send![&*target, terminate]
        }
    };
    requested
        .then_some(())
        .ok_or("終了の要求を受け付けませんでした")
}
pub fn confirm(title: &str, detail: &str, action: &str) -> bool {
    unsafe {
        let alert: Id = msg_send![class!(NSAlert), new];
        let _: () = msg_send![&*alert,setMessageText:&*ns(title)];
        let _: () = msg_send![&*alert,setInformativeText:&*ns(detail)];
        let _: Id = msg_send![&*alert,addButtonWithTitle:&*ns("キャンセル")];
        let button: Id = msg_send![&*alert,addButtonWithTitle:&*ns(action)];
        let _: () = msg_send![&*button,setHasDestructiveAction:true];
        let _: () = msg_send![&*app(),activateIgnoringOtherApps:true];
        let response: isize = msg_send![&*alert, runModal];
        response == 1001
    }
}
pub fn front() -> i32 {
    unsafe {
        let a: Option<Id> = msg_send![&*workspace(), frontmostApplication];
        a.map_or(0, |p| msg_send![&*p, processIdentifier])
    }
}
pub fn running() -> Vec<App> {
    unsafe {
        let list: Id = msg_send![&*workspace(), runningApplications];
        array(&list)
            .iter()
            .filter_map(|a| {
                let policy: isize = msg_send![a, activationPolicy];
                let pid: i32 = msg_send![a, processIdentifier];
                if policy != 0 || pid <= 0 || pid == std::process::id() as i32 {
                    return None;
                }
                let path = process_path(a)?;
                let name: Option<Retained<NSString>> = msg_send![a, localizedName];
                let hidden: bool = msg_send![a, isHidden];
                Some(App {
                    pid,
                    path,
                    name: name?.to_string(),
                    hidden,
                })
            })
            .collect()
    }
}
pub fn catalog() -> Vec<App> {
    let mut seen = HashSet::new();
    let this_app = std::env::current_exe()
        .ok()
        .and_then(|p| p.ancestors().nth(3).map(|p| p.to_path_buf()));
    let mut list = Vec::new();
    let home = std::env::var("HOME").unwrap_or_default();
    let mut dirs = vec![
        ("/Applications".to_string(), 0),
        ("/System/Applications".to_string(), 0),
        (format!("{home}/Applications"), 0),
    ];
    unsafe {
        let files: Id = msg_send![class!(NSFileManager), defaultManager];
        while let Some((dir, depth)) = dirs.pop() {
            let Ok(entries) = std::fs::read_dir(dir) else {
                continue;
            };
            for file in entries.flatten() {
                let path = file.path();
                let Some(p) = path.to_str() else { continue };
                if file.file_name().as_encoded_bytes().starts_with(b".") {
                    continue;
                }
                if !p.ends_with(".app") {
                    if depth < 2 && file.file_type().is_ok_and(|t| t.is_dir()) {
                        dirs.push((p.to_string(), depth + 1))
                    }
                    continue;
                }
                if this_app.as_deref() == Some(&path) || !seen.insert(p.to_string()) {
                    continue;
                }
                let display: Retained<NSString> = msg_send![&*files,displayNameAtPath:&*ns(p)];
                let name = display.to_string().trim_end_matches(".app").to_string();
                list.push(App::new(p.to_string(), name));
            }
        }
    }
    list.sort_by_cached_key(|a| a.name.to_lowercase());
    list
}

/// The directory entry date is distinct from the app's build or launch
/// date. Only read application metadata, never documents or usage history.
pub fn recently_added(apps: &[App]) -> Vec<usize> {
    use objc2_foundation::{NSDate, NSURL, NSURLAddedToDirectoryDateKey};
    let mut dates: Vec<_> = apps
        .iter()
        .enumerate()
        .filter_map(|(i, app)| {
            if app.path.starts_with("/System/") || app.path == "/Applications/Safari.app" {
                return None;
            }
            let url = NSURL::fileURLWithPath_isDirectory(&ns(&app.path), true);
            let mut date = None;
            unsafe { url.getResourceValue_forKey_error(&mut date, NSURLAddedToDirectoryDateKey) }
                .ok()?;
            let age = -date?.downcast::<NSDate>().ok()?.timeIntervalSinceNow();
            (0.0..=30. * 86400.).contains(&age).then_some((age, i))
        })
        .collect();
    dates.sort_by(|a, b| a.0.total_cmp(&b.0));
    dates.into_iter().take(12).map(|(_, i)| i).collect()
}

#[link(name = "ServiceManagement", kind = "framework")]
unsafe extern "C" {}
pub fn login_status() -> isize {
    unsafe {
        let item: Id = msg_send![class!(SMAppService), mainAppService];
        msg_send![&*item, status]
    }
}
pub fn toggle_login() -> bool {
    unsafe {
        let item: Id = msg_send![class!(SMAppService), mainAppService];
        let error = std::ptr::null_mut::<*mut AnyObject>();
        match login_status() {
            1 => msg_send![&*item,unregisterAndReturnError:error],
            2 => {
                let _: () = msg_send![class!(SMAppService), openSystemSettingsLoginItems];
                true
            }
            _ => msg_send![&*item,registerAndReturnError:error],
        }
    }
}

pub fn guide() -> bool {
    let resource = std::env::current_exe().ok().and_then(|p| {
        p.parent()?
            .parent()
            .map(|p| p.join("Resources/guide/guide.html"))
    });
    let path = resource
        .filter(|p| p.is_file())
        .unwrap_or_else(|| std::path::PathBuf::from("docs/guide.html"));
    if !path.is_file() {
        return false;
    }
    unsafe {
        let url: Id = msg_send![class!(NSURL),fileURLWithPath:&*ns(&path.to_string_lossy())];
        msg_send![&*workspace(),openURL:&*url]
    }
}

pub fn primary_height() -> Option<f64> {
    unsafe {
        let screens: Id = msg_send![class!(NSScreen), screens];
        Some(bounds(msg_send![&**array(&screens).first()?, frame]).h)
    }
}

/// Convert AppKit bottom-left coordinates to the top-left system AX uses.
pub fn quartz_work_area(display: u32, bar: Rect) -> Option<(Rect, Rect)> {
    unsafe {
        let screens: Id = msg_send![class!(NSScreen), screens];
        let list = array(&screens);
        let main = bounds(msg_send![&**list.first()?, frame]);
        let convert = |b: Rect| r(b.x, main.h - b.y - b.h, b.w, b.h);
        for screen in &list {
            let info: Id = msg_send![&**screen, deviceDescription];
            let id: u32 = msg_send![&*get(&info, "NSScreenNumber")?, unsignedIntValue];
            if display == 0 || display == id {
                let visible = bounds(msg_send![&**screen, visibleFrame]);
                return Some((convert(visible), convert(bar)));
            }
        }
        None
    }
}

//! Optional macOS menu extra links. Discovery happens only on demand.
//! Keep application metadata on the UI thread and all potentially slow
//! accessibility calls on one lazy worker. Never synthesize a click.
use super::*;
use crate::mac::{process_path, workspace};
use std::sync::{
    Arc,
    atomic::{AtomicBool, AtomicU64, Ordering},
    mpsc,
};
use std::time::{Duration, Instant};
use tenbar::tray::Source;

unsafe extern "C" {
    fn AXUIElementCopyActionNames(obj: Ptr, names: *mut Ptr) -> i32;
    fn AXUIElementGetTypeID() -> usize;
    fn CFGetTypeID(obj: Ptr) -> usize;
    fn CFStringGetTypeID() -> usize;
    fn CFArrayGetTypeID() -> usize;
    fn CFBooleanGetTypeID() -> usize;
}
struct Owner {
    pid: i32,
    bundle: String,
    path: String,
    name: String,
}
fn owners() -> Vec<Owner> {
    unsafe {
        let list: Id = msg_send![&*workspace(), runningApplications];
        array(&list)
            .iter()
            .filter_map(|app| {
                let pid: i32 = msg_send![app, processIdentifier];
                if pid <= 0 || pid == std::process::id() as i32 {
                    return None;
                }
                let id: Option<Retained<NSString>> = msg_send![app, bundleIdentifier];
                let bundle = id?.to_string();
                let path = process_path(app)?;
                if !path.ends_with(".app") || bundle.is_empty() {
                    return None;
                }
                let name: Option<Retained<NSString>> = msg_send![app, localizedName];
                Some(Owner {
                    pid,
                    bundle,
                    path,
                    name: name?.to_string(),
                })
            })
            .collect()
    }
}
fn as_string(ptr: Ptr) -> Option<String> {
    if ptr.is_null() || unsafe { CFGetTypeID(ptr) != CFStringGetTypeID() } {
        return None;
    }
    Some(unsafe { (&*ptr.cast::<NSString>()).to_string() })
}
// Only documented "attribute unsupported" and "no value" responses
// indicate an optional attribute. A timeout is a failure, never a new ID.
fn optional(ax: &Ax, name: &str) -> Result<Option<Ax>, ()> {
    let mut ptr = null();
    match unsafe { AXUIElementCopyAttributeValue(ax.0, &ns(name), &mut ptr) } {
        0 if !ptr.is_null() => Ok(Some(Ax(ptr))),
        -25205 | -25212 => Ok(None),
        _ => Err(()),
    }
}
fn identifier(ax: &Ax) -> Result<Option<String>, ()> {
    let Some(value) = optional(ax, "AXIdentifier")? else {
        return Ok(None);
    };
    let s = as_string(value.0).ok_or(())?;
    if s.len() > 256 || s.chars().any(char::is_control) {
        return Err(());
    }
    Ok((!s.trim().is_empty()).then_some(s))
}
fn enabled(ax: &Ax) -> bool {
    match optional(ax, "AXEnabled") {
        Ok(None) => true,
        Ok(Some(flag)) => unsafe {
            CFGetTypeID(flag.0) == CFBooleanGetTypeID() && CFBooleanGetValue(flag.0) != 0
        },
        Err(()) => false,
    }
}
fn values(value: &Ax) -> Vec<Ptr> {
    if unsafe { CFGetTypeID(value.0) != CFArrayGetTypeID() } {
        return vec![];
    }
    unsafe {
        (0..CFArrayGetCount(value.0).min(128))
            .map(|i| CFArrayGetValueAtIndex(value.0, i))
            .collect()
    }
}
// Only act on the browser's own File menu. Never send a shortcut to
// whichever window happens to be frontmost, or fall back to a normal window.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub enum BrowserTask {
    Normal,
    Incognito,
    Private,
    InPrivate,
}

impl BrowserTask {
    pub fn from_title(title: &str) -> Option<Self> {
        // Chrome on macOS uses 新規 and ウインドウ, unlike its Windows labels.
        // Match the entire command. Other File menu items may mention a window.
        match title {
            "New Window" => return Some(Self::Normal),
            "New Incognito Window" => return Some(Self::Incognito),
            "New Private Window" => return Some(Self::Private),
            "New InPrivate Window" => return Some(Self::InPrivate),
            _ => {}
        }
        let text = title
            .strip_prefix("新規")
            .or_else(|| title.strip_prefix("新しい"))?;
        let mode = text
            .strip_suffix("ウインドウ")
            .or_else(|| text.strip_suffix("ウィンドウ"))?;
        match mode.trim() {
            "" => Some(Self::Normal),
            "シークレット" => Some(Self::Incognito),
            "プライベート" => Some(Self::Private),
            "InPrivate" => Some(Self::InPrivate),
            _ => None,
        }
    }
}

fn menu_children(element: &Ax) -> Vec<Ax> {
    let Some(children) = element.attr("AXChildren") else {
        return vec![];
    };
    values(&children)
        .into_iter()
        .filter_map(|ptr| unsafe {
            if ptr.is_null() || CFGetTypeID(ptr) != AXUIElementGetTypeID() {
                return None;
            }
            AXUIElementSetMessagingTimeout(ptr, 0.04);
            Some(Ax(CFRetain(ptr)))
        })
        .collect()
}

fn menu_title(item: &Ax) -> Option<String> {
    as_string(item.attr("AXTitle")?.0)
}

#[cfg(debug_assertions)]
pub(crate) fn browser_fixture() -> Vec<(BrowserTask, String, Ax)> {
    // Offscreen screenshots never send AXPress. Give the fixture owned AX references.
    ["新規ウインドウ", "新規シークレット ウインドウ"]
        .into_iter()
        .map(|title| {
            let ptr = unsafe { AXUIElementCreateApplication(std::process::id() as i32) };
            assert!(!ptr.is_null());
            (
                BrowserTask::from_title(title).unwrap(),
                title.into(),
                Ax(ptr),
            )
        })
        .collect()
}

fn file_menu(pid: i32, deadline: Instant) -> Vec<Ax> {
    let app = unsafe {
        let ptr = AXUIElementCreateApplication(pid);
        if ptr.is_null() {
            return vec![];
        }
        AXUIElementSetMessagingTimeout(ptr, 0.04);
        Ax(ptr)
    };
    let Some(bar) = app.attr("AXMenuBar") else {
        return vec![];
    };
    for entry in menu_children(&bar) {
        if Instant::now() >= deadline {
            break;
        }
        if !matches!(menu_title(&entry).as_deref(), Some("ファイル" | "File")) {
            continue;
        }
        return menu_children(&entry)
            .first()
            .map(menu_children)
            .unwrap_or_default();
    }
    vec![]
}

// These actions are only taken from Safari's New Window submenu. Skip the
// generic and private actions. Never derive profile paths from displayed text.
fn profile_window(title: &str) -> bool {
    if BrowserTask::from_title(title).is_some() || title.chars().any(char::is_control) {
        return false;
    }
    title
        .strip_prefix("New ")
        .and_then(|s| s.strip_suffix(" Window"))
        .or_else(|| {
            title.strip_prefix("新規").and_then(|s| {
                s.strip_suffix("ウインドウ")
                    .or_else(|| s.strip_suffix("ウィンドウ"))
            })
        })
        .is_some_and(|name| !name.trim().is_empty())
}

pub fn safari_windows(pid: i32) -> Vec<(String, Ax)> {
    let deadline = Instant::now() + Duration::from_millis(120);
    for entry in file_menu(pid, deadline) {
        if Instant::now() >= deadline {
            break;
        }
        if menu_title(&entry)
            .as_deref()
            .and_then(BrowserTask::from_title)
            != Some(BrowserTask::Normal)
        {
            continue;
        }
        let Some(menu) = menu_children(&entry).into_iter().next() else {
            continue;
        };
        let mut choices = vec![];
        for item in menu_children(&menu) {
            if Instant::now() >= deadline {
                return vec![];
            }
            if let Some(title) = menu_title(&item)
                && profile_window(&title)
                && enabled(&item)
            {
                choices.push((title, item));
            }
        }
        return choices;
    }
    vec![]
}

pub fn press_safari_window(item: &Ax, title: &str) -> bool {
    profile_window(title)
        && menu_title(item).as_deref() == Some(title)
        && enabled(item)
        && unsafe { AXUIElementPerformAction(item.0, &ns("AXPress")) == 0 }
}

#[test]
fn safari_choices_only_include_named_windows() {
    for title in [
        "New Personal Window",
        "新規仕事用ウインドウ",
        "新規「個人」ウィンドウ",
    ] {
        assert!(profile_window(title));
    }
    for title in [
        "New Window",
        "New Private Window",
        "新規プライベートウインドウ",
        "New Tab",
        "新規ウインドウ",
        "Delete Profile",
        "New   Window",
    ] {
        assert!(!profile_window(title));
    }
}

pub fn browser_commands(pid: i32) -> Vec<(BrowserTask, String, Ax)> {
    let deadline = Instant::now() + Duration::from_millis(120);
    let mut commands = vec![];
    for item in file_menu(pid, deadline) {
        if Instant::now() >= deadline {
            break;
        }
        if let Some(title) = menu_title(&item)
            && let Some(task) = BrowserTask::from_title(&title)
            && enabled(&item)
        {
            commands.push((task, title, item));
        }
    }
    commands.sort_by_key(|(task, _, _)| *task);
    commands
}

pub fn press_browser_command(item: &Ax, title: &str) -> bool {
    BrowserTask::from_title(title).is_some()
        && menu_title(item).as_deref() == Some(title)
        && enabled(item)
        && unsafe { AXUIElementPerformAction(item.0, &ns("AXPress")) == 0 }
}

#[test]
fn window_commands_exclude_tabs_and_profile_editors() {
    use BrowserTask::*;
    for (title, task) in [
        ("新規ウインドウ", Normal),
        ("新規シークレット ウインドウ", Incognito),
        ("新しいシークレット ウィンドウ", Incognito),
        ("New Incognito Window", Incognito),
        ("新規プライベートウインドウ", Private),
        ("新しい InPrivate ウィンドウ", InPrivate),
    ] {
        assert_eq!(BrowserTask::from_title(title), Some(task));
    }
    for title in [
        "New Tab",
        "Edit Profile",
        "Close Window",
        "新規タブ",
        "新しいウィンドウで開く",
        "新規シークレット タブ",
        "新規ゲストウインドウ",
    ] {
        assert_eq!(BrowserTask::from_title(title), None);
    }
}

fn actions(ax: &Ax) -> Vec<String> {
    unsafe {
        let mut out = null();
        if AXUIElementCopyActionNames(ax.0, &mut out) != 0 || out.is_null() {
            return vec![];
        }
        let names = Ax(out);
        values(&names).into_iter().filter_map(as_string).collect()
    }
}
fn children(pid: i32, deadline: &Deadline) -> Vec<Ax> {
    unsafe {
        let app = AXUIElementCreateApplication(pid);
        if app.is_null() {
            return vec![];
        }
        let app = Ax(app);
        AXUIElementSetMessagingTimeout(app.0, 0.12);
        let Some(bar) = app.attr("AXExtrasMenuBar") else {
            return vec![];
        };
        if CFGetTypeID(bar.0) != AXUIElementGetTypeID() {
            return vec![];
        }
        AXUIElementSetMessagingTimeout(bar.0, 0.12);
        if !deadline.ready() {
            return vec![];
        }
        let Some(children) = bar.attr("AXChildren") else {
            return vec![];
        };
        if CFGetTypeID(children.0) != CFArrayGetTypeID() || CFArrayGetCount(children.0) > 128 {
            return vec![];
        }
        let list = values(&children);
        if !list
            .iter()
            .all(|p| !p.is_null() && CFGetTypeID(*p) == AXUIElementGetTypeID())
        {
            return vec![];
        }
        list.into_iter()
            .map(|p| {
                AXUIElementSetMessagingTimeout(p, 0.12);
                Ax(CFRetain(p))
            })
            .collect()
    }
}

// Unstable titles and descriptions can contain the current song, counters,
// filenames, or network names. Never persist those. Do not guess a child
// by its position when there are multiple candidates.
fn identities(ids: &[Option<String>]) -> Vec<Option<String>> {
    ids.iter()
        .map(|id| match id {
            Some(s) if ids.iter().filter(|i| *i == id).count() == 1 => Some(format!("id:{s}")),
            None if ids.len() == 1 => Some("session".into()),
            _ => None,
        })
        .collect()
}
struct Deadline {
    until: Instant,
    cancel: Arc<AtomicBool>,
}
impl Deadline {
    fn new(seconds: u64) -> Self {
        Self {
            until: Instant::now() + Duration::from_secs(seconds),
            cancel: Default::default(),
        }
    }
    fn ready(&self) -> bool {
        !self.cancel.load(Ordering::Relaxed) && Instant::now() < self.until
    }
}
pub struct Scan {
    pub choices: Vec<Source>,
    pub incomplete: bool,
}
pub struct Pending {
    cancel: Arc<AtomicBool>,
    pub results: mpsc::Receiver<Scan>,
}
impl Drop for Pending {
    fn drop(&mut self) {
        self.cancel.store(true, Ordering::Relaxed);
    }
}
pub type ResultMessage = Result<(), &'static str>;
enum Job {
    Scan(Vec<Owner>, Deadline, mpsc::Sender<Scan>),
    Open(
        Vec<Owner>,
        Source,
        bool,
        Deadline,
        mpsc::Sender<ResultMessage>,
    ),
    Keep(Vec<u64>),
}
/// Only this worker retains anonymous elements. A new process cannot
/// recover them by position. No AX handle ever crosses a thread boundary.
#[derive(Default)]
pub struct Links(Option<mpsc::Sender<Job>>);
impl Links {
    fn submit(&mut self, job: Job) {
        if self.0.is_none() {
            let (tx, rx) = mpsc::channel();
            if std::thread::Builder::new()
                .name("TenBar menu items".into())
                .spawn(move || worker(rx))
                .is_err()
            {
                return;
            }
            self.0 = Some(tx);
        }
        if let Some(tx) = &self.0
            && tx.send(job).is_err()
        {
            self.0 = None;
        }
    }
    pub fn discover(&mut self) -> Pending {
        let (tx, results) = mpsc::channel();
        let deadline = Deadline::new(8);
        let cancel = deadline.cancel.clone();
        self.submit(Job::Scan(owners(), deadline, tx));
        Pending { results, cancel }
    }
    pub fn perform(&mut self, source: Source, menu: bool) -> mpsc::Receiver<ResultMessage> {
        let (tx, rx) = mpsc::channel();
        let owners=owners().into_iter().filter(|a|matches!(&source,Source::Extra{path,bundle,..} if *path==a.path && *bundle==a.bundle)).collect();
        self.submit(Job::Open(owners, source, menu, Deadline::new(2), tx));
        rx
    }
    pub fn keep(&mut self, entries: &[tenbar::tray::Entry]) {
        if self.0.is_none() {
            return;
        }
        let active: Vec<_> = entries
            .iter()
            .map(|e| e.source.binding())
            .filter(|id| *id != 0)
            .collect();
        if active.is_empty() {
            self.0 = None;
        } else {
            self.submit(Job::Keep(active));
        }
    }
}
struct Held {
    pid: i32,
    key: u64,
    element: Ax,
}
fn hold(handles: &mut Vec<Held>, pid: i32, ax: &Ax) -> u64 {
    static NEXT: AtomicU64 = AtomicU64::new(1);
    if let Some(h) = handles
        .iter()
        .find(|h| h.pid == pid && unsafe { CFEqual(h.element.0, ax.0) != 0 })
    {
        return h.key;
    }
    let key = NEXT.fetch_add(1, Ordering::Relaxed);
    handles.push(Held {
        pid,
        key,
        element: ax.clone(),
    });
    key
}
fn identified(owner: &Owner, stop: &Deadline) -> Vec<(usize, Ax, String)> {
    if !stop.ready() || !trusted() {
        return vec![];
    }
    let items = children(owner.pid, stop);
    let mut ids = Vec::with_capacity(items.len());
    for ax in &items {
        if !stop.ready() {
            return vec![];
        }
        let Ok(id) = identifier(ax) else {
            return vec![];
        };
        ids.push(id);
    }
    let multiple = items.len() > 1;
    items
        .into_iter()
        .zip(identities(&ids))
        .enumerate()
        .filter_map(|(i, (element, id))| Some((if multiple { i + 1 } else { 0 }, element, id?)))
        .collect()
}
fn discover(apps: Vec<Owner>, stop: Deadline, handles: &mut Vec<Held>) -> Scan {
    let mut choices = vec![];
    'outer: for owner in apps {
        if !stop.ready() || !trusted() {
            break;
        }
        for (number, element, identifier) in identified(&owner, &stop) {
            if !stop.ready() {
                break 'outer;
            }
            let list = actions(&element);
            let menu = list.iter().any(|a| a == "AXShowMenu");
            if !menu && !list.iter().any(|a| a == "AXPress") {
                continue;
            }
            let binding = if identifier == "session" {
                hold(handles, owner.pid, &element)
            } else {
                0
            };
            let name = if number > 0 {
                format!("{}　{}", owner.name, number)
            } else {
                owner.name.clone()
            };
            choices.push(Source::Extra {
                bundle: owner.bundle.clone(),
                path: owner.path.clone(),
                name,
                identifier,
                menu,
                binding,
            });
        }
    }
    let mut unique: Vec<_> = choices
        .iter()
        .filter(|s| choices.iter().filter(|t| s.same(t)).count() == 1)
        .cloned()
        .collect();
    unique.sort_by_cached_key(|s| s.label().to_lowercase());
    Scan {
        choices: unique,
        incomplete: !stop.ready(),
    }
}
fn action_name(list: &[String], menu: bool) -> Option<&'static str> {
    if !menu && list.iter().any(|a| a == "AXPress") {
        Some("AXPress")
    } else if list.iter().any(|a| a == "AXShowMenu") {
        Some("AXShowMenu")
    } else {
        None
    }
}
fn perform(
    apps: &[Owner],
    source: &Source,
    menu: bool,
    stop: Deadline,
    handles: &[Held],
) -> ResultMessage {
    const TIMEOUT: &str = "応答が遅いため、操作を取り消しました";
    const MISSING: &str = "上部の項目を確認できません。通知領域の設定で再選択してください";
    let [owner] = apps else {
        return Err(MISSING);
    };
    let Source::Extra {
        identifier,
        binding,
        ..
    } = source
    else {
        return Err(MISSING);
    };
    let mut matches = identified(owner, &stop)
        .into_iter()
        .filter(|(_, _, key)| key == identifier);
    let Some((_, ax, _)) = matches.next() else {
        return Err(MISSING);
    };
    if matches.next().is_some() {
        return Err(MISSING);
    }
    if source.temporary()
        && !handles.iter().any(|h| {
            h.key == *binding && h.pid == owner.pid && unsafe { CFEqual(ax.0, h.element.0) != 0 }
        })
    {
        return Err(MISSING);
    }
    if !stop.ready() {
        return Err(TIMEOUT);
    }
    let name = action_name(&actions(&ax), menu).ok_or("元のアプリがこの操作に対応していません")?;
    if !stop.ready() {
        return Err(TIMEOUT);
    }
    if !enabled(&ax) {
        return Err("この項目は現在使用できません");
    }
    if !trusted() {
        return Err("アクセシビリティの許可が必要です");
    }
    if !stop.ready() {
        return Err(TIMEOUT);
    }
    let code = unsafe {
        AXUIElementSetMessagingTimeout(ax.0, 0.8);
        AXUIElementPerformAction(ax.0, &ns(name))
    };
    match code {
        0 => Ok(()),
        -25204 => Err("連携先の応答を確認できませんでした"),
        _ => Err("上部の項目を開けませんでした"),
    }
}
fn worker(rx: mpsc::Receiver<Job>) {
    let mut held = vec![];
    for job in rx {
        objc2::rc::autoreleasepool(|_| match job {
            Job::Scan(apps, stop, tx) => {
                let _ = tx.send(discover(apps, stop, &mut held));
            }
            Job::Open(apps, source, menu, stop, tx) => {
                let _ = tx.send(perform(&apps, &source, menu, stop, &held));
            }
            Job::Keep(active) => {
                held.retain(|h| active.contains(&h.key));
            }
        });
    }
}
#[test]
fn dropdown_only_uses_a_supported_action() {
    assert_eq!(action_name(&["AXPress".into()], true), None);
    assert_eq!(
        action_name(&["AXShowMenu".into()], false),
        Some("AXShowMenu")
    );
    assert_eq!(
        action_name(&["AXPress".into(), "AXShowMenu".into()], false),
        Some("AXPress")
    );
    assert_eq!(action_name(&[], false), None);
}
#[test]
fn expired_and_closed_scans_stop() {
    let stop = Deadline::new(8);
    let (_, rx) = mpsc::channel();
    let request = Pending {
        cancel: stop.cancel.clone(),
        results: rx,
    };
    assert!(stop.ready());
    drop(request);
    assert!(!stop.ready());
    assert!(!Deadline::new(0).ready());
}
#[test]
fn unique_identifiers_only_and_never_position() {
    let a = Some("a".to_string());
    let b = Some("b".to_string());
    assert_eq!(
        identities(&[a.clone(), None, b.clone(), a.clone()]),
        [None, None, Some("id:b".into()), None]
    );
    assert_eq!(identities(&[None]), [Some("session".into())]);
    assert_eq!(identities(&[None, None]), [None, None]);
    assert_eq!(
        identities(&[b.clone(), a.clone()])[0],
        identities(&[a, b])[1]
    );
}

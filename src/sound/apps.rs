//! AudioProcessMonitor.swift and AppResolver.swift. A process object is a
//! member of a tap, never the key of a saved volume.
use super::hal;
use objc2_core_audio::{
    kAudioHardwarePropertyProcessObjectList, kAudioObjectPropertyScopeOutput,
    kAudioProcessPropertyBundleID, kAudioProcessPropertyDevices,
    kAudioProcessPropertyIsRunningOutput, kAudioProcessPropertyPID,
};
use objc2_foundation::{NSBundle, NSString};
use std::{
    collections::{BTreeMap, HashMap},
    ffi::c_void,
    path::Path,
    sync::OnceLock,
};
use tenbar::model::App;

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Source {
    pub key: String,
    pub path: String,
    pub name: String,
}

#[derive(Clone, Debug)]
pub(super) struct Group {
    pub source: Source,
    pub objects: Vec<u32>,
    pub playback: Playback,
    pub has_output: bool,
}

// A group is playing if any member plays. Only an explicit stop from every
// member can park IO and leave the tap in place. A failed piro read cannot.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub(super) enum Playback {
    Stopped,
    Unknown,
    Playing,
}

fn outer_app(executable: &str) -> Option<&str> {
    Path::new(executable)
        .ancestors()
        .filter(|p| p.extension().is_some_and(|s| s == "app"))
        .last()?
        .to_str()
}

fn executable(pid: i32) -> Option<String> {
    let mut path = [0u8; libc::PROC_PIDPATHINFO_MAXSIZE as usize];
    let len = unsafe { libc::proc_pidpath(pid, path.as_mut_ptr().cast(), path.len() as u32) };
    let bytes = path.get(..usize::try_from(len).ok()?)?;
    let path = std::str::from_utf8(bytes).ok()?.trim_end_matches('\0');
    Path::new(path).is_absolute().then(|| path.to_owned())
}

fn responsible(pid: i32) -> Option<String> {
    type Owner = unsafe extern "C" fn(i32) -> i32;
    static OWNER: OnceLock<Option<Owner>> = OnceLock::new();
    let owner = OWNER.get_or_init(|| unsafe {
        let ptr = libc::dlsym(
            libc::RTLD_DEFAULT,
            c"responsibility_get_pid_responsible_for_pid".as_ptr(),
        );
        (!ptr.is_null()).then(|| std::mem::transmute::<*mut c_void, Owner>(ptr))
    });
    let owner = unsafe { owner.as_ref()?(pid) };
    if owner <= 1 || owner == pid {
        return None;
    }
    executable(owner)
}

fn bundle_id(path: &str) -> Option<String> {
    NSBundle::bundleWithPath(&NSString::from_str(path))?
        .bundleIdentifier()
        .map(|s| s.to_string())
}

fn resolve(
    exe: &str,
    reported: Option<String>,
    owner: impl FnOnce() -> Option<String>,
    bundle: impl Fn(&str) -> Option<String>,
) -> Source {
    // Only system helpers can borrow another process's identity. In particular
    // afplay and shell scripts must not take over Terminal's volume.
    let app = outer_app(exe).map(str::to_owned).or_else(|| {
        let system = exe.starts_with("/System/") || exe.starts_with("/usr/libexec/");
        if system
            && (exe.contains(".xpc/")
                || exe.contains(".framework/")
                || reported
                    .as_deref()
                    .is_some_and(|s| s.starts_with("com.apple.")))
        {
            return outer_app(&owner()?).map(str::to_owned);
        }
        None
    });
    let (path, id, name) = if let Some(path) = app {
        let id = bundle(&path);
        let name = Path::new(&path)
            .file_stem()
            .and_then(|s| s.to_str())
            .unwrap_or(&path)
            .to_owned();
        (path, id, name)
    } else {
        let name = Path::new(exe)
            .file_name()
            .and_then(|s| s.to_str())
            .unwrap_or(exe)
            .to_owned();
        (String::new(), reported, name)
    };
    let key = id
        .filter(|id| !id.is_empty())
        .unwrap_or_else(|| format!("exe:{exe}"));
    Source { key, path, name }
}

fn group(clients: impl IntoIterator<Item = (Source, u32, Playback, bool)>) -> Vec<Group> {
    let mut groups = BTreeMap::new();
    for (source, id, playback, has_output) in clients {
        if source.key == "dev.yuyu1815.TenBar" || id == 0 {
            continue;
        }
        let entry = groups.entry(source.key.clone()).or_insert_with(|| Group {
            source,
            objects: vec![],
            playback: Playback::Stopped,
            has_output: false,
        });
        entry.has_output |= has_output;
        entry.objects.push(id);
        entry.playback = entry.playback.max(playback);
    }
    for entry in groups.values_mut() {
        entry.objects.sort_unstable();
        entry.objects.dedup();
    }
    groups.into_values().collect()
}

struct Client {
    pid: i32,
    source: Source,
    has_output: bool,
}

#[derive(Default)]
pub(super) struct Monitor {
    known: HashMap<u32, Client>,
}
impl Monitor {
    // A process can exit while another app's route is being built. Do not
    // silence a new process that reused an ID from the previous snapshot.
    pub fn current(&self, objects: &[u32], pid: impl Fn(u32) -> Option<u32>) -> bool {
        objects.iter().all(|id| {
            self.known
                .get(id)
                .is_some_and(|client| pid(*id) == Some(client.pid as u32))
        })
    }

    pub fn read(&mut self) -> Option<Vec<Group>> {
        let ids = hal::objects(
            hal::SYSTEM,
            kAudioHardwarePropertyProcessObjectList,
            hal::GLOBAL,
        )?;
        let clients = ids.into_iter().filter_map(|object| {
            let pid = hal::number(object, kAudioProcessPropertyPID)? as i32;
            if pid <= 1 || pid == std::process::id() as i32 {
                return None;
            }
            // IsRunningOutput does not reliably send change notifications.
            let playback = match hal::number(object, kAudioProcessPropertyIsRunningOutput) {
                Some(1) => Playback::Playing,
                Some(0) => Playback::Stopped,
                _ => Playback::Unknown,
            };
            Some((object, pid, playback))
        });
        Some(self.update(
            clients,
            |object, pid| {
                let exe = executable(pid)?;
                Some(resolve(
                    &exe,
                    hal::string(object, kAudioProcessPropertyBundleID),
                    || responsible(pid),
                    bundle_id,
                ))
            },
            |object| {
                hal::objects(
                    object,
                    kAudioProcessPropertyDevices,
                    kAudioObjectPropertyScopeOutput,
                )
                .is_some_and(|ids| ids.iter().any(|&id| id != 0))
            },
        ))
    }

    fn update(
        &mut self,
        observations: impl IntoIterator<Item = (u32, i32, Playback)>,
        source: impl Fn(u32, i32) -> Option<Source>,
        output_device: impl Fn(u32) -> bool,
    ) -> Vec<Group> {
        let mut next = HashMap::new();
        let mut clients = Vec::new();
        for (object, pid, playback) in observations {
            let mut client = match self.known.remove(&object) {
                Some(client) if client.pid == pid => client,
                _ => {
                    let Some(source) = source(object, pid) else {
                        continue;
                    };
                    Client {
                        pid,
                        source,
                        has_output: false,
                    }
                }
            };
            // A pause can clear the output device list. Retain evidence only
            // for this live process object, independently of route activity.
            client.has_output =
                client.has_output || playback == Playback::Playing || output_device(object);
            clients.push((client.source.clone(), object, playback, client.has_output));
            next.insert(object, client);
        }
        self.known = next;
        group(clients)
    }
}

// A running app with a saved volume may not have opened a HAL client yet.
// The UI supplies its usual running-app list. No AppKit calls on the worker.
pub(super) fn running(apps: &[App]) -> Vec<Source> {
    apps.iter()
        .filter_map(|app| {
            let key =
                bundle_id(&app.path).or_else(|| Some(format!("exe:{}", executable(app.pid)?)))?;
            Some(Source {
                key,
                path: app.path.clone(),
                name: app.name.clone(),
            })
        })
        .collect()
}

#[cfg(debug_assertions)]
impl Source {
    pub fn example(path: &str, name: &str) -> Self {
        Self {
            key: format!("example:{name}"),
            path: path.into(),
            name: name.into(),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn browser_helpers_belong_to_the_outer_application() {
        assert_eq!(
            outer_app("/Applications/Browser.app/Contents/Helpers/Audio.app/Contents/MacOS/Audio"),
            Some("/Applications/Browser.app")
        );
        assert_eq!(outer_app("/usr/libexec/service"), None);
        assert_eq!(outer_app("/a.app.backup/bin/script"), None);
    }

    #[test]
    fn chrome_helpers_group_under_the_outer_bundle_even_if_one_pauses() {
        let app = "/Applications/Google Chrome.app";
        let make = |exe: &str| {
            resolve(
                exe,
                Some("helper".into()),
                || panic!(),
                |path| {
                    assert_eq!(path, app);
                    Some("com.google.Chrome".into())
                },
            )
        };
        let helper = make(&format!(
            "{app}/Contents/Helpers/Chrome Helper.app/Contents/MacOS/Chrome Helper"
        ));
        let parent = make(&format!("{app}/Contents/MacOS/Google Chrome"));
        let rows = group([
            (helper, 45, Playback::Playing, true),
            (parent, 10, Playback::Stopped, false),
        ]);
        assert_eq!(rows.len(), 1);
        assert_eq!(rows[0].source.key, "com.google.Chrome");
        assert!(rows[0].has_output);
        assert_eq!(rows[0].objects, [10, 45]);
        assert_eq!(rows[0].playback, Playback::Playing);
    }

    #[test]
    fn output_history_expires_with_the_object_or_pid_even_for_the_same_bundle() {
        let mut monitor = Monitor::default();
        let source = |_, _| Some(resolve("/usr/bin/afplay", None, || None, |_| None));
        let stopped = [(12, 410, Playback::Stopped)];
        assert!(!monitor.update(stopped, source, |_| false)[0].has_output);
        assert!(monitor.update(stopped, source, |_| true)[0].has_output);
        let paused = monitor.update(stopped, source, |_| false);
        assert!(paused[0].has_output);
        assert_eq!(paused[0].playback, Playback::Stopped);

        let reused = [(12, 411, Playback::Stopped)];
        assert!(!monitor.update(reused, source, |_| false)[0].has_output);
        monitor.update([(12, 411, Playback::Playing)], source, |_| false);
        assert!(monitor.update(reused, source, |_| false)[0].has_output);
        assert!(!monitor.update([(13, 411, Playback::Stopped)], source, |_| false)[0].has_output);
        assert!(monitor.update([], source, |_| false).is_empty());
        assert!(!monitor.update(reused, source, |_| false)[0].has_output);
    }

    #[test]
    fn refuse_a_missing_or_reused_object_before_muting() {
        let mut monitor = Monitor::default();
        let source = resolve("/usr/bin/afplay", None, || None, |_| None);
        monitor.update(
            [(12, 410, Playback::Playing), (13, 411, Playback::Playing)],
            |_, _| Some(source.clone()),
            |_| panic!(),
        );
        assert!(monitor.current(&[12, 13], |id| Some(id + 398)));
        assert!(!monitor.current(&[12], |_| None));
        assert!(!monitor.current(&[12, 13], |_| Some(410)));
        assert!(!monitor.current(&[14], |_| Some(412)));
    }

    #[test]
    fn webkit_uses_the_responsible_bundle_and_commands_keep_their_path() {
        let gpu = "/System/Volumes/Preboot/Cryptexes/OS/WebKit.framework/com.apple.WebKit.GPU.xpc/Contents/MacOS/com.apple.WebKit.GPU";
        let webkit = resolve(
            gpu,
            Some("com.apple.WebKit.GPU".into()),
            || Some("/Applications/Safari.app/Contents/MacOS/Safari".into()),
            |path| (path == "/Applications/Safari.app").then(|| "com.apple.Safari".into()),
        );
        assert_eq!(webkit.key, "com.apple.Safari");
        assert_eq!(webkit.name, "Safari");
        assert_eq!(
            resolve(gpu, None, || None, |_| None).name,
            "com.apple.WebKit.GPU"
        );
        let command = resolve("/usr/bin/afplay", None, || panic!(), |_| panic!());
        assert_eq!(command.name, "afplay");
        assert_eq!(command.key, "exe:/usr/bin/afplay");
        assert_ne!(
            resolve("/opt/bin/afplay", None, || None, |_| None).key,
            command.key
        );
        let own = resolve(
            "/Applications/TenBar.app/Contents/MacOS/TenBar",
            None,
            || None,
            |_| Some("dev.yuyu1815.TenBar".into()),
        );
        assert!(group([(own, 7, Playback::Playing, true)]).is_empty());
    }
}

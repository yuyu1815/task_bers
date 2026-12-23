//! Discover clients only while the panel is open. After dismissal, monitor
//! only active routes. Identify them by exact process objects and output.
use super::{addr, device, get, ids, tap, text};
use std::{
    path::Path,
    time::{Duration, Instant},
};

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Source {
    output: u32,
    uid: String,
    clients: Vec<(u32, i32)>,
    pub path: String,
    pub name: String,
}

fn outer_app(executable: &str) -> Option<&str> {
    Path::new(executable)
        .ancestors()
        .filter(|p| p.extension().is_some_and(|s| s == "app"))
        .last()?
        .to_str()
}

fn app_path(pid: i32) -> Option<String> {
    let mut path = [0u8; libc::PROC_PIDPATHINFO_MAXSIZE as usize];
    let len = unsafe { libc::proc_pidpath(pid, path.as_mut_ptr().cast(), path.len() as u32) };
    let path = std::str::from_utf8(path.get(..usize::try_from(len).ok()?)?).ok()?;
    outer_app(path).map(str::to_owned)
}

fn playing(id: u32, output: u32) -> Option<i32> {
    if id == 0 || get(id, &addr(b"piro", b"glob"))? != 1 {
        return None;
    }
    let pid = get(id, &addr(b"ppid", b"glob"))? as i32;
    (pid > 1
        && pid != std::process::id() as i32
        && ids(id, &addr(b"pdv#", b"outp"))?.contains(&output))
    .then_some(pid)
}

impl Source {
    fn live(&self) -> bool {
        !self.clients.is_empty()
            && !self.path.is_empty()
            && device() == Some(self.output)
            && text(self.output, b"uid ").as_ref() == Some(&self.uid)
            && self.clients.iter().all(|&(id, pid)| {
                playing(id, self.output) == Some(pid) && app_path(pid).as_ref() == Some(&self.path)
            })
    }

    fn route(&self, gain: Option<u8>) -> Result<tap::Route, &'static str> {
        if !self.live() {
            return Err("再生先が変わりました");
        }
        let objects: Vec<_> = self.clients.iter().map(|c| c.0).collect();
        tap::Route::start(&objects, self.output, &self.uid, gain)
    }

    #[cfg(debug_assertions)]
    pub fn example(path: &str, name: &str) -> Self {
        Self {
            output: 0,
            uid: String::new(),
            clients: vec![],
            path: path.to_owned(),
            name: name.to_owned(),
        }
    }
}

fn discover() -> Result<Vec<Source>, &'static str> {
    let output = device().ok_or("再生デバイスを選択してください")?;
    tap::check(output)?;
    let uid = text(output, b"uid ").ok_or("出力機器を確認できません")?;
    let mut rows: Vec<Source> = vec![];
    for id in ids(1, &addr(b"prs#", b"glob")).ok_or("再生中のアプリを取得できません")?
    {
        let Some(pid) = playing(id, output) else {
            continue;
        };
        let path = app_path(pid).unwrap_or_default();
        if !path.is_empty()
            && let Some(row) = rows.iter_mut().find(|r| r.path == path)
        {
            row.clients.push((id, pid));
            continue;
        }
        let name = Path::new(&path)
            .file_stem()
            .and_then(|s| s.to_str())
            .map(str::to_owned)
            .or_else(|| text(id, b"pbid"))
            .unwrap_or_else(|| "音声サービス".into());
        rows.push(Source {
            output,
            uid: uid.clone(),
            clients: vec![(id, pid)],
            path,
            name,
        });
    }
    for row in &mut rows {
        row.clients.sort_unstable();
    }
    rows.sort_by(|a, b| a.name.cmp(&b.name).then(a.clients.cmp(&b.clients)));
    Ok(rows)
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub struct Level {
    pub value: u8,
    pub muted: bool,
}

impl Level {
    pub fn new(value: u8) -> Self {
        Self {
            value: value.min(100),
            muted: false,
        }
    }
    pub fn toggled(self) -> Self {
        Self {
            muted: !self.muted,
            ..self
        }
    }
    fn gain(self) -> u8 {
        if self.muted { 0 } else { self.value }
    }
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum State {
    Off,
    Unsupported,
    Checking,
    Ready(Level),
    Failed(&'static str),
}

struct Session {
    source: Source,
    state: State,
    path: Option<tap::Route>,
    last_signal: Instant,
}

impl Session {
    fn stop(&mut self, state: State) {
        self.path = None;
        self.state = state;
    }

    fn begin(&mut self, gain: Option<u8>) {
        match self.source.route(gain) {
            Ok(route) => {
                self.last_signal = Instant::now();
                self.path = Some(route);
            }
            Err(reason) => self.stop(State::Failed(reason)),
        }
    }

    fn poll(&mut self) {
        let Some(path) = &self.path else { return };
        match path.signal() {
            Err(reason) => self.stop(State::Failed(reason)),
            Ok(signal) => {
                if signal {
                    self.last_signal = Instant::now();
                }
                if let Some(next) = transition(self.state, signal, self.last_signal.elapsed()) {
                    self.stop(next);
                }
            }
        }
    }
}

// Core Audio can return zeroes for a denied request as well as silence.
// A successful AudioDeviceStart alone is never evidence of permission.
fn transition(state: State, signal: bool, elapsed: Duration) -> Option<State> {
    match state {
        State::Checking if signal => Some(State::Ready(Level::new(100))),
        State::Checking if elapsed >= Duration::from_secs(15) => {
            Some(State::Failed("無音または収録が未許可"))
        }
        State::Ready(_) if !signal && elapsed >= Duration::from_secs(3) => {
            Some(State::Failed("無音のため調節を解除"))
        }
        _ => None,
    }
}

#[derive(Default)]
pub struct Mixer(Vec<Session>);

impl Mixer {
    pub fn adjusting(&self) -> bool {
        self.0
            .iter()
            .any(|s| matches!(s.state, State::Ready(level) if level.gain() < 100))
    }

    pub fn snapshot(&mut self) -> Result<Vec<(Source, State)>, &'static str> {
        let sources = match discover() {
            Ok(sources) => sources,
            Err(error) => {
                self.0.clear();
                return Err(error);
            }
        };
        // A new helper process must never silently join an existing tap.
        self.0.retain(|s| sources.contains(&s.source));
        Ok(sources
            .into_iter()
            .map(|source| {
                let state = if source.path.is_empty() {
                    State::Unsupported
                } else {
                    self.0
                        .iter()
                        .find(|s| s.source == source)
                        .map_or(State::Off, |s| s.state)
                };
                (source, state)
            })
            .collect())
    }

    pub fn poll(&mut self, visible: bool) {
        self.0.retain_mut(|session| {
            // A non-muting probe is fresh for a short window, including
            // across the system prompt. A later adjustment needs a new check.
            if session.path.is_none() {
                if session.last_signal.elapsed() >= Duration::from_secs(30)
                    && (!visible || matches!(session.state, State::Ready(_)))
                {
                    return false;
                }
                // The panel snapshot already checks inactive sessions.
                return true;
            }
            // A Bluetooth device can change profiles without changing its
            // ID. The visible snapshot checks the stream layout as well.
            if !session.source.live() || (!visible && tap::check(session.source.output).is_err()) {
                return false;
            }
            session.poll();
            true
        });
    }

    pub fn enable(&mut self, source: &Source) {
        self.0.retain(|s| s.source != *source);
        let mut s = Session {
            source: source.clone(),
            state: State::Checking,
            path: None,
            last_signal: Instant::now(),
        };
        s.begin(None);
        self.0.push(s);
    }

    pub fn set(&mut self, source: &Source, level: Level) -> State {
        let Some(s) = self.0.iter_mut().find(|s| s.source == *source) else {
            return State::Off;
        };
        if !matches!(s.state, State::Ready(_)) {
            return s.state;
        }
        s.state = State::Ready(level);
        if level.gain() == 100 {
            s.path = None;
        } else if let Some(path) = &s.path {
            path.set(level.gain());
        } else {
            s.begin(Some(level.gain()));
        }
        s.state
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
    fn waiting_for_permission_cannot_activate_a_silent_source() {
        assert_eq!(
            transition(State::Checking, false, Duration::from_secs(1)),
            None
        );
        assert!(matches!(
            transition(State::Checking, false, Duration::from_secs(15)),
            Some(State::Failed(_))
        ));
        assert_eq!(
            transition(State::Checking, true, Duration::ZERO),
            Some(State::Ready(Level::new(100)))
        );
        assert!(matches!(
            transition(State::Ready(Level::new(57)), false, Duration::from_secs(3)),
            Some(State::Failed(_))
        ));
    }

    #[test]
    fn muting_preserves_the_previous_level() {
        let level = Level::new(64);
        assert_eq!(level.toggled().gain(), 0);
        assert_eq!(level.toggled().toggled().gain(), 64);
        assert_eq!(Level::new(255).gain(), 100);
    }

    #[test]
    fn only_attenuation_or_mute_needs_to_survive_a_panel_close() {
        let mut mixer = Mixer(vec![Session {
            source: Source {
                output: 0,
                uid: String::new(),
                clients: vec![],
                path: String::new(),
                name: "Fixture".into(),
            },
            state: State::Checking,
            path: None,
            last_signal: Instant::now(),
        }]);
        assert!(!mixer.adjusting());
        for (state, active) in [
            (State::Ready(Level::new(100)), false),
            (State::Ready(Level::new(100).toggled()), true),
            (State::Ready(Level::new(65)), true),
            (State::Ready(Level::new(0)), true),
            (State::Failed("stopped"), false),
        ] {
            mixer.0[0].state = state;
            assert_eq!(mixer.adjusting(), active);
        }
    }

    #[test]
    fn identical_names_do_not_retarget_a_gain_change() {
        let source = Source {
            output: 55,
            uid: "old".into(),
            clients: vec![(77, 3600)],
            path: "/App.app".into(),
            name: "App".into(),
        };
        let mut mix = Mixer(vec![Session {
            source: source.clone(),
            state: State::Ready(Level::new(100)),
            path: None,
            last_signal: Instant::now(),
        }]);
        for changed in [
            Source {
                uid: "new".into(),
                ..source.clone()
            },
            Source {
                clients: vec![(77, 8021)],
                ..source.clone()
            },
            Source {
                clients: vec![(88, 3600)],
                ..source.clone()
            },
        ] {
            assert_eq!(mix.set(&changed, Level::new(30)), State::Off);
        }
        assert_eq!(mix.0[0].state, State::Ready(Level::new(100)));
    }

    #[test]
    fn expired_checks_cannot_start_a_new_muting_tap() {
        let source = Source {
            output: 0,
            uid: String::new(),
            clients: vec![],
            path: String::new(),
            name: "Fixture".into(),
        };
        let mut mix = Mixer(vec![Session {
            source: source.clone(),
            state: State::Ready(Level::new(100)),
            path: None,
            last_signal: Instant::now() - Duration::from_secs(31),
        }]);
        mix.poll(true);
        assert_eq!(mix.set(&source, Level::new(50)), State::Off);
        mix.enable(&source);
        assert!(matches!(mix.0[0].state, State::Failed(_)));
        assert!(mix.0[0].path.is_none());
    }
}

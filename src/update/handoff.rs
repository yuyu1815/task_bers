//! Keep the old process alive (hidden, keys released) until the new bar has
//! been running for five seconds. An inherited flock leaves no gap for another copy
//! or install.sh, even if exec succeeds and the new code immediately exits.
use super::{policy::Version, signature::EXECUTABLE};
use crate::power;
use std::{
    fs::File,
    io::{self, Read, Write},
    os::{
        fd::{AsFd, AsRawFd, OwnedFd},
        unix::{
            fs::{MetadataExt, OpenOptionsExt},
            net::UnixStream,
        },
    },
    path::Path,
    process::Stdio,
    time::{Duration, Instant},
};

const UPDATED: &str = "--updated";
const RESTORED: &str = "--restored";
const STARTUP_GRACE: Duration = Duration::from_secs(5);

pub struct Receipt {
    socket: UnixStream,
    pub restored: bool,
}
impl Receipt {
    fn inherit(normal: &File, lock: &File, socket: UnixStream, restored: bool) -> io::Result<Self> {
        let (a, b) = (lock.metadata()?, normal.metadata()?);
        if !a.is_file() || a.dev() != b.dev() || a.ino() != b.ino() {
            return Err(io::ErrorKind::InvalidInput.into());
        }
        socket.peer_addr()?;
        socket.set_nonblocking(true)?;
        Ok(Self { socket, restored })
    }
    pub fn ready(mut self) -> bool {
        self.socket.write_all(&greeting(Version::current())).is_ok()
    }
}

fn greeting(version: Version) -> Vec<u8> {
    format!("TenBar {version} ready\n").into_bytes()
}

pub fn instance(path: &Path, restart: bool) -> io::Result<(File, Option<Receipt>)> {
    let normal = File::options()
        .read(true)
        .write(true)
        .create(true)
        .truncate(false)
        .mode(0o600)
        .custom_flags(libc::O_NOFOLLOW)
        .open(path)?;
    let option = restart.then(|| std::env::args_os().nth(2)).flatten();
    let restored = match option.as_deref().and_then(|o| o.to_str()) {
        Some(UPDATED) => false,
        Some(RESTORED) => true,
        _ => return Ok((normal, None)),
    };
    let lock = File::from(io::stdin().as_fd().try_clone_to_owned()?);
    let socket = UnixStream::from(io::stdout().as_fd().try_clone_to_owned()?);
    let receipt = Receipt::inherit(&normal, &lock, socket, restored)?;
    // The duplicates are close-on-exec. Do not pass the lock or the
    // acknowledgement socket to programs started later by the new bar.
    let null = File::options().read(true).write(true).open("/dev/null")?;
    for fd in [libc::STDIN_FILENO, libc::STDOUT_FILENO] {
        if unsafe { libc::dup2(null.as_raw_fd(), fd) } == -1 {
            return Err(io::Error::last_os_error());
        }
    }
    Ok((lock, Some(receipt)))
}

pub fn launch(app: &Path, version: Version, lock: &File, restored: bool) -> io::Result<()> {
    launch_with_timeout(app, version, lock, restored, Duration::from_secs(20))
}

// One deadline for the whole greeting. A stalled or partially started app
// must not keep the original hidden for another 20 seconds per byte.
fn ready(reader: &mut UnixStream, version: Version, limit: Duration) -> bool {
    let start = Instant::now();
    let expected = greeting(version);
    let mut buf = vec![0; expected.len()];
    let mut read = 0;
    while read < buf.len() {
        let remaining = limit.saturating_sub(start.elapsed());
        if remaining.is_zero() || reader.set_read_timeout(Some(remaining)).is_err() {
            return false;
        }
        match reader.read(&mut buf[read..]) {
            Ok(0) => return false,
            Ok(n) => read += n,
            Err(e) if e.kind() == io::ErrorKind::Interrupted => continue,
            Err(_) => return false,
        }
        if buf[..read] != expected[..read] {
            return false;
        }
    }
    true
}

pub(super) fn launch_with_timeout(
    app: &Path,
    version: Version,
    lock: &File,
    restored: bool,
    limit: Duration,
) -> io::Result<()> {
    let (mut reader, writer) = UnixStream::pair()?;
    let mut child = power::replacement(&app.join(EXECUTABLE))
        .arg(if restored { RESTORED } else { UPDATED })
        .stdin(Stdio::from(lock.try_clone()?))
        .stdout(Stdio::from(OwnedFd::from(writer)))
        .spawn()?;

    if ready(&mut reader, version, limit) {
        // Only the old process's worker waits. The new event loop runs
        // normally, and both processes still share the locked description.
        let start = Instant::now();
        loop {
            match child.try_wait() {
                Ok(Some(status)) if status.success() => return Ok(()), // user quit
                Ok(Some(_)) => return Err(io::Error::other("TenBar exited during startup")),
                Ok(None) => {
                    let left = STARTUP_GRACE.saturating_sub(start.elapsed());
                    if left.is_zero() {
                        return Ok(());
                    }
                    std::thread::sleep(left.min(Duration::from_millis(50)));
                }
                Err(_) => break,
            }
        }
    }
    // Only terminate our unresponsive child. It must be gone before rollback.
    let _ = child.kill();
    let _ = child.wait();
    Err(io::Error::other("TenBar startup failed"))
}

#[test]
fn only_the_real_instance_lock_is_inherited_and_the_notice_is_once() {
    use super::{Action, Activity, Updates, location::Scratch};
    let temp = Scratch::new(&std::env::temp_dir().canonicalize().unwrap()).unwrap();
    let path = temp.path.join("instance.lock");
    let (parent, _) = instance(&path, false).unwrap();
    assert!(power::acquire(&parent, false));
    let inherited = parent.try_clone().unwrap();
    let normal = File::open(path).unwrap();
    let (mut read, write) = UnixStream::pair().unwrap();
    let other = File::create(temp.path.join("other")).unwrap();
    assert!(Receipt::inherit(&normal, &other, write.try_clone().unwrap(), false).is_err());
    let receipt = Receipt::inherit(&normal, &inherited, write, false).unwrap();
    assert!(power::acquire(&inherited, true));
    drop(parent);
    assert!(!power::acquire(&normal, false));
    let mut updates = Updates {
        receipt: Some(receipt),
        ..Default::default()
    };
    let busy = Activity {
        settings: true,
        ..Default::default()
    };
    assert!(matches!(updates.poll(false, true, busy), Action::None));
    let mut greeting_bytes = Vec::new();
    read.read_to_end(&mut greeting_bytes).unwrap();
    assert_eq!(greeting_bytes, greeting(Version::current()));
    assert!(
        matches!(updates.poll(false,true,Activity::default()),Action::Notice(text) if text.contains(super::CURRENT))
    );
    assert!(matches!(
        updates.poll(false, true, Activity::default()),
        Action::None
    ));
    drop(inherited);
    // A parallel posix_spawn may still be closing CLOEXEC descriptors.
    assert!(power::acquire(&normal, true));
}

//! The release format, network allowlist and timers have no dependency on AppKit.
use super::Result;
use std::{fmt, time::Duration};

pub const RELEASES: &str = "https://github.com/yuyu1815/task_bers/releases";
pub const CURRENT: &str = env!("CARGO_PKG_VERSION");
pub const ZIP_LIMIT: usize = 64 * 1024 * 1024;
pub const SUM_LIMIT: usize = 1024;
pub const STARTUP: Duration = Duration::from_secs(30);
const DAY: u64 = 24 * 3600;

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub struct Version(pub [u32; 3]);

impl fmt::Display for Version {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let [a, b, c] = self.0;
        write!(f, "{a}.{b}.{c}")
    }
}

pub fn number(value: &str) -> Option<u32> {
    if !value.bytes().all(|b| b.is_ascii_digit()) || value.len() > 1 && value.starts_with('0') {
        return None;
    }
    value.parse().ok()
}

impl Version {
    pub fn tag(tag: &str) -> Option<Self> {
        let mut parts = tag.strip_prefix('v')?.split('.');
        let version = Self([
            number(parts.next()?)?,
            number(parts.next()?)?,
            number(parts.next()?)?,
        ]);
        parts.next().is_none().then_some(version)
    }

    pub fn current() -> Self {
        Self::tag(concat!("v", env!("CARGO_PKG_VERSION"))).expect("TenBar package version")
    }

    pub fn redirect(url: &str) -> Result<Self> {
        url.strip_prefix(RELEASES)
            .and_then(|s| s.strip_prefix("/tag/"))
            .and_then(Self::tag)
            .ok_or("公開版のタグを確認できません")
    }

    pub fn filename(self) -> String {
        format!("TenBar-v{self}-arm64.zip")
    }
}

// Parse only the ASCII form we send to NSURLSession. Reject credentials, explicit
// ports, escaped authorities, fragments and ambiguous slash/backslash forms.
pub fn allowed_url(url: &str) -> bool {
    let Some((host, _)) = url.strip_prefix("https://").and_then(|s| s.split_once('/')) else {
        return false;
    };
    url.len() <= 8192
        && url
            .bytes()
            .all(|b| b.is_ascii_graphic() && !matches!(b, b'\\' | b'#'))
        && host.len() <= 253
        && (host == "github.com" || host.ends_with(".githubusercontent.com"))
        && host.split('.').all(|s| {
            (1..=63).contains(&s.len())
                && !s.starts_with('-')
                && !s.ends_with('-')
                && s.bytes()
                    .all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'-')
        })
}

pub fn checksum(bytes: &[u8], filename: &str) -> Option<[u8; 32]> {
    if bytes.len() > SUM_LIMIT || !bytes.is_ascii() {
        return None;
    }
    let s = std::str::from_utf8(bytes).ok()?;
    let s = s
        .strip_suffix("\r\n")
        .or_else(|| s.strip_suffix('\n'))
        .unwrap_or(s);
    let (hash, suffix) = s.split_at_checked(64)?;
    if !hash.bytes().all(|b| b.is_ascii_hexdigit())
        || !suffix.is_empty()
            && suffix
                .strip_prefix("  ")
                .or_else(|| suffix.strip_prefix(" *"))
                != Some(filename)
    {
        return None;
    }
    let mut digest = [0; 32];
    for (out, pair) in digest.iter_mut().zip(hash.as_bytes().chunks_exact(2)) {
        *out = u8::from_str_radix(std::str::from_utf8(pair).ok()?, 16).ok()?;
    }
    Some(digest)
}

/// Set one deadline relative to completion. Never try to catch up missed days.
pub fn next_check(now: Duration, failures: u32) -> Duration {
    let interval = if failures == 0 {
        DAY
    } else {
        (900 << (failures - 1).min(7)).min(DAY)
    };
    now.saturating_add(Duration::from_secs(interval))
}

#[derive(Default, Clone, Copy)]
pub struct Activity {
    pub flyout: bool,
    pub drag: bool,
    pub settings: bool,
    pub keyboard: bool,
    pub pointer: bool,
    // An adjusted route received nonzero samples within the last ten seconds.
    pub audio_adjusted: bool,
    pub showing_desktop: bool,
    // Don't interrupt a drag outside TenBar, but it isn't a bar interaction.
    pub mouse_down: bool,
}
impl Activity {
    pub fn busy(self) -> bool {
        self.flyout || self.drag || self.settings || self.keyboard || self.pointer
    }
    pub fn can_install(self, quiet: Duration, ready_for: Duration) -> bool {
        !self.busy()
            && !self.mouse_down
            && (!self.audio_adjusted || ready_for >= Duration::from_secs(DAY))
            && !self.showing_desktop
            && quiet >= Duration::from_secs(180)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn tags_are_canonical_and_ordered_numerically() {
        let parse = |s| Version::tag(s).unwrap();
        assert!(parse("v1.10.1") > parse("v1.9.20"));
        assert!(parse("v2.0.0") > parse("v1.99.99"));
        assert_eq!(parse("v0.0.0").to_string(), "0.0.0");
        for bad in [
            "",
            "1.2.3",
            "V1.2.3",
            "v1",
            "v1.2",
            "v1.2.3.4",
            "v01.2.3",
            "v1.+1.0",
            "v1..3",
            "v1.2.3-rc",
            "v1.2.3+1",
            "v1.2.3\n",
            "v4294967296.0.0",
            "v１.２.３",
        ] {
            assert!(Version::tag(bad).is_none(), "{bad}");
        }
        let location = format!("{RELEASES}/tag/v1.2.3");
        assert_eq!(Version::redirect(&location), Ok(parse("v1.2.3")));
        for bad in [
            location.replace("yuyu1815", "another"),
            format!("{location}/"),
            format!("{location}?q"),
        ] {
            assert!(Version::redirect(&bad).is_err());
        }
    }

    #[test]
    fn redirects_only_reach_exact_github_or_asset_subdomains() {
        for url in [
            "https://github.com/",
            "https://release-assets.githubusercontent.com/p?a=1%20b&b=2",
            "https://a.b.githubusercontent.com/file",
        ] {
            assert!(allowed_url(url), "{url}");
        }
        for url in [
            "http://github.com/",
            "file:///tmp/github.com",
            "https://api.github.com/",
            "https://githubusercontent.com/",
            "https://github.com.evil.net/",
            "https://evilgithub.com/",
            "https://notgithubusercontent.com/",
            "https://github.com@evil.com/file",
            "https://x@github.com/",
            "https://x@a.githubusercontent.com/a",
            "https://a..githubusercontent.com/",
            "https://github.com:91/",
            "https://github.com./",
            "https://github.com\\@evil.com/",
            "https://%2e.githubusercontent.com/",
            "https://github.com/a#b",
            "https://github.com/\n",
        ] {
            assert!(!allowed_url(url), "{url}");
        }
    }

    #[test]
    fn digest_is_one_record_for_the_expected_asset() {
        let hash = "aB".repeat(32);
        for suffix in ["", "\n", "  file.zip\n", " *file.zip\r\n"] {
            assert_eq!(
                checksum(format!("{hash}{suffix}").as_bytes(), "file.zip"),
                Some([0xab; 32])
            );
        }
        for bad in [
            hash[..63].to_string(),
            "X".repeat(64),
            "あ".repeat(24),
            format!("{hash}  other.zip"),
            format!("{hash}\n{hash}"),
            format!("{hash}f"),
            "0".repeat(1025),
        ] {
            assert!(checksum(bad.as_bytes(), "file.zip").is_none());
        }
    }

    #[test]
    fn normal_interval_and_bounded_backoff_restart_from_now() {
        let after_sleep = Duration::from_secs(5 * DAY);
        for (n, delay) in [
            (0, DAY),
            (1, 900),
            (2, 1800),
            (3, 3600),
            (7, 57600),
            (8, DAY),
            (u32::MAX, DAY),
        ] {
            assert_eq!(
                next_check(after_sleep, n),
                after_sleep + Duration::from_secs(delay)
            );
        }
    }

    #[test]
    fn after_a_day_only_the_audio_veto_expires() {
        let quiet = Duration::from_secs(180);
        let day = Duration::from_secs(DAY);
        let audio = Activity {
            audio_adjusted: true,
            ..Default::default()
        };
        assert!(!audio.can_install(quiet, day - Duration::from_nanos(1)));
        assert!(audio.can_install(quiet, day));
        assert!(!audio.can_install(quiet - Duration::from_nanos(1), day));
        for busy in [
            Activity {
                settings: true,
                ..audio
            },
            Activity {
                drag: true,
                ..audio
            },
            Activity {
                keyboard: true,
                ..audio
            },
            Activity {
                pointer: true,
                ..audio
            },
            Activity {
                flyout: true,
                ..audio
            },
            Activity {
                mouse_down: true,
                ..audio
            },
            Activity {
                showing_desktop: true,
                ..audio
            },
        ] {
            assert!(!busy.can_install(quiet, day));
        }
    }

    #[test]
    fn require_a_quiet_bar_and_no_interaction() {
        let quiet = Duration::from_secs(180);
        let free = Activity::default();
        assert!(!free.can_install(quiet - Duration::from_nanos(1), Duration::ZERO));
        assert!(free.can_install(quiet, Duration::ZERO));
        for busy in [
            Activity {
                flyout: true,
                ..free
            },
            Activity { drag: true, ..free },
            Activity {
                settings: true,
                ..free
            },
            Activity {
                keyboard: true,
                ..free
            },
            Activity {
                pointer: true,
                ..free
            },
            Activity {
                audio_adjusted: true,
                ..free
            },
            Activity {
                showing_desktop: true,
                ..free
            },
        ] {
            assert!(!busy.can_install(quiet, Duration::ZERO));
        }
    }
}

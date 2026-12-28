use objc2_foundation::{NSBundle, NSString};

fn bundle_id(path: &str) -> Option<String> {
    NSBundle::bundleWithPath(&NSString::from_str(path))
        .and_then(|bundle| bundle.bundleIdentifier())
        .map(|id| id.to_string())
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum Profiles {
    // Deliver a fresh startup request. Picker availability is a browser preference.
    Startup,
    // Gecko's profile manager, with no profile name or directory.
    Manager,
    // File > New Window > New [profile] Window, when Safari exposes it.
    Safari,
    Standard,
}

pub(super) fn profiles(path: &str) -> Option<Profiles> {
    strategy(&bundle_id(path)?)
}

pub(super) fn recognized(path: &str) -> bool {
    profiles(path).is_some()
}

fn strategy(id: &str) -> Option<Profiles> {
    use Profiles::*;
    Some(match id {
        "com.google.Chrome"
        | "com.google.Chrome.beta"
        | "com.google.Chrome.dev"
        | "com.google.Chrome.canary"
        | "com.brave.Browser"
        | "com.microsoft.edgemac"
        | "com.microsoft.edgemac.Beta"
        | "com.microsoft.edgemac.Dev"
        | "com.microsoft.edgemac.Canary"
        | "com.vivaldi.Vivaldi" => Startup,
        "org.mozilla.firefox"
        | "org.mozilla.firefoxdeveloperedition"
        | "org.mozilla.nightly"
        | "app.zen-browser.zen"
        | "org.mozilla.floorp"
        | "net.librewolf.librewolf" => Manager,
        "com.apple.Safari" | "com.apple.SafariTechnologyPreview" => Safari,
        "com.operasoftware.Opera"
        | "company.thebrowser.Browser"
        | "company.thebrowser.dia"
        | "com.openai.atlas"
        | "ai.perplexity.comet"
        | "com.naver.Whale"
        | "net.imput.helium" => Standard,
        _ => return None,
    })
}

pub(super) fn presentation(
    task: crate::windows::extras::BrowserTask,
) -> (&'static str, &'static str) {
    use crate::windows::extras::BrowserTask::*;
    match task {
        Normal => ("新しいウィンドウ", "app"),
        Incognito => ("新しいシークレット ウィンドウ", "incognito"),
        Private => ("新しいプライベート ウィンドウ", "incognito"),
        InPrivate => ("新しい InPrivate ウィンドウ", "incognito"),
    }
}

#[test]
fn routes_only_known_browsers_to_their_own_profile_actions() {
    use Profiles::*;
    for id in [
        "com.google.Chrome",
        "com.google.Chrome.beta",
        "com.google.Chrome.dev",
        "com.google.Chrome.canary",
        "com.brave.Browser",
        "com.microsoft.edgemac",
        "com.microsoft.edgemac.Beta",
        "com.microsoft.edgemac.Dev",
        "com.microsoft.edgemac.Canary",
        "com.vivaldi.Vivaldi",
    ] {
        assert_eq!(strategy(id), Some(Startup));
    }
    for id in [
        "org.mozilla.firefox",
        "org.mozilla.firefoxdeveloperedition",
        "org.mozilla.nightly",
        "app.zen-browser.zen",
        "org.mozilla.floorp",
        "net.librewolf.librewolf",
    ] {
        assert_eq!(strategy(id), Some(Manager));
    }
    for id in ["com.apple.Safari", "com.apple.SafariTechnologyPreview"] {
        assert_eq!(strategy(id), Some(Safari));
    }
    for id in [
        "com.operasoftware.Opera",
        "company.thebrowser.Browser",
        "company.thebrowser.dia",
        "com.openai.atlas",
        "ai.perplexity.comet",
        "com.naver.Whale",
        "net.imput.helium",
    ] {
        assert_eq!(strategy(id), Some(Standard));
    }
    for id in [
        "com.google.Chrome.helper",
        "com.google.Chrome.app.myapp",
        "com.apple.Finder",
        "org.mozilla.firefox.helper",
    ] {
        assert_eq!(strategy(id), None);
    }
}

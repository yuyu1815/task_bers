#!/bin/bash
# Install only the supplied, signed TenBar build. All renames are on the
# destination volume. A failed switch retains a usable app and its backup.
set -euo pipefail
source "$(dirname "$0")/identity.sh"
bundle=${1:?expected a TenBar app bundle}
destination="$HOME/Applications/TenBar.app"
is_tenbar() {
    [[ -d "$1" && ! -L "$1" && -f "$1/Contents/Info.plist" &&
       "$(/usr/libexec/PlistBuddy -c 'Print CFBundleIdentifier' "$1/Contents/Info.plist")" == dev.yuyu1815.TenBar ]]
}
is_tenbar "$bundle" || { echo "Invalid TenBar bundle." >&2; exit 1; }
support="$HOME/Library/Application Support/TenBar"
mkdir -p "$support"
# Same flock as Rust's File::try_lock. Keep this inode even after unlocking.
# The running bar hands its locked descriptor straight to the replacement.
[[ ! -L "$support" && ! -L "$support/instance.lock" ]] || exit 1
exec 9>>"$support/instance.lock"
/usr/bin/lockf -st 0 9 || { echo "Quit TenBar and wait for any update to finish." >&2; exit 1; }
/usr/bin/codesign --verify --strict --deep "$bundle"
req=$(designated_requirement "$bundle")
if [[ -z $req || $req == cdhash* ]]; then
    echo "Refusing to install an ad-hoc build." >&2
    exit 1
fi
mkdir -p "$HOME/Applications"
if [[ -e "$destination" || -L "$destination" ]]; then
    is_tenbar "$destination" || { echo "Refusing to replace an unrelated app." >&2; exit 1; }
    if ! same_identity "$destination" "$bundle"; then
        if [[ ${2:-} != --migrate-signature ]]; then
            echo "Signature changed. Keeping your installed TenBar. To migrate once, use ./build install --migrate-signature" >&2
            exit 1
        fi
        echo "Migrating TenBar's identity. macOS may ask for permissions again."
    fi
    while read -r pid; do
        if [[ -n $pid && "$(/bin/ps -ww -p "$pid" -o comm=)" == "$destination/Contents/MacOS/TenBar" ]]; then
            echo "Quit the installed TenBar before updating." >&2; exit 1
        fi
    done < <(/usr/bin/pgrep -x TenBar || true)
fi
next=$(mktemp -d "$HOME/Applications/.tenbar.XXXXXXXX")
cleanup_install() {
    if [[ -d "$next/previous.app" && ! -e "$destination" ]]; then
        # If recovery itself fails, leave the original intact in staging.
        mv "$next/previous.app" "$destination" || return 1
    fi
    rm -rf "$next"
}
trap cleanup_install EXIT
ditto "$bundle" "$next/TenBar.app"
/usr/bin/codesign --verify --deep --strict -R="$req" "$next/TenBar.app"
if [[ -d "$destination" ]]; then
    backup="$support/Backups"
    mkdir -p "$backup"
    [[ ! -L "$backup" && ! -d "$backup/TenBar-previous.zip" ]] || exit 1
    ditto -c -k --norsrc --noextattr --keepParent "$destination" "$next/previous.zip"
    /usr/bin/unzip -tq "$next/previous.zip" >/dev/null
    mv -f "$next/previous.zip" "$backup/TenBar-previous.zip"
    mv "$destination" "$next/previous.app"
fi
mv "$next/TenBar.app" "$destination"
echo "Installed $destination"

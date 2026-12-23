#!/bin/bash
# A temporary debug-only bundle gives AppKit the same Japanese localization
# as the shipped app. Never deploy, register or launch this as the real bar.
set -euo pipefail
cd "$(dirname "$0")/.."
[[ -x target/debug/tenbar && ! -L target ]] || { echo 'Run ./build check first' >&2; exit 1; }
stage=$(mktemp -d "$PWD/target/.render.XXXXXXXX")
trap 'rm -rf "$stage"' EXIT
app="$stage/TenBarGuide.app"
mkdir -p "$app/Contents/MacOS"
cp bundle/Info.plist "$app/Contents/"
# The off-screen guide also runs without a logged-in graphical session.
# Do not register the temporary fixture as a second menu bar application.
/usr/libexec/PlistBuddy -c 'Set CFBundleIdentifier dev.yuyu1815.TenBarGuide' \
    -c 'Delete LSUIElement' -c 'Add LSBackgroundOnly bool true' "$app/Contents/Info.plist"
cp target/debug/tenbar "$app/Contents/MacOS/TenBar"
"$app/Contents/MacOS/TenBar" --snapshots
if [[ ${1:-} == --refresh ]]; then
    for png in docs/*.png; do
        cp "target/shots/${png##*/}" "$png"
    done
fi

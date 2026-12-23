#!/bin/bash
# Run the Rust test harness itself as a signed, disposable TenBar. The harness
# reads only these local ZIPs. No source override is compiled into the app.
set -euo pipefail
cd "$(dirname "$0")/.."
source tests/signing-home.sh
runner=$(cargo test --locked --offline --no-run --bin tenbar --message-format=json |
    sed -nE 's/.*"executable":"([^"]+)".*/\1/p' | tail -1)
[[ -x "$runner" && $(uname -m) == arm64 ]] || exit 1
sample=$(mktemp -d /private/tmp/tenbar-update.XXXXXXXX)
trap 'rm -rf "$sample"' EXIT
test_signing_home "$sample"
export TENBAR_TEST_ROOT="$sample"
mkdir -p "$sample/Library/Application Support/TenBar" "$sample/other/Library/Caches"
cp -R "$sample/Library/Caches/dev.yuyu1815.TenBar.build" "$sample/other/Library/Caches/"
app="$sample/Applications/TenBar.app"
mkdir -p "$app/Contents/MacOS"
cp bundle/Info.plist "$app/Contents/"
cp "$runner" "$app/Contents/MacOS/TenBar"
./scripts/sign.sh "$app"
fixture() {
    local label=$1 version=9.8.7 build=700 app="$sample/$1/TenBar.app"
    local plist="$app/Contents/Info.plist" args=(-arch arm64)
    mkdir -p "$app/Contents/MacOS" "$app/Contents/Resources"
    cp bundle/Info.plist "$plist"
    echo original > "$app/Contents/Resources/sample"
    if [[ $label == crash ]]; then
        version=9.8.6
        args+=(-DEXIT_BEFORE_READY)
    fi
    if [[ $label == wrong-build ]]; then build=1; fi
    /usr/libexec/PlistBuddy -c "Set CFBundleShortVersionString $version" -c "Set CFBundleVersion $build" "$plist"
    if [[ $label == wrong-version ]]; then /usr/libexec/PlistBuddy -c 'Set CFBundleShortVersionString 9.8.5' "$plist"; fi
    if [[ $label == too-new ]]; then /usr/libexec/PlistBuddy -c 'Set LSMinimumSystemVersion 999.0' "$plist"; fi
    /usr/bin/clang "${args[@]}" "-DTENBAR_VERSION=\"$version\"" tests/update-client.c -o "$app/Contents/MacOS/TenBar"
    case $label in
        foreign) HOME="$sample/other" ./scripts/sign.sh "$app" ;;
        adhoc) /usr/bin/codesign -fs - "$app" ;;
        *) ./scripts/sign.sh "$app" ;;
    esac
    if [[ $label == tampered ]]; then echo changed > "$app/Contents/Resources/sample"; fi
    if [[ $label == link ]]; then ln -s ../../../../outside "$app/Contents/Resources/escape"; fi
    /usr/bin/ditto -c -k --norsrc --noextattr --keepParent "$app" "$sample/$label.zip"
    /usr/bin/shasum -a 256 "$sample/$label.zip" | cut -d' ' -f1 > "$sample/$label.sha256"
}
for label in good foreign adhoc tampered wrong-version wrong-build too-new link crash; do
    fixture "$label"
done
"$app/Contents/MacOS/TenBar" --exact update::install::tests::signed_releases --ignored --nocapture

#!/bin/bash
# Local release preparation only. Run after the normal release build and signing.
set -euo pipefail
cd "$(dirname "$0")/.."
source scripts/identity.sh
app="$PWD/dist/TenBar.app"
[[ -d dist && ! -L dist && -d "$app" && ! -L "$app" ]] || exit 1
# Public fingerprint from the existing release. A new local signing identity
# can build TenBar, but cannot produce an archive for this update channel.
release_leaf=f213f6f86dece057300f573f744d85f1f260c52d
verify_signature() {
    local req pattern='^identifier "dev\.yuyu1815\.TenBar" and certificate leaf = H"([a-fA-F0-9]{40})"$'
    req=$(designated_requirement "$1")
    if [[ ! $req =~ $pattern ]] || [[ $(/usr/bin/tr A-F a-f <<< "${BASH_REMATCH[1]}") != "$release_leaf" ]]; then
        echo "Expected the published TenBar certificate and identifier." >&2
        exit 1
    fi
    /usr/bin/codesign --verify --strict --deep --all-architectures -R="$req" "$1" ||
        { echo "Invalid release signature." >&2; exit 1; }
}
verify_signature "$app"
get_field() {
    /usr/libexec/PlistBuddy -c "Print $2" "$1/Contents/Info.plist"
}
package=$(cargo pkgid --locked --offline -p tenbar)
version=${package##*[@#]}
build=$(/usr/libexec/PlistBuddy -c 'Print CFBundleVersion' bundle/Info.plist)
[[ $version =~ ^(0|[1-9][0-9]*)\.(0|[1-9][0-9]*)\.(0|[1-9][0-9]*)$ && $build =~ ^[1-9][0-9]*$ ]] || exit 1
name="TenBar-v$version-arm64.zip"
stage=$(mktemp -d "$PWD/dist/.archive.XXXXXXXX")
trap 'rm -rf "$stage"' EXIT
verify_metadata() {
    local bundle=$1
    [[ "$(get_field "$bundle" CFBundleIdentifier)" == dev.yuyu1815.TenBar &&
       "$(get_field "$bundle" CFBundleExecutable)" == TenBar &&
       "$(get_field "$bundle" CFBundlePackageType)" == APPL &&
       "$(get_field "$bundle" CFBundleShortVersionString)" == "$version" &&
       "$(get_field "$bundle" CFBundleVersion)" == "$build" &&
       "$(get_field "$bundle" LSMinimumSystemVersion)" == 14.0 &&
       "$(/usr/bin/lipo -archs "$bundle/Contents/MacOS/TenBar")" == arm64 ]] ||
        { echo "Invalid identifier, version or architecture." >&2; exit 1; }
    [[ -z "$(/usr/bin/find "$bundle" ! -type d ! -type f -print -quit)" ]] || exit 1
}
verify_metadata "$app"
/usr/bin/ditto -c -k --norsrc --noextattr --keepParent "$app" "$stage/$name"
(
    cd "$stage"
    /usr/bin/shasum -a 256 "$name" > "$name.sha256"
    /usr/bin/shasum -a 256 -c "$name.sha256"
    /usr/bin/unzip -tq "$name"
)
# Run the updater's exact checksum, ZIP limits, extractor and metadata checks.
# An archive this client cannot read must never make it into dist as an asset.
TENBAR_ARCHIVE_DIR="$stage" cargo test --locked --offline --bin tenbar \
    update::install::tests::release_archive -- --ignored --exact
verify_signature "$stage/unpacked/TenBar.app"
verify_metadata "$stage/unpacked/TenBar.app"
/usr/bin/cmp "$app/Contents/MacOS/TenBar" "$stage/unpacked/TenBar.app/Contents/MacOS/TenBar"
for asset in "$name" "$name.sha256"; do
    [[ ! -L "dist/$asset" && ! -d "dist/$asset" ]] || exit 1
done
mv -f "$stage/$name" "$stage/$name.sha256" dist/
printf 'Verified dist/%s and dist/%s.sha256\n' "$name" "$name"

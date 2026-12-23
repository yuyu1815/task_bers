#!/bin/bash
# Prove that changing code preserves identity, but changing the key does not.
set -euo pipefail
cd "$(dirname "$0")/.."
source scripts/identity.sh
source tests/signing-home.sh
sample=$(mktemp -d)
trap 'rm -rf "$sample"' EXIT
test_signing_home "$sample"
for name in v1 v2; do
    app="$sample/$name.app"
    mkdir -p "$app/Contents/MacOS"
    cp bundle/Info.plist "$app/Contents/"
    echo "int main(void) {return ${name#v};}" | /usr/bin/clang -x c - -o "$app/Contents/MacOS/TenBar"
    ./scripts/sign.sh "$app"
done
first="$sample/v1.app"
second="$sample/v2.app"
cd_hash() {
    /usr/bin/codesign -dvvv "$1" 2>&1 | sed -n 's/^CDHash=//p'
}
[[ -n "$(cd_hash "$first")" && "$(cd_hash "$first")" != "$(cd_hash "$second")" ]]
same_identity "$first" "$second"
echo 'PASS: different executable hashes satisfy both versions of the signing requirement'
/usr/bin/ditto "$second" "$sample/other.app"
mkdir -p "$sample/other/Library/Caches"
cp -R "$HOME/Library/Caches/dev.yuyu1815.TenBar.build" "$sample/other/Library/Caches/"
HOME="$sample/other" ./scripts/sign.sh "$sample/other.app"
if same_identity "$first" "$sample/other.app"; then exit 1; fi
echo 'PASS: same bundle identifier, different certificate rejected'
unlink "$sample/other/Library/Application Support/TenBarSigning/certificate.pem"
if HOME="$sample/other" ./scripts/sign.sh "$sample/other.app"; then exit 1; fi
echo 'PASS: missing certificate will not cause a silent key change'
/usr/bin/codesign -fs - "$second"
if same_identity "$first" "$second"; then exit 1; fi
echo 'PASS: ad-hoc signature rejected'

# Exercise the installer with a disposable home and the existing small
# executable fixtures. No test writes to the user's installed application.
sandbox="$sample/install test"
dst="$sandbox/Applications/TenBar.app"
settings="$sandbox/Library/Application Support/TenBar"
mkdir -p "$sandbox/Applications" "$settings"
echo 'unchanged' > "$settings/settings.json"
install_sample() { HOME="$sandbox" ./scripts/install.sh "$@"; }
ditto "$second" "$dst"
if install_sample "$first"; then exit 1; fi
same_identity "$second" "$dst"
echo 'PASS: changed signing requirement blocked and old app intact'
install_sample "$first" --migrate-signature
same_identity "$first" "$dst"
backup="$settings/Backups/TenBar-previous.zip"
ditto -x -k "$backup" "$sample/restore"
same_identity "$second" "$sample/restore/TenBar.app"
echo 'PASS: explicit first migration and verified restorable archive'
./scripts/sign.sh "$second"
install_sample "$second"
[[ "$(cd_hash "$dst")" == "$(cd_hash "$second")" ]]
[[ "$(cat "$settings/settings.json")" == unchanged ]]
echo 'PASS: subsequent normal update with changed binary and unchanged settings'
if install_sample "$sample/other.app"; then exit 1; fi
same_identity "$dst" "$first"
mv "$dst" "$sandbox/real.app"
ln -s "$sandbox/real.app" "$dst"
if install_sample "$second" --migrate-signature; then exit 1; fi
[[ -L "$dst" ]]
unlink "$dst"
mkdir -p "$dst/Contents"
cp bundle/Info.plist "$dst/Contents/"
/usr/libexec/PlistBuddy -c 'Set CFBundleIdentifier example.unrelated' "$dst/Contents/Info.plist"
if install_sample "$first" --migrate-signature; then exit 1; fi
[[ "$(/usr/libexec/PlistBuddy -c 'Print CFBundleIdentifier' "$dst/Contents/Info.plist")" == example.unrelated ]]
echo 'PASS: foreign key, symlink and unrelated app protected'

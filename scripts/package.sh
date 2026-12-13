#!/bin/bash
set -euo pipefail
mkdir -p dist
stage=$(mktemp -d "$PWD/dist/.stage.XXXXXXXX")
trap 'rm -rf "$stage"' EXIT
app="$stage/TenBar.app"
mkdir -p "$app/Contents/MacOS" "$app/Contents/Resources"
cp bundle/Info.plist "$app/Contents/"
cp target/release/tenbar "$app/Contents/MacOS/TenBar"
plutil -lint "$app/Contents/Info.plist"
if [[ ! -f target/TenBar.icns || bundle/TenBar.svg -nt target/TenBar.icns ]]; then
    icons="$stage/TenBar.iconset"
    mkdir -p "$icons"
    sips -s format png bundle/TenBar.svg --out "$stage/original.png" >/dev/null
    for n in 16 32 128 256 512; do
        sips -z "$n" "$n" "$stage/original.png" --out "$icons/icon_${n}x${n}.png" >/dev/null
        sips -z "$((n*2))" "$((n*2))" "$stage/original.png" --out "$icons/icon_${n}x${n}@2x.png" >/dev/null
    done
    iconutil -c icns "$icons" -o target/TenBar.icns
fi
cp target/TenBar.icns "$app/Contents/Resources/"
mkdir -p "$app/Contents/Resources/guide"
cp docs/guide.html docs/*.png "$app/Contents/Resources/guide/"
codesign --force --sign "${TENBAR_SIGN_IDENTITY:--}" --timestamp=none "$app"
codesign --verify --strict "$app"
if [[ -e dist/TenBar.app ]]; then mv dist/TenBar.app "$stage/previous.app"; fi
mv "$app" dist/TenBar.app
du -sh dist/TenBar.app

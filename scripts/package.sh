#!/bin/bash
set -euo pipefail
mkdir -p dist
stage=$(mktemp -d "$PWD/dist/.stage.XXXXXXXX")
trap 'rm -rf "$stage"' EXIT
app="$stage/TenBar.app"
mkdir -p "$app/Contents/MacOS" "$app/Contents/Resources"
cp bundle/Info.plist "$app/Contents/"
cp target/release/tenbar "$app/Contents/MacOS/TenBar"
# A strong reference prevents even the main bar from starting on macOS 14.0/14.1.
symbols=$(/usr/bin/nm -u "$app/Contents/MacOS/TenBar")
if grep -Eq 'AudioHardware(Create|Destroy)ProcessTap|CATapDescription' <<<"$symbols"; then
    echo "TenBar must resolve the macOS 14.2 tap API at runtime." >&2
    exit 1
fi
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
cp THIRD_PARTY_NOTICES.md "$app/Contents/Resources/"
guide="$app/Contents/Resources/guide"
mkdir -p "$guide"
# Ship only the pictures used by the offline guide. Keep README artwork,
# development captures and any local screenshots out of signed bundles.
cp docs/guide.html docs/{actions,alphabet,bar,battery,control,extras,hover,icons,jump,keyboard,maximized,network,peek,power,preferences,rail,right,search,search-settings,selected,settings,settings-flow,settings-home,setup,setup-access,setup-dock,setup-restart,shortcuts,sound,start,systems,taskbar-area,tiles,tray-flow,tray-menu,update,view,winx}.png "$guide/"
if command -v node >/dev/null; then node tests/guide.mjs "$guide"; fi
./scripts/sign.sh "$app"
if [[ -e dist/TenBar.app ]]; then mv dist/TenBar.app "$stage/previous.app"; fi
mv "$app" dist/TenBar.app
du -sh dist/TenBar.app

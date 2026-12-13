#!/bin/bash
# Run preflights as the app through LaunchServices. A direct child of a
# terminal could otherwise report that terminal's privacy grants.
set -euo pipefail
cd "$(dirname "$0")/.."
source scripts/identity.sh
app="$HOME/Applications/TenBar.app"
plist="$app/Contents/Info.plist"
if [[ -L "$app" || ! -f "$plist" || "$(/usr/libexec/PlistBuddy -c 'Print CFBundleIdentifier' "$plist")" != dev.yuyu1815.TenBar ]]; then
    echo "インストール済みの TenBar が見つかりません。" >&2
    exit 1
fi
/usr/bin/codesign --verify --deep --strict "$app"
echo "TenBar $(/usr/libexec/PlistBuddy -c 'Print CFBundleShortVersionString' "$plist")  $app"
req=$(designated_requirement "$app")
if [[ $req == cdhash* ]]; then
    echo "○ アドホック署名（実行ファイルのハッシュに依存）"
elif [[ -n $req ]]; then
    echo "✓ コード署名を検証しました"
fi
if [[ -d dist/TenBar.app ]]; then
    if same_identity "$app" dist/TenBar.app; then
        echo "✓ インストール済みとビルド版の署名要件が双方向で一致"
    else
        echo "△ 署名要件が異なります。更新時に再許可が必要になる場合があります。"
    fi
fi
version=$(/usr/libexec/PlistBuddy -c 'Print CFBundleVersion' "$plist")
if [[ $version =~ ^[0-9]+$ ]] && ((version >= 2)); then
    out=$(mktemp)
    trap 'rm -f "$out"' EXIT
    /usr/bin/open -gnW --stdout "$out" "$app" --args --permissions
    if [[ $(wc -l < "$out") -ne 3 ]]; then
        echo "TenBar の許可を確認できませんでした。" >&2
        exit 1
    fi
    cat "$out"
else
    echo "TenBar 本体による許可の確認は v0.2.0 以降で使えます。"
fi

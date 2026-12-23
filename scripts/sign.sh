#!/bin/bash
# Use a single local identity for successive builds. No keychain, trust
# settings, TCC records, or network time-stamping services are involved.
set -euo pipefail
app=${1:?expected an app bundle}
if [[ -n ${TENBAR_SIGN_IDENTITY:-} ]]; then
    [[ $TENBAR_SIGN_IDENTITY != - ]] || { echo "Ad-hoc signatures cannot preserve TenBar's identity." >&2; exit 2; }
    /usr/bin/codesign --force --sign "$TENBAR_SIGN_IDENTITY" --timestamp=none "$app"
    /usr/bin/codesign --verify --deep --strict "$app"
    exit
fi

version=0.29.0
case $(uname -m) in
    arm64) arch=aarch64
        archive_hash=d1a532150adaf90048260d76359261aa716abafc45c53c5dc18845029184334a
        tool_hash=6c4623db45f1d89af439a2ce42fd65798ef56aaaa3e4ced48879be05f750aacb ;;
    x86_64) arch=x86_64
        archive_hash=14ef11bedd51a8d95eafd767939ae96d5900e5a61511bef75bb21db6e7c74140
        tool_hash=21588902f0698182c21b14d9623c424eb32595f675ace5b31dc1c3f3b0223ec1 ;;
    *) echo "Unsupported build architecture" >&2; exit 2 ;;
esac
verify_hash() {
    [[ -f "$1" && ! -L "$1" && "$(/usr/bin/shasum -a 256 "$1" | cut -d' ' -f1)" = "$2" ]]
}
cache="$HOME/Library/Caches/dev.yuyu1815.TenBar.build"
identity="$HOME/Library/Application Support/TenBarSigning"
umask 077
mkdir -p "$cache" "$(dirname "$identity")"
[[ ! -L "$cache" && -O "$cache" ]] || exit 1
tmp=$(mktemp -d "$cache/staging.XXXXXXXX")
trap 'rm -rf "$tmp"' EXIT
signer="$cache/rcodesign-$version-$arch"
if ! verify_hash "$signer" "$tool_hash"; then
    if [[ ${TENBAR_SIGN_OFFLINE:-0} == 1 ]]; then
        echo "A verified cached copy of rcodesign is required for offline tests." >&2
        exit 1
    fi
    pkg=apple-codesign-$version-$arch-apple-darwin
    echo "Fetching rcodesign $version and verifying SHA-256"
    /usr/bin/curl --proto '=https' --tlsv1.2 -fsSL --retry 2 --max-time 120 \
        "https://github.com/indygreg/apple-platform-rs/releases/download/apple-codesign/$version/$pkg.tar.gz" -o "$tmp/tool.tar.gz"
    verify_hash "$tmp/tool.tar.gz" "$archive_hash" || { echo "Invalid signer archive" >&2; exit 1; }
    /usr/bin/tar xOzf "$tmp/tool.tar.gz" "$pkg/rcodesign" > "$tmp/rcodesign"
    verify_hash "$tmp/rcodesign" "$tool_hash" || { echo "Invalid signer binary" >&2; exit 1; }
    chmod 700 "$tmp/rcodesign"
    mv -f "$tmp/rcodesign" "$signer"
fi
if [[ ! -e "$identity" && ! -L "$identity" ]]; then
    # Generate off to the side, then exclusively reserve our final directory.
    # A partial pair must fail closed, never silently rotate one of the keys.
    echo "Creating TenBar's persistent signing identity on this Mac"
    /usr/bin/openssl req -x509 -newkey rsa:3072 -nodes -sha256 -days 7300 \
        -subj "/CN=TenBar Local Code Signing" \
        -addext "keyUsage=critical,digitalSignature" \
        -addext "extendedKeyUsage=critical,codeSigning" \
        -addext "basicConstraints=critical,CA:FALSE" \
        -keyout "$tmp/private.pem" -out "$tmp/certificate.pem" 2>"$tmp/keygen.log" || {
            cat "$tmp/keygen.log" >&2; exit 1
        }
    mkdir -m 700 "$identity"
    mv "$tmp/private.pem" "$tmp/certificate.pem" "$identity/"
fi
for path in "$identity" "$identity/private.pem" "$identity/certificate.pem"; do
    if [[ ! -e "$path" || -L "$path" || ! -O "$path" ]] || (( 8#$(stat -f %Lp "$path") & 077 )); then
        echo "TenBar's signing identity is incomplete or not private. Restore the original key and certificate." >&2
        exit 1
    fi
done
key="$identity/private.pem"
cert="$identity/certificate.pem"
[[ -f "$key" && -f "$cert" ]] || exit 1
/usr/bin/openssl x509 -checkend 0 -noout -in "$cert" >/dev/null
# Apple's requirement syntax uses the SHA-1 certificate fingerprint.
# This only identifies the leaf certificate. The code is signed with SHA-256.
fingerprint=$(/usr/bin/openssl x509 -noout -fingerprint -sha1 -in "$cert" | cut -d= -f2 | tr -d ':')
[[ $fingerprint =~ ^[A-Fa-f0-9]{40}$ ]] || exit 1
requirement="identifier \"dev.yuyu1815.TenBar\" and certificate leaf = H\"$fingerprint\""
/usr/bin/csreq -r "=$requirement" -b "$tmp/requirement.bin"
umask 022
"$signer" sign --timestamp-url none --pem-source "$key" --pem-source "$cert" \
    --code-requirements-file "$tmp/requirement.bin" "$app"
/usr/bin/codesign --verify --deep --strict -R="$requirement" "$app"

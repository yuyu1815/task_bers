# Source from a test only. Reuse the cached public tool, never the user's
# signing identity, Applications, settings directory or backup archive.
test_signing_home() {
    local cache="Library/Caches/dev.yuyu1815.TenBar.build"
    local signer
    case $(uname -m) in
        arm64) signer=rcodesign-0.29.0-aarch64 ;;
        x86_64) signer=rcodesign-0.29.0-x86_64 ;;
        *) exit 1 ;;
    esac
    [[ -f "$HOME/$cache/$signer" && ! -L "$HOME/$cache/$signer" ]] ||
        { echo "The cached rcodesign binary is required for offline signing tests." >&2; exit 1; }
    mkdir -p "$1/$cache"
    cp "$HOME/$cache/$signer" "$1/$cache/"
    export HOME="$1"
    export CFFIXED_USER_HOME="$1"
    export TENBAR_SIGN_OFFLINE=1
    unset TENBAR_SIGN_IDENTITY
}

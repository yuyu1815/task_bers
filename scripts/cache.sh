# Sourced by ./build from the repository root. Never follow a target symlink
# or clean a directory Cargo did not mark as disposable.
check_target() {
    if [[ -L target ]] || [[ -e target && ! -d target ]]; then
        echo "Unsafe target path" >&2
        return 1
    fi
}
free_mib() {
    df -Pk . | awk 'NR==2 {print int($4/1024)}'
}
low_space() {
    local free
    free=$(free_mib)
    [[ "$free" =~ ^[0-9]+$ ]] && (( free < reserve ))
}
clean_local() {
    check_target || return 1
    [[ -d target ]] || return 0
    if [[ -L target/CACHEDIR.TAG ]] || ! grep -qx 'Signature: 8a477f597d28d172789f06886806bc55' target/CACHEDIR.TAG; then
        echo "Unrecognized target directory, skipping cleanup" >&2
        return 1
    fi
    cargo clean --locked --target-dir "$PWD/target"
}
check_space() {
    check_target
    if low_space; then
        echo "Low disk space. Cleaning TenBar's build directory." >&2
        clean_local
    fi
    local free
    free=$(free_mib)
    if [[ ! "$free" =~ ^[0-9]+$ ]] || (( free < 512 )); then
        echo "At least 512 MiB of free space is needed. No other folders were touched." >&2
        exit 1
    fi
}

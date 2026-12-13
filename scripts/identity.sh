# Check both directions as recommended by TN3127. A default ad-hoc DR is
# printed with a leading "#", and explicitly denotes a single code hash.
designated_requirement() {
    /usr/bin/codesign -dr - "$1" 2>&1 | sed -nE 's/^(# )?designated => (.+)$/\2/p'
}
same_identity() {
    local first second
    first=$(designated_requirement "$1") || return 1
    second=$(designated_requirement "$2") || return 1
    [[ -n "$first" && -n "$second" ]] &&
        /usr/bin/codesign --verify --strict -R="$first" "$2" 2>/dev/null &&
        /usr/bin/codesign --verify --strict -R="$second" "$1" 2>/dev/null
}

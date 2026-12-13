#!/bin/bash
set -eu
cd "$(dirname "$0")/.."
source scripts/cache.sh
# A fresh disposable crate, never the live project's target.
sample=$(mktemp -d)
cd "$sample"
mkdir src
printf '[package]\nname = "clean_test"\nversion = "0.0.1"\nedition = "2024"\n' > Cargo.toml
echo 'fn main(){}' > src/main.rs
CARGO_TARGET_DIR="$sample/target" cargo build --offline
reserve=9999999
check_space
test ! -e target
echo 'Verified automatic cleanup'
mkdir target
touch target/handwritten
if clean_local; then exit 1; fi
test -f target/handwritten
mv target files
ln -s files target
if clean_local; then exit 1; fi
test -f files/handwritten
echo 'Verified unmarked and linked directories are preserved'
unlink target
unlink files/handwritten
unlink src/main.rs
unlink Cargo.toml
unlink Cargo.lock
rmdir files src
cd ..
rmdir "$sample"

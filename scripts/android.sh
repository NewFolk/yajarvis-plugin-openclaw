#!/bin/sh
# Build the Android Station (aarch64, API 23) from the current sources.
# Needs the Android NDK r25+ and the aarch64-linux-android Rust target.
set -eu
cd "$(dirname "$0")/.."
if [ "$#" -ne 0 ]; then
    echo "Usage: ANDROID_NDK_HOME=/path/to/ndk sh scripts/android.sh" >&2
    exit 2
fi
python3 scripts/version.py check
ndk=${ANDROID_NDK_HOME:-${ANDROID_NDK_LATEST_HOME:?Android NDK r25+ is required: set ANDROID_NDK_HOME}}
ndk=$(cd "$ndk" && pwd)
set -- "$ndk"/toolchains/llvm/prebuilt/*/bin
if [ "$#" -ne 1 ] || [ ! -x "$1/aarch64-linux-android23-clang" ]; then
    echo "Android API 23 compiler not found in $ndk" >&2
    exit 1
fi
bin=$1
export ANDROID_NDK_HOME="$ndk" ANDROID_NDK_ROOT="$ndk" ANDROID_PLATFORM=android-23
export CC_aarch64_linux_android="$bin/aarch64-linux-android23-clang"
export CXX_aarch64_linux_android="$bin/aarch64-linux-android23-clang++"
export AR_aarch64_linux_android="$bin/llvm-ar"
export CARGO_TARGET_AARCH64_LINUX_ANDROID_LINKER="$CC_aarch64_linux_android"
cargo build --locked --release --target aarch64-linux-android
binary="${CARGO_TARGET_DIR:-target}/aarch64-linux-android/release/plugin"
# Android has a dynamic loader. Accept only the standard API 23 system
# libraries used by Rust and its dependencies; never require a bundled .so.
dynamic=$("$bin/llvm-readelf" --dynamic "$binary")
printf '%s\n' "$dynamic"
printf '%s\n' "$dynamic" | python3 -c '
import re, sys
output = sys.stdin.read()
needed = set(re.findall(r"\(NEEDED\).*?\[([^]]+)\]", output))
allowed = {"libc.so", "libm.so", "libdl.so", "liblog.so", "libandroid.so"}
if "libc.so" not in needed or needed - allowed:
    sys.exit("Unexpected Android dependencies: " + ", ".join(sorted(needed)))
'
python3 scripts/package.py --arch android-arm64 --binary "$binary"

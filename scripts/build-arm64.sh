#!/usr/bin/env bash
# Build a real YaJarvis Linux package (ARM64 default; ARMv7 optional).
set -euo pipefail

cd "$(dirname "$0")/.."
arch="${1:-arm64}"
case "$arch" in
  arm64) target=aarch64-unknown-linux-musl ;;
  armv7) target=armv7-unknown-linux-musleabihf ;;
  *) printf 'Usage: %s [arm64|armv7]\n' "$0" >&2; exit 2 ;;
esac

# The Homebrew rustup and Zig 0.15 formulas are keg-only.
if [[ "$(uname -s)" == Darwin ]] && command -v brew >/dev/null 2>&1; then
  for formula in rustup zig@0.15; do
    prefix="$(brew --prefix "$formula" 2>/dev/null || true)"
    if [[ -n "$prefix" && -d "$prefix/bin" ]]; then
      export PATH="$prefix/bin:$PATH"
    fi
  done
fi
# Prefer the already tested local Rust toolchain on this Mac, if present.
installed="$HOME/.rustup/toolchains/stable-aarch64-apple-darwin/bin"
if [[ -x "$installed/cargo" && -x "$installed/rustc" ]]; then
  export PATH="$installed:$PATH"
fi
export PATH="$PATH:$HOME/.cargo/bin"

for tool in cargo rustc zig cargo-zigbuild python3; do
  if ! command -v "$tool" >/dev/null 2>&1; then
    printf 'Missing %s. Install build prerequisites; see README.md.\n' "$tool" >&2
    exit 1
  fi
done
if [[ ! -f Cargo.lock ]]; then
  printf 'Missing checked dependency lockfile Cargo.lock.\n' >&2
  exit 1
fi
libdir="$(rustc --print target-libdir --target "$target")"
if [[ ! -d "$libdir" ]] || ! compgen -G "$libdir/libstd-*.rlib" >/dev/null; then
  printf 'Rust standard library for %s is missing. Run rustup target add %s.\n' "$target" "$target" >&2
  exit 1
fi
# Keep cross-compiler caches in the workspace; no system cache write is needed.
cache_root="$(pwd)/target/build-cache"
export CARGO_ZIGBUILD_CACHE_DIR="${CARGO_ZIGBUILD_CACHE_DIR:-$cache_root}"
export ZIG_GLOBAL_CACHE_DIR="${ZIG_GLOBAL_CACHE_DIR:-$cache_root/zig-global}"
export ZIG_LOCAL_CACHE_DIR="${ZIG_LOCAL_CACHE_DIR:-$cache_root/zig-local}"
mkdir -p "$CARGO_ZIGBUILD_CACHE_DIR" "$ZIG_GLOBAL_CACHE_DIR" "$ZIG_LOCAL_CACHE_DIR"

printf 'Rust: %s\nZig: %s\n' "$(rustc --version)" "$(zig version)"
version="$(python3 scripts/version.py check)"
if [[ "${RUN_LOCAL_TESTS:-0}" = 1 ]]; then
  python3 -m unittest discover -s tests -p 'test_*.py'
  cargo test --locked
fi
cargo zigbuild --locked --release --target "$target"
out="${PACKAGE_OUTPUT:-dist/$version/jarvis-plugin-$arch.zip}"
python3 scripts/package.py --arch "$arch" --binary "${CARGO_TARGET_DIR:-target}/$target/release/plugin" --output "$out"
python3 scripts/package.py --arch "$arch" --verify "$out"
printf 'Package: %s\n' "$out"

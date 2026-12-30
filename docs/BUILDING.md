# Building locally / Локальная сборка

GitHub Actions is the source of truth for public release verification. Local builds are for private experimentation; they do not push, tag or publish anything.

## Prerequisites

Rust 1.94.0, Zig 0.15.2, cargo-zigbuild 0.25.1, Python 3.11+. On macOS (Apple Silicon):

```sh
brew install rustup zig@0.15
export PATH="$(brew --prefix rustup)/bin:$(brew --prefix zig@0.15)/bin:$HOME/.cargo/bin:$PATH"
rustup toolchain install 1.94.0 --profile minimal --target aarch64-unknown-linux-musl --target armv7-unknown-linux-musleabihf
rustup override set 1.94.0
cargo install cargo-zigbuild --version 0.25.1 --locked
```

Install only the target you need for local development. Use cached dependencies offline if available and network is restricted.

## Phase 1 — private dev package

```sh
python3 scripts/version.py next-dev
# Add/update the matching CHANGELOG.md section and implement the changes.
bash scripts/build-dev.sh                 # ARM64 (default)
# Or: bash scripts/build-dev.sh armv7
```

The result is `dist/<version>/jarvis-plugin-<arch>.zip` with `SHA256SUMS`. The script validates the version, ELF architecture/static linkage and package contents. It does not run the full suite by default. To run it locally when debugging a specific problem:

```sh
RUN_LOCAL_TESTS=1 bash scripts/build-dev.sh arm64
```

For explicit local builds, use `bash scripts/build-arm64.sh arm64` and/or `bash scripts/build-arm64.sh armv7`. Public release packages must come from CI, not from local `dist/`.

### Experimental Android ARM64

Station 1 needs an Android API 23 (bionic) build. This target requires the Android port of the YaJarvis core ([#138](https://github.com/newfpv/YaJarvis/pull/138)). CI pins NDK r27d (27.3.13750724). To build locally with NDK r25 or later installed:

```sh
rustup target add aarch64-linux-android
ANDROID_NDK_HOME=/path/to/ndk sh scripts/android.sh
```

The script builds from the current source, verifies linkage, and creates the versioned Android ZIP and checksum using the common packager. It requires no previously downloaded Linux ZIP. After all three packages exist, use `python3 scripts/package.py --verify-release "dist/$(python3 scripts/version.py check)"` to validate the release set.

## Phases 2 and 3

See [development and release policy](../CONTRIBUTING.md). Use `scripts/release.sh` to dispatch once; GitHub builds both Linux musl targets and the Android API 23 target, runs native Rust and Python tests, executes the two Linux packaged binaries with QEMU and verifies all three archives. Android linkage is checked at build time; QEMU does not provide the Android runtime for testing that package. A successful run publishes automatically. No polling and no local cross-build before dispatch.

The [test status](TESTING.md) separates emulation, real hardware, and untested configurations.

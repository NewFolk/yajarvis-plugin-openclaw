#!/usr/bin/env python3
"""Package a REAL, statically linked Linux AArch64 plugin, not source/Mach-O."""
import argparse
import hashlib
import json
from pathlib import Path
import struct
import zipfile
from version import current_version

ROOT = Path(__file__).resolve().parents[1]
MAX_UNPACKED = 48 * 1024 * 1024
MAX_ZIP = 24 * 1024 * 1024


def verify_elf(data: bytes):
    if len(data) < 64 or data[:6] != b"\x7fELF\x02\x01":
        raise ValueError("Expected little-endian ELF64, not a Mach-O/source archive")
    e_type, machine = struct.unpack_from("<HH", data, 16)
    if machine != 183 or e_type not in (2, 3):
        raise ValueError("Expected executable AArch64 ELF")
    phoff = struct.unpack_from("<Q", data, 32)[0]
    entsize, count = struct.unpack_from("<HH", data, 54)
    if not count or entsize < 56 or phoff + entsize * count > len(data):
        raise ValueError("Invalid ELF program header table")
    for i in range(count):
        off = phoff + i * entsize
        p_type = struct.unpack_from("<I", data, off)[0]
        if p_type == 3:
            raise ValueError("PT_INTERP present: requires a dynamic loader")
        if p_type == 2:
            file_off, _, _, size = struct.unpack_from("<QQQQ", data, off + 8)
            if file_off + size > len(data) or size % 16:
                raise ValueError("Invalid ELF dynamic section")
            for j in range(file_off, file_off + size, 16):
                tag = struct.unpack_from("<q", data, j)[0]
                if tag == 1:
                    raise ValueError("DT_NEEDED found: not self-contained")


def verify_binary(data: bytes, version: str):
    verify_elf(data)
    # Closing delimiter prevents a stable version from matching the prefix
    # of a prerelease marker (or dev.1 from matching dev.10).
    if f"YaJarvisOpenClaw/{version}|".encode() not in data:
        raise ValueError("ELF build version does not match manifest; rebuild from current sources")


def verify_package(path: Path, manifest: bytes, version: str):
    if path.stat().st_size > MAX_ZIP:
        raise ValueError("ZIP exceeds YaJarvis 24 MiB limit")
    with zipfile.ZipFile(path) as z:
        if z.namelist() != ["plugin.json", "plugin"]:
            raise ValueError("ZIP must contain exactly plugin.json and plugin")
        if sum(info.file_size for info in z.infolist()) > MAX_UNPACKED:
            raise ValueError("Unpacked package too large")
        if z.testzip() or z.read("plugin.json") != manifest:
            raise ValueError("Invalid ZIP or manifest differs from repository")
        if not (z.getinfo("plugin").external_attr >> 16) & 0o100:
            raise ValueError("Plugin binary is not executable")
        verify_binary(z.read("plugin"), version)


def main():
    parser = argparse.ArgumentParser()
    action = parser.add_mutually_exclusive_group(required=True)
    action.add_argument("--binary", type=Path)
    action.add_argument("--verify", type=Path)
    parser.add_argument("--output", type=Path)
    args = parser.parse_args()
    version = current_version(ROOT)
    manifest = (ROOT / "plugin.json").read_bytes()
    m = json.loads(manifest)
    if (m["kind"], m["api"], m["arch"], m["main"]) != ("rust", 2, "arm64", "plugin"):
        raise ValueError("Unexpected manifest fields")
    if args.verify:
        if args.output:
            parser.error("--output only applies to --binary")
        verify_package(args.verify, manifest, version)
        expected = f"{hashlib.sha256(args.verify.read_bytes()).hexdigest()}  {args.verify.name}\n"
        if args.verify.with_name("SHA256SUMS").read_text() != expected:
            raise ValueError("SHA256SUMS does not match the ZIP")
        print(f"Verified {args.verify} ({version})")
        return
    if len(manifest) > 256 * 1024 or not args.binary.is_file() or args.binary.is_symlink():
        raise ValueError("Invalid input manifest or binary")
    binary = args.binary.read_bytes()
    verify_binary(binary, version)
    if len(manifest) + len(binary) > MAX_UNPACKED:
        raise ValueError("Unpacked package too large")
    args.output = args.output or ROOT / "dist" / version / "jarvis-plugin-arm64.zip"
    args.output.parent.mkdir(parents=True, exist_ok=True)
    tmp = args.output.with_suffix(".tmp")
    try:
        with zipfile.ZipFile(tmp, "w", compression=zipfile.ZIP_DEFLATED, compresslevel=9) as z:
            for name, content, mode in [("plugin.json", manifest, 0o100644), ("plugin", binary, 0o100700)]:
                info = zipfile.ZipInfo(name)
                info.create_system = 3
                info.external_attr = mode << 16
                z.writestr(info, content, compress_type=zipfile.ZIP_DEFLATED, compresslevel=9)
        verify_package(tmp, manifest, version)
        tmp.replace(args.output)
    finally:
        tmp.unlink(missing_ok=True)
    sha = hashlib.sha256(args.output.read_bytes()).hexdigest()
    args.output.with_name("SHA256SUMS").write_text(f"{sha}  {args.output.name}\n")
    print(f"{sha}  {args.output}")

if __name__ == "__main__":
    main()

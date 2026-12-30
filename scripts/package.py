#!/usr/bin/env python3
"""Package and verify Linux and Android YaJarvis plugins."""
import argparse
import hashlib
import json
from pathlib import Path
import re
import struct
import zipfile
from version import current_version

ROOT = Path(__file__).resolve().parents[1]
MAX_UNPACKED = 48 * 1024 * 1024
MAX_ZIP = 24 * 1024 * 1024
LINUX_ARCHES = ("arm64", "armv7")
ARCHES = (*LINUX_ARCHES, "android-arm64")


def asset_name(arch):
    if arch not in ARCHES:
        raise ValueError(f"Unsupported architecture: {arch}")
    return f"jarvis-plugin-{arch}.zip"


def manifest_for(root, arch):
    asset_name(arch)
    raw = (root / "plugin.json").read_bytes()
    m = json.loads(raw)
    if (m["kind"], m["api"], m["arch"], m["main"]) != ("rust", 2, "arm64", "plugin"):
        raise ValueError("Unexpected canonical manifest fields")
    if arch == "arm64":
        return raw  # preserve canonical manifest byte-for-byte
    m["arch"] = arch
    return (json.dumps(m, ensure_ascii=False, indent=2) + "\n").encode()


def verify_elf(data: bytes, arch="arm64"):
    asset_name(arch)
    android = arch == "android-arm64"
    is64 = arch != "armv7"
    elf_class, header_size, machine = (2, 64, 183) if is64 else (1, 52, 40)
    if len(data) < header_size or data[:6] != b"\x7fELF" + bytes((elf_class, 1)):
        raise ValueError(f"Expected little-endian ELF{64 if is64 else 32} ({arch})")
    e_type, e_machine = struct.unpack_from("<HH", data, 16)
    if e_machine != machine or e_type not in (2, 3):
        raise ValueError(f"Expected executable {arch} ELF")
    if android and e_type != 3:
        raise ValueError("Android requires a PIE executable")
    if not is64:
        flags = struct.unpack_from("<I", data, 36)[0]
        # ARM EABI5 with hard-float calling convention (musleabihf).
        if flags & 0xFF000000 != 0x05000000 or flags & 0x600 != 0x400:
            raise ValueError("Expected ARM EABI5 hard-float executable")
    phoff = struct.unpack_from("<Q" if is64 else "<I", data, 32 if is64 else 28)[0]
    entsize, count = struct.unpack_from("<HH", data, 54 if is64 else 42)
    if not count or entsize < (56 if is64 else 32) or phoff < header_size or phoff + entsize * count > len(data):
        raise ValueError("Invalid ELF program header table")
    interpreter = None
    needed = 0
    for i in range(count):
        off = phoff + i * entsize
        p_type = struct.unpack_from("<I", data, off)[0]
        if p_type == 3:
            if not android:
                raise ValueError("PT_INTERP present: requires a dynamic loader")
            file_off = struct.unpack_from("<Q", data, off + 8)[0]
            size = struct.unpack_from("<Q", data, off + 32)[0]
            if interpreter is not None or file_off + size > len(data):
                raise ValueError("Invalid Android ELF interpreter")
            interpreter = data[file_off:file_off + size]
        if p_type == 2:
            fmt = "<Q" if is64 else "<I"
            file_off = struct.unpack_from(fmt, data, off + (8 if is64 else 4))[0]
            size = struct.unpack_from(fmt, data, off + (32 if is64 else 16))[0]
            entry_size = 16 if is64 else 8
            if file_off + size > len(data) or size % entry_size:
                raise ValueError("Invalid ELF dynamic section")
            for j in range(file_off, file_off + size, entry_size):
                tag = struct.unpack_from("<q" if is64 else "<i", data, j)[0]
                if tag == 1:
                    if not android:
                        raise ValueError("DT_NEEDED found: not self-contained")
                    needed += 1
                if android and tag in (15, 29):  # DT_RPATH, DT_RUNPATH
                    raise ValueError("Unexpected Android library search path")
    if android and (interpreter != b"/system/bin/linker64\0" or not needed):
        raise ValueError("Expected Android bionic executable with /system/bin/linker64")


def verify_binary(data: bytes, version: str, arch="arm64"):
    verify_elf(data, arch)
    if f"YaJarvisOpenClaw/{version}|".encode() not in data:
        raise ValueError("ELF build version does not match manifest; rebuild from current sources")


def verify_package(path: Path, manifest: bytes, version: str, arch="arm64"):
    if path.stat().st_size > MAX_ZIP:
        raise ValueError("ZIP exceeds YaJarvis 24 MiB limit")
    with zipfile.ZipFile(path) as z:
        if z.namelist() != ["plugin.json", "plugin"]:
            raise ValueError("ZIP must contain exactly plugin.json and plugin")
        if sum(info.file_size for info in z.infolist()) > MAX_UNPACKED:
            raise ValueError("Unpacked package too large")
        if z.testzip() or z.read("plugin.json") != manifest:
            raise ValueError("Invalid ZIP or manifest differs from expected architecture/metadata")
        if not (z.getinfo("plugin").external_attr >> 16) & 0o100:
            raise ValueError("Plugin binary is not executable")
        verify_binary(z.read("plugin"), version, arch)


def sha256(path):
    return hashlib.sha256(path.read_bytes()).hexdigest()


def read_checksums(path):
    entries = {}
    for line in path.read_text().splitlines():
        match = re.fullmatch(r"([a-f0-9]{64})  ([A-Za-z0-9_.-]+\.zip)", line)
        if not match or match[2] in entries:
            raise ValueError("Invalid or duplicate SHA256SUMS entry")
        entries[match[2]] = match[1]
    return entries


def update_checksum(path):
    checksums = path.with_name("SHA256SUMS")
    entries = read_checksums(checksums) if checksums.exists() else {}
    entries[path.name] = sha256(path)
    tmp = checksums.with_suffix(".tmp")
    tmp.write_text("".join(f"{h}  {n}\n" for n, h in sorted(entries.items())))
    tmp.replace(checksums)


def verify_checksum(path):
    if read_checksums(path.with_name("SHA256SUMS")).get(path.name) != sha256(path):
        raise ValueError("SHA256SUMS does not match the ZIP")


def verify_release(directory, root=ROOT):
    version = current_version(root)
    expected = {asset_name(arch) for arch in ARCHES}
    if set(read_checksums(directory / "SHA256SUMS")) != expected:
        raise ValueError("Release checksums must contain exactly the supported architecture ZIPs")
    for arch in ARCHES:
        path = directory / asset_name(arch)
        verify_package(path, manifest_for(root, arch), version, arch)
        verify_checksum(path)
    print(f"Verified all {len(ARCHES)} release ZIPs ({version})")


def main():
    parser = argparse.ArgumentParser()
    action = parser.add_mutually_exclusive_group(required=True)
    action.add_argument("--binary", type=Path)
    action.add_argument("--verify", type=Path)
    action.add_argument("--verify-release", type=Path)
    parser.add_argument("--arch", choices=ARCHES, default="arm64")
    parser.add_argument("--output", type=Path)
    args = parser.parse_args()
    version = current_version(ROOT)
    if args.verify_release:
        if args.output:
            parser.error("--output only applies to --binary")
        verify_release(args.verify_release)
        return
    manifest = manifest_for(ROOT, args.arch)
    if args.verify:
        if args.output:
            parser.error("--output only applies to --binary")
        verify_package(args.verify, manifest, version, args.arch)
        verify_checksum(args.verify)
        print(f"Verified {args.verify} ({version}, {args.arch})")
        return
    if len(manifest) > 256 * 1024 or not args.binary.is_file() or args.binary.is_symlink():
        raise ValueError("Invalid input manifest or binary")
    binary = args.binary.read_bytes()
    verify_binary(binary, version, args.arch)
    if len(manifest) + len(binary) > MAX_UNPACKED:
        raise ValueError("Unpacked package too large")
    args.output = args.output or ROOT / "dist" / version / asset_name(args.arch)
    if not re.fullmatch(r"[A-Za-z0-9_.-]+\.zip", args.output.name):
        raise ValueError("Invalid ZIP filename")
    args.output.parent.mkdir(parents=True, exist_ok=True)
    tmp = args.output.with_suffix(".tmp")
    try:
        with zipfile.ZipFile(tmp, "w", compression=zipfile.ZIP_DEFLATED, compresslevel=9) as z:
            for name, content, mode in [("plugin.json", manifest, 0o100644), ("plugin", binary, 0o100700)]:
                info = zipfile.ZipInfo(name)
                info.create_system = 3
                info.external_attr = mode << 16
                z.writestr(info, content, compress_type=zipfile.ZIP_DEFLATED, compresslevel=9)
        verify_package(tmp, manifest, version, args.arch)
        tmp.replace(args.output)
    finally:
        tmp.unlink(missing_ok=True)
    update_checksum(args.output)
    print(f"{sha256(args.output)}  {args.output}")

if __name__ == "__main__":
    main()

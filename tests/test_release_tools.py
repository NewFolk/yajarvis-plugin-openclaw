import contextlib
import io
import json
from pathlib import Path
import shutil
import struct
import sys
import tempfile
import unittest
from unittest.mock import patch
import zipfile

ROOT = Path(__file__).resolve().parents[1]
sys.path.insert(0, str(ROOT / "scripts"))
import version
import package
import release_policy


class VersionTests(unittest.TestCase):
    def test_version_consistency_and_exact_notes(self):
        v = version.current_version(ROOT)
        self.assertTrue(version.release_notes(v, (ROOT / "CHANGELOG.md").read_text()))
        with self.assertRaises(ValueError):
            version.release_notes("9.8.7", "## 9.8.7-dev.1 — Beta\nfoo\n")
        self.assertEqual(version.release_notes("9.8.7", "## 9.8.7 — Stable\nfoo\n## 9.8.7-dev.1 — Beta\nbar\n"), "foo\n")

    def test_invalid_versions(self):
        for bad in ("0.2.3-dev", "0.2.3-dev.0", "v0.2.3", "0.02.3", "0.2.3\n", "0.2.3;exit"):
            with self.subTest(bad=bad), self.assertRaises(ValueError):
                version.validate_version(bad)

    def test_next_dev_version(self):
        self.assertEqual(version.next_development("0.2.2"), "0.2.3-dev.1")
        self.assertEqual(version.next_development("0.2.3-dev.1"), "0.2.3-dev.2")
        self.assertEqual(version.next_development("0.2.3-rc.1", "## 0.2.3-dev.3 — Dev\n"), "0.2.3-dev.4")
        self.assertEqual(version.next_rc("0.2.3-dev.4", "## 0.2.3-rc.1 — RC\n"), "0.2.3-rc.2")
        self.assertEqual(version.next_rc("0.2.3-dev.1"), "0.2.3-rc.1")
        self.assertEqual(version.stable_version("0.2.3-rc.2"), "0.2.3")
        with self.assertRaises(ValueError):
            version.stable_version("0.2.3-dev.1")
        with self.assertRaises(ValueError):
            version.next_rc("0.2.3")

    def test_release_phase_gates(self):
        release_policy.check_phase("0.2.5-dev.1", "verify")
        release_policy.check_phase("0.2.5-rc.1", "rc")
        release_policy.check_phase("0.2.5", "stable", "v0.2.5-rc.1")
        for ver, phase, approved in [("0.2.5-dev.1", "rc", ""), ("0.2.5-beta.1", "rc", ""), ("0.2.5", "rc", ""), ("0.2.5", "stable", ""), ("0.2.5", "stable", "v0.2.5-dev.1"), ("0.2.5", "stable", "v0.2.4-rc.1")]:
            with self.subTest(ver=ver, phase=phase, approved=approved), self.assertRaises(ValueError):
                release_policy.check_phase(ver, phase, approved)

    def candidate_files(self):
        names = ("Cargo.toml", "plugin.json", "Cargo.lock")
        with tempfile.TemporaryDirectory() as d:
            root = Path(d)
            for name in names:
                shutil.copyfile(ROOT / name, root / name)
            version.set_version(root, "1.2.3-rc.1")
            return [(root / name).read_text() for name in names]

    def test_candidate_uses_the_tag_commit_for_all_files(self):
        commit = "a" * 40
        with patch.object(release_policy, "git", side_effect=[commit + "\n", *self.candidate_files()]) as git:
            self.assertEqual(release_policy.approved_commit("v1.2.3-rc.1"), commit)
            self.assertEqual([call.args for call in git.call_args_list], [
                ("rev-parse", "--verify", "refs/tags/v1.2.3-rc.1^{commit}"),
                ("show", f"{commit}:Cargo.toml"), ("show", f"{commit}:plugin.json"),
                ("show", f"{commit}:Cargo.lock"),
            ])

    def test_candidate_rejects_relabelled_tag(self):
        with patch.object(release_policy, "git", side_effect=["a" * 40, *self.candidate_files()]):
            with self.assertRaisesRegex(ValueError, "tag does not match"):
                release_policy.approved_commit("v1.2.3-rc.2")

    def test_candidate_rejects_inconsistent_metadata(self):
        files = self.candidate_files()
        for index in range(len(files)):
            changed = files.copy()
            changed[index] = changed[index].replace("1.2.3-rc.1", "1.2.3-rc.2")
            with self.subTest(index=index), patch.object(release_policy, "git", side_effect=["a" * 40, *changed]):
                with self.assertRaisesRegex(ValueError, "Version mismatch"):
                    release_policy.approved_commit("v1.2.3-rc.1")

    def test_promotion_metadata_only_version(self):
        for path in ("Cargo.toml", "Cargo.lock", "plugin.json"):
            raw = (ROOT / path).read_text()
            normalized = release_policy.normalize_version(path, raw)
            with tempfile.TemporaryDirectory() as d:
                root = Path(d)
                for name in ("Cargo.toml", "Cargo.lock", "plugin.json"):
                    shutil.copyfile(ROOT / name, root / name)
                version.set_version(root, "9.8.7-rc.1")
                self.assertEqual(normalized, release_policy.normalize_version(path, (root / path).read_text()))

    def test_promotion_rejects_changed_code_or_dependencies(self):
        tag = "v0.2.5-rc.1"
        with patch.object(release_policy, "git", return_value="src/main.rs\n"):
            with self.assertRaisesRegex(ValueError, "Build input changed"):
                release_policy.verify_promotion(tag)
        with patch.object(release_policy, "git", return_value="scripts/package.py\n"):
            with self.assertRaisesRegex(ValueError, "Build input changed"):
                release_policy.verify_promotion(tag)
        with patch.object(release_policy, "git", return_value="docs/TESTING.md\nCHANGELOG.md\n"):
            release_policy.verify_promotion(tag)
        with patch.object(release_policy, "git", side_effect=["plugin.json\n", '{"version":"0.2.5-rc.1","arch":"arm64"}', '{"version":"0.2.5","arch":"armv7"}']):
            with self.assertRaisesRegex(ValueError, "Build metadata changed"):
                release_policy.verify_promotion(tag)
        with patch.object(release_policy, "git", side_effect=["plugin.json\n", '{"version":"0.2.5-rc.1","arch":"arm64"}', '{"version":"0.2.5","arch":"arm64"}']):
            release_policy.verify_promotion(tag)

    def test_bump_preserves_lock_dependencies_and_rejects_mismatch(self):
        with tempfile.TemporaryDirectory() as d:
            root = Path(d)
            for name in ("Cargo.toml", "Cargo.lock", "plugin.json"):
                shutil.copyfile(ROOT / name, root / name)
            old = version.current_version(root)
            old_lock = (root / "Cargo.lock").read_text()
            self.assertEqual(version.set_version(root, "9.8.7-rc.2"), "9.8.7-rc.2")
            self.assertEqual((root / "Cargo.lock").read_text(), old_lock.replace(
                f'name = "{version.NAME}"\nversion = "{old}"',
                f'name = "{version.NAME}"\nversion = "9.8.7-rc.2"'))
            manifest = json.loads((root / "plugin.json").read_text())
            manifest["version"] = "9.8.7"
            (root / "plugin.json").write_text(json.dumps(manifest))
            with self.assertRaises(ValueError):
                version.current_version(root)


def fake_elf(v, machine=None, p_type=1, arch="arm64", arm_flags=0x05000400, needed=False):
    """Minimal header fixture for verifier tests only; never distributed."""
    is64 = arch == "arm64"
    header, phsize, dynsize = (64, 56, 16) if is64 else (52, 32, 8)
    data = bytearray(header + phsize + (dynsize if p_type == 2 else 0))
    data[:6] = b"\x7fELF" + bytes((2 if is64 else 1, 1))
    struct.pack_into("<HH", data, 16, 2, machine if machine is not None else (183 if is64 else 40))
    struct.pack_into("<Q" if is64 else "<I", data, 32 if is64 else 28, header)
    struct.pack_into("<HH", data, 54 if is64 else 42, phsize, 1)
    if not is64:
        struct.pack_into("<I", data, 36, arm_flags)
    struct.pack_into("<I", data, header, p_type)
    if p_type == 2:
        fmt = "<Q" if is64 else "<I"
        struct.pack_into(fmt, data, header + (8 if is64 else 4), header + phsize)
        struct.pack_into(fmt, data, header + (32 if is64 else 16), dynsize)
        struct.pack_into("<q" if is64 else "<i", data, header + phsize, int(needed))
    return bytes(data) + f"YaJarvisOpenClaw/{v}|".encode()


def fake_android(v, interpreter=b"/system/bin/linker64\0", e_type=3, needed=True, rpath=False):
    """Minimal test fixture for Android PIE and dynamic program headers."""
    header, phsize = 64, 56
    interp_offset = header + 2 * phsize
    dynamic_offset = interp_offset + len(interpreter)
    entries = [(1, 0)] if needed else []
    if rpath:
        entries.append((29, 0))
    entries.append((0, 0))
    dynamic = b"".join(struct.pack("<qQ", tag, val) for tag, val in entries)
    data = bytearray(interp_offset)
    data[:6] = b"\x7fELF\x02\x01"
    struct.pack_into("<HH", data, 16, e_type, 183)
    struct.pack_into("<Q", data, 32, header)
    struct.pack_into("<HH", data, 54, phsize, 2)
    for off, p_type, file_offset, size in (
        (header, 3, interp_offset, len(interpreter)),
        (header + phsize, 2, dynamic_offset, len(dynamic)),
    ):
        struct.pack_into("<I", data, off, p_type)
        struct.pack_into("<Q", data, off + 8, file_offset)
        struct.pack_into("<Q", data, off + 32, size)
    return bytes(data) + interpreter + dynamic + f"YaJarvisOpenClaw/{v}|".encode()


class PackagerTests(unittest.TestCase):
    def test_rejects_wrong_arch_dynamic_loader_and_stale_version(self):
        package.verify_binary(fake_elf("1.2.3"), "1.2.3")
        for invalid in (b"Mach-O", fake_elf("1.2.3", machine=62), fake_elf("1.2.3", p_type=3), fake_elf("1.2.2")):
            with self.subTest(invalid=invalid[:8]), self.assertRaises(ValueError):
                package.verify_binary(invalid, "1.2.3")
        with self.assertRaises(ValueError):
            package.verify_binary(fake_elf("1.2.3-dev.1"), "1.2.3")
        with self.assertRaises(ValueError):
            package.verify_binary(fake_elf("1.2.3-dev.10"), "1.2.3-dev.1")

    def test_architecture_and_arm_hard_float(self):
        for arch in package.LINUX_ARCHES:
            with self.subTest(arch=arch):
                package.verify_binary(fake_elf("1.2.3", arch=arch), "1.2.3", arch)
                package.verify_binary(fake_elf("1.2.3", arch=arch, p_type=2), "1.2.3", arch)
                with self.assertRaises(ValueError):
                    package.verify_binary(fake_elf("1.2.3", arch=arch, p_type=2, needed=True), "1.2.3", arch)
                with self.assertRaises(ValueError):
                    package.verify_binary(fake_elf("1.2.3", arch=arch, p_type=3), "1.2.3", arch)
                other = "armv7" if arch == "arm64" else "arm64"
                with self.assertRaises(ValueError):
                    package.verify_binary(fake_elf("1.2.3", arch=arch), "1.2.3", other)
        for flags in (0x05000200, 0x05000000, 0x04000400):
            with self.assertRaises(ValueError):
                package.verify_binary(fake_elf("1.2.3", arch="armv7", arm_flags=flags), "1.2.3", "armv7")

    def test_android_requires_pie_bionic_linker_and_dynamic_dependencies(self):
        package.verify_binary(fake_android("1.2.3"), "1.2.3", "android-arm64")
        for invalid in (
            fake_elf("1.2.3"),
            fake_android("1.2.3", interpreter=b"/lib/ld-linux-aarch64.so.1\0"),
            fake_android("1.2.3", e_type=2),
            fake_android("1.2.3", needed=False),
            fake_android("1.2.3", rpath=True),
            fake_android("1.2.2"),
        ):
            with self.assertRaises(ValueError):
                package.verify_binary(invalid, "1.2.3", "android-arm64")
        with self.assertRaises(ValueError):
            package.verify_binary(fake_android("1.2.3"), "1.2.3", "arm64")

    def test_manifests_differ_only_in_arch(self):
        m64 = json.loads(package.manifest_for(ROOT, "arm64"))
        m7 = json.loads(package.manifest_for(ROOT, "armv7"))
        self.assertEqual(m64["arch"], "arm64")
        self.assertEqual(m7["arch"], "armv7")
        self.assertEqual(m7, dict(m64, arch="armv7"))
        android = json.loads(package.manifest_for(ROOT, "android-arm64"))
        self.assertEqual(android, dict(m64, arch="android-arm64"))

    def test_release_requires_all_verified_assets_and_checksums(self):
        with tempfile.TemporaryDirectory() as d:
            directory = Path(d)
            v = version.current_version(ROOT)
            for arch in package.ARCHES:
                path = directory / package.asset_name(arch)
                with zipfile.ZipFile(path, "w") as z:
                    z.writestr("plugin.json", package.manifest_for(ROOT, arch))
                    info = zipfile.ZipInfo("plugin")
                    info.create_system = 3
                    info.external_attr = 0o100700 << 16
                    z.writestr(info, fake_android(v) if arch == "android-arm64" else fake_elf(v, arch=arch))
                package.update_checksum(path)
                if arch != package.ARCHES[-1]:
                    with self.assertRaises(ValueError):
                        package.verify_release(directory)
            with contextlib.redirect_stdout(io.StringIO()):
                package.verify_release(directory)
            sums = directory / "SHA256SUMS"
            saved = sums.read_text()
            self.assertEqual(len(saved.splitlines()), len(package.ARCHES))
            sums.write_text(saved + saved)
            with self.assertRaises(ValueError):
                package.verify_release(directory)
            sums.write_text(saved)
            armv7 = directory / package.asset_name("armv7")
            armv7.write_bytes((directory / package.asset_name("arm64")).read_bytes())
            package.update_checksum(armv7)
            with self.assertRaises(ValueError):
                package.verify_release(directory)

    def test_package_rejects_extra_files_and_manifest_mismatch(self):
        with tempfile.TemporaryDirectory() as d:
            path = Path(d) / "test.zip"
            def make(extra=False):
                with zipfile.ZipFile(path, "w") as z:
                    z.writestr("plugin.json", b"{}")
                    info = zipfile.ZipInfo("plugin")
                    info.create_system = 3
                    info.external_attr = 0o100700 << 16
                    z.writestr(info, fake_elf("1.2.3"))
                    if extra:
                        z.writestr("jobs.json", "private")
            make()
            package.verify_package(path, b"{}", "1.2.3")
            with self.assertRaises(ValueError):
                package.verify_package(path, b"other", "1.2.3")
            make(extra=True)
            with self.assertRaises(ValueError):
                package.verify_package(path, b"{}", "1.2.3")


if __name__ == "__main__":
    unittest.main()

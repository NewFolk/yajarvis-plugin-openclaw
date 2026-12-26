import json
from pathlib import Path
import shutil
import struct
import sys
import tempfile
import unittest
import zipfile

ROOT = Path(__file__).resolve().parents[1]
sys.path.insert(0, str(ROOT / "scripts"))
import version
import package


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
        with self.assertRaises(ValueError):
            version.next_development("0.2.3-rc.1")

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


def fake_elf(v, machine=183, p_type=1):
    """Minimal header fixture for verifier tests only; never distributed."""
    data = bytearray(120)
    data[:6] = b"\x7fELF\x02\x01"
    struct.pack_into("<HH", data, 16, 2, machine)
    struct.pack_into("<Q", data, 32, 64)
    struct.pack_into("<HH", data, 54, 56, 1)
    struct.pack_into("<I", data, 64, p_type)
    return bytes(data) + f"YaJarvisOpenClaw/{v}|".encode()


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

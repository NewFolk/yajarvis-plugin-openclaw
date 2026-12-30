"""Exercise the real release script offline with an isolated executable PATH."""
from pathlib import Path
import shutil
import subprocess
import sys
import tempfile
import unittest

ROOT = Path(__file__).resolve().parents[1]
sys.path.insert(0, str(ROOT / "scripts"))
import version


class DispatchTests(unittest.TestCase):
    def simulate(self, package="1.2.3-rc.1", scenario=""):
        with tempfile.TemporaryDirectory() as d:
            root = Path(d)
            for name in ("Cargo.toml", "plugin.json", "Cargo.lock"):
                shutil.copyfile(ROOT / name, root / name)
            version.set_version(root, package)
            (root / "CHANGELOG.md").write_text(f"## {package} — Test\nLocal fixture\n")
            scripts = root / "scripts"
            scripts.mkdir()
            for name in ("version.py", "release_policy.py", "release.sh"):
                shutil.copyfile(ROOT / "scripts" / name, scripts / name)
            # Only these four commands are available. No inherited Git config,
            # credentials, repository, network client or real GitHub CLI.
            (root / "python3").symlink_to(sys.executable)
            (root / "dirname").symlink_to(shutil.which("dirname"))
            (root / "gh").write_text('#!/bin/sh\necho "gh $*" >> calls\n')
            (root / "git").write_text("""#!/bin/sh
echo "git $*" >> calls
case "$*" in
  "remote get-url origin") echo https://github.com/NewFolk/yajarvis-plugin-openclaw ;;
  "branch --show-current") echo main ;;
  "rev-parse --verify HEAD")
    if [ "$SCENARIO" = moved ] && [ -f fetched ]; then echo bbb; else echo "$COMMIT"; fi ;;
  "status --porcelain") if [ "$SCENARIO" = dirty ]; then echo ' M plugin.json'; fi ;;
  *" fetch origin main --tags") : > fetched ;;
  "rev-parse --verify --quiet refs/tags/"*) [ "$SCENARIO" = tagged ] ;;
  *" push origin "*) [ "$SCENARIO" != failed ] ;;
  *) exit 99 ;;
esac
""")
            for name in ("git", "gh"):
                (root / name).chmod(0o700)
            result = subprocess.run(["/bin/bash", "scripts/release.sh", "rc"], cwd=root,
                                    env={"PATH": d, "SCENARIO": scenario, "COMMIT": "a" * 40},
                                    capture_output=True, text=True, timeout=15)
            calls = root / "calls"
            return result, calls.read_text().splitlines() if calls.exists() else []

    def test_exactly_one_push_and_dispatch_of_the_same_commit(self):
        result, calls = self.simulate()
        self.assertEqual(result.returncode, 0, result.stderr)
        pushes = [s for s in calls if " push origin " in s]
        self.assertEqual(len(pushes), 1)
        self.assertTrue(pushes[0].endswith("a" * 40 + ":refs/heads/main"))
        self.assertEqual([s for s in calls if s.startswith("gh ")], [
            "gh workflow run ci.yml --repo NewFolk/yajarvis-plugin-openclaw --ref main "
            "-f phase=rc -f approved_rc= -f expected_version=1.2.3-rc.1 -f expected_commit=" + "a" * 40
        ])

    def test_no_dispatch_when_preflight_or_push_fails(self):
        for scenario in ("dirty", "tagged", "moved", "failed"):
            with self.subTest(scenario=scenario):
                result, calls = self.simulate(scenario=scenario)
                self.assertNotEqual(result.returncode, 0)
                self.assertFalse(any(s.startswith("gh ") for s in calls))
                self.assertEqual(any(" push origin " in s for s in calls), scenario == "failed")

    def test_dev_stops_before_touching_git(self):
        result, calls = self.simulate(package="1.2.3-dev.1")
        self.assertIn("Local versions cannot be published", result.stderr)
        self.assertEqual(calls, [])

#!/usr/bin/env python3
"""Regression: the frozen DSN loader contract and the real DSN file must agree.

`apps/server/platform_env.sh` is a frozen baseline, recorded in
`docs/release/RIP-1.0-PRODUCTION-GATE-STATUS.md` with the SHA-256
`24ccc8858c1173aa2ad8d24b30fcbf95191c6b33b706496c6337ca43d9268ea4`. Its
documented contract is that the DSN file "must contain only local environment
assignments", and its measured exit codes are frozen as 1/2/3/4:

| rc | meaning                          |
|----|----------------------------------|
| 0  | loaded                           |
| 1  | DSN file missing                 |
| 2  | file mode is not 600             |
| 3  | RP_PLATFORM_PG_DSN is not set    |
| 4  | file has an unsupported line     |

The loader must not be relaxed: the extra-line rejection is a reviewed safety
property, not an inconvenience. The real deployment file had drifted out of
that contract by carrying a redundant `RP_PLATFORM_PW=` line, which made
`apps/server/dev_up.sh` and `apps/server/rp_service.sh` unable to load the DSN
at all. The fix belongs in the data file, so these tests pin both halves:
loader behaviour stays frozen, and the checked-out DSN file satisfies it.
"""
import hashlib
import os
import subprocess
import tempfile
import unittest
from pathlib import Path

REPO = Path(__file__).resolve().parents[2]
LOADER = REPO / "apps" / "server" / "platform_env.sh"
FROZEN_SHA256 = "24ccc8858c1173aa2ad8d24b30fcbf95191c6b33b706496c6337ca43d9268ea4"

_PROBE = r"""
set -u
source "$1"
rip_load_platform_pg_env "$2"
echo "rc=$?"
printf 'dsn=%s\n' "${RP_PLATFORM_PG_DSN-}"
"""


def _run(dsn_file: Path, *, preset_dsn: str | None = None) -> dict[str, str]:
    env = {
        key: value
        for key, value in os.environ.items()
        if key not in {"RP_PLATFORM_PG_DSN", "RP_PLATFORM_PG_DSN_FILE", "RP_PLATFORM_PW"}
    }
    env["RP_PLATFORM_PG_DSN_FILE"] = str(dsn_file)
    if preset_dsn is not None:
        env["RP_PLATFORM_PG_DSN"] = preset_dsn
    completed = subprocess.run(
        ["bash", "-c", _PROBE, "_", str(LOADER), str(REPO)],
        capture_output=True,
        text=True,
        env=env,
        timeout=60,
        check=False,
    )
    assert completed.returncode == 0, completed.stderr
    fields: dict[str, str] = {"stderr": completed.stderr}
    for line in completed.stdout.splitlines():
        if "=" in line:
            key, _, value = line.partition("=")
            fields[key] = value
    assert "rc" in fields, completed.stdout + completed.stderr
    return fields


class FrozenLoaderTest(unittest.TestCase):
    def setUp(self) -> None:
        self._tmp = tempfile.TemporaryDirectory()
        self.addCleanup(self._tmp.cleanup)
        self.tmp = Path(self._tmp.name)

    def _write(self, body: str, *, mode: int = 0o600) -> Path:
        path = self.tmp / "dsn.env"
        path.write_text(body, encoding="utf-8")
        path.chmod(mode)
        return path

    def test_loader_file_is_the_frozen_baseline(self) -> None:
        """A future 'fix' to the loader must not silently relax the contract."""
        digest = hashlib.sha256(LOADER.read_bytes()).hexdigest()
        self.assertEqual(
            digest,
            FROZEN_SHA256,
            "apps/server/platform_env.sh differs from the frozen baseline; "
            "changing it requires re-freezing and re-signing the gate record",
        )

    def test_accepts_single_dsn_assignment(self) -> None:
        path = self._write("RP_PLATFORM_PG_DSN=postgres://u:p@127.0.0.1:55432/rip_platform\n")
        out = _run(path)
        self.assertEqual(out["rc"], "0", out["stderr"])
        self.assertEqual(out["dsn"], "postgres://u:p@127.0.0.1:55432/rip_platform")

    def test_accepts_comments_and_blank_lines(self) -> None:
        path = self._write("\n# local dev credentials\n\nRP_PLATFORM_PG_DSN=postgres://x/y\n")
        out = _run(path)
        self.assertEqual(out["rc"], "0", out["stderr"])
        self.assertEqual(out["dsn"], "postgres://x/y")

    def test_extra_line_is_rejected_with_frozen_exit_code(self) -> None:
        path = self._write(
            "RP_PLATFORM_PG_DSN=postgres://x/y\nRP_PLATFORM_PW=secret-value\n"
        )
        out = _run(path)
        self.assertEqual(out["rc"], "4", out["stderr"])
        self.assertIn("不受支持的配置行", out["stderr"])
        # The frozen loader does not export RP_PLATFORM_PG_DSN on failure, but a
        # partially-parsed value may remain in shell scope. The exit code is the
        # authority: every caller uses `if rip_load_platform_pg_env ...`, so a
        # non-zero rc always discards the value. Never treat the variable as a
        # success signal.
        self.assertNotIn("export", out["stderr"])

    def test_bare_text_is_rejected_with_frozen_exit_code(self) -> None:
        path = self._write("RP_PLATFORM_PG_DSN=postgres://x/y\nnot-an-assignment\n")
        out = _run(path)
        self.assertEqual(out["rc"], "4", out["stderr"])

    def test_non_600_permissions_rejected_with_frozen_exit_code(self) -> None:
        path = self._write("RP_PLATFORM_PG_DSN=postgres://x/y\n", mode=0o644)
        out = _run(path)
        self.assertEqual(out["rc"], "2", out["stderr"])
        self.assertIn("权限不是 600", out["stderr"])

    def test_missing_dsn_assignment_reports_frozen_exit_code(self) -> None:
        path = self._write("# nothing but a comment\n")
        out = _run(path)
        self.assertEqual(out["rc"], "3", out["stderr"])

    def test_missing_file_reports_frozen_exit_code(self) -> None:
        out = _run(self.tmp / "absent.env")
        self.assertEqual(out["rc"], "1", out["stderr"])

    def test_preset_dsn_short_circuits_everything(self) -> None:
        out = _run(self.tmp / "absent.env", preset_dsn="postgres://preset/db")
        self.assertEqual(out["rc"], "0", out["stderr"])
        self.assertEqual(out["dsn"], "postgres://preset/db")


class RealDeploymentDsnFileTest(unittest.TestCase):
    """The file the launchers actually read must satisfy the frozen contract."""

    def test_dev_dsn_file_loads_under_the_frozen_loader(self) -> None:
        dev_file = REPO / "rip-data" / "dev" / "rip-platform-dsn.env"
        if not dev_file.exists():
            self.skipTest("dev DSN file is not present in this checkout")
        mode = dev_file.stat().st_mode & 0o777
        if mode != 0o600:
            self.skipTest(f"dev DSN file mode is {mode:o}, not 600")
        out = _run(dev_file)
        self.assertEqual(
            out["rc"],
            "0",
            "the deployment DSN file must carry exactly one RP_PLATFORM_PG_DSN "
            "assignment; a redundant line breaks dev_up.sh and rp_service.sh: "
            + out["stderr"],
        )
        self.assertTrue(
            out["dsn"].startswith("postgres://"),
            f"dev DSN must be a libpq URL, got {out['dsn']!r}",
        )

    def test_dev_dsn_file_has_no_redundant_secret_lines(self) -> None:
        dev_file = REPO / "rip-data" / "dev" / "rip-platform-dsn.env"
        if not dev_file.exists():
            self.skipTest("dev DSN file is not present in this checkout")
        lines = [
            line
            for line in dev_file.read_text(encoding="utf-8").splitlines()
            if line.strip() and not line.lstrip().startswith("#")
        ]
        self.assertEqual(
            len(lines),
            1,
            "the DSN file is a frozen-format contract surface; extra assignments "
            f"are rejected by the loader. Found {len(lines)} line(s)",
        )
        self.assertTrue(lines[0].startswith("RP_PLATFORM_PG_DSN="))

    def test_launchers_can_read_the_dsn(self) -> None:
        """dev_up.sh and rp_service.sh both call the loader; prove it succeeds."""
        completed = subprocess.run(
            [
                "bash",
                "-c",
                'source "$1"; rip_load_platform_pg_env "$2"; echo "rc=$?"',
                "_",
                str(LOADER),
                str(REPO),
            ],
            capture_output=True,
            text=True,
            timeout=60,
            check=False,
            cwd=str(REPO),
            env={
                key: value
                for key, value in os.environ.items()
                if key not in {"RP_PLATFORM_PG_DSN", "RP_PLATFORM_PG_DSN_FILE"}
            },
        )
        self.assertEqual(completed.returncode, 0, completed.stderr)
        self.assertIn("rc=0", completed.stdout, completed.stdout + completed.stderr)


if __name__ == "__main__":
    unittest.main()

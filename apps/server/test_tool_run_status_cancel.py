from __future__ import annotations

import importlib.util
import os
import subprocess
import unittest
from pathlib import Path
from unittest.mock import patch

SERVER_DIR = Path(__file__).resolve().parent
SPEC = importlib.util.spec_from_file_location(
    "rp_server_tool_run_status_test", SERVER_DIR / "rp_server.py"
)
assert SPEC and SPEC.loader
rp_server = importlib.util.module_from_spec(SPEC)
SPEC.loader.exec_module(rp_server)


class ToolRunStatusCancelShapeTests(unittest.TestCase):
    """Shape and policy gates that must run before any child process exists."""

    def test_run_id_is_validated_before_the_store_is_touched(self) -> None:
        for bad in ["", "not-a-run", "rn-", "run-1234", "../rn-1", "rn-a b"]:
            with self.subTest(run_id=bad):
                with patch.object(rp_server, "_tool_run_store") as store:
                    with self.assertRaises(rp_server.ApiError) as caught:
                        rp_server.tool_run_status(bad)
                self.assertEqual(caught.exception.status, 400)
                self.assertEqual(caught.exception.code, "bad_run_id")
                store.assert_not_called()

    def test_cancel_validates_the_run_id_the_same_way(self) -> None:
        with patch.object(rp_server, "_tool_run_store") as store:
            with self.assertRaises(rp_server.ApiError) as caught:
                rp_server.tool_run_cancel("run-abc")
        self.assertEqual(caught.exception.code, "bad_run_id")
        store.assert_not_called()

    def test_unconfigured_store_is_503_not_a_silent_main_db_read(self) -> None:
        with patch.object(rp_server, "TOOL_RUN_DB_PATH", ""):
            with self.assertRaises(rp_server.ApiError) as caught:
                rp_server._tool_run_store()
        self.assertEqual(caught.exception.status, 503)
        self.assertEqual(caught.exception.code, "tool_run_store_unconfigured")

    def test_store_must_not_resolve_to_the_catalog_database(self) -> None:
        # The create path refuses this; a status read that allowed it would
        # report runs the create path is forbidden to write.
        with patch.object(rp_server, "TOOL_RUN_DB_PATH", rp_server.DB_PATH):
            with self.assertRaises(rp_server.ApiError) as caught:
                rp_server._tool_run_store()
        self.assertEqual(caught.exception.code, "tool_run_store_not_isolated")

    def test_missing_store_file_is_reported_not_created(self) -> None:
        missing = str(Path(rp_server.DB_PATH).parent / "definitely-absent-toolrun.db")
        with patch.object(rp_server, "TOOL_RUN_DB_PATH", missing):
            with self.assertRaises(rp_server.ApiError) as caught:
                rp_server._tool_run_store()
        self.assertEqual(caught.exception.code, "tool_run_store_missing")
        self.assertFalse(Path(missing).exists(), "status must never create the store")

    def test_status_budget_is_a_fixed_guard_not_the_tool_timeout(self) -> None:
        self.assertLess(
            rp_server.TOOL_RUN_STATUS_TIMEOUT_S,
            rp_server.TOOL_RUN_TIMEOUT_MAX_S,
            "a status read must not inherit the 180s tool execution budget",
        )


class ToolRunStatusCancelDelegationTests(unittest.TestCase):
    """The API must delegate, never re-implement the transition."""

    def _ok_proc(self, payload: str) -> subprocess.CompletedProcess:
        return subprocess.CompletedProcess(args=[], returncode=0, stdout=payload, stderr="")

    def test_status_forwards_to_rp_tool_status_over_the_mcp_channel(self) -> None:
        captured = {}

        def fake_run(args, **kwargs):
            captured["args"] = args
            captured["env"] = kwargs.get("env") or {}
            return self._ok_proc('{"ok": true, "run_id": "rn-abc", "status": "SUCCEEDED"}')

        with (
            patch.object(rp_server, "_tool_run_store", return_value=Path("/tmp/aux.db")),
            patch.object(rp_server.subprocess, "run", side_effect=fake_run),
        ):
            payload = rp_server.tool_run_status("rn-abc")

        args = captured["args"]
        self.assertEqual(args[1], "status")
        self.assertIn("--run", args)
        self.assertEqual(args[args.index("--run") + 1], "rn-abc")
        # Same governed channel as create: rp-tool hands off to rp-mcp.
        self.assertEqual(captured["env"]["RP_RUN_DB"], "/tmp/aux.db")
        self.assertIn("RP_MCP_BIN", captured["env"])
        self.assertEqual(payload["status"], "SUCCEEDED")
        self.assertEqual(payload["execution_policy"]["network"], "none")

    def test_cancel_forwards_to_rp_tool_cancel(self) -> None:
        captured = {}

        def fake_run(args, **kwargs):
            captured["args"] = args
            return self._ok_proc('{"ok": true, "run_id": "rn-abc", "accepted": true}')

        with (
            patch.object(rp_server, "_tool_run_store", return_value=Path("/tmp/aux.db")),
            patch.object(rp_server.subprocess, "run", side_effect=fake_run),
        ):
            payload = rp_server.tool_run_cancel("rn-abc")

        self.assertEqual(captured["args"][1], "cancel")
        self.assertTrue(payload["accepted"])
        self.assertEqual(payload["execution_policy"]["dispatch"],
                         "rp-tool → rp-mcp → Tool Engine")

    def test_unaccepted_cancel_is_reported_as_unchanged_not_as_success(self) -> None:
        # The engine answers accepted=false outside RUNNING/WAITING_FOR_RUNNER.
        # The API must pass that through rather than inventing a terminal state.
        def fake_run(args, **kwargs):
            return self._ok_proc('{"ok": true, "run_id": "rn-abc", "accepted": false}')

        with (
            patch.object(rp_server, "_tool_run_store", return_value=Path("/tmp/aux.db")),
            patch.object(rp_server.subprocess, "run", side_effect=fake_run),
        ):
            payload = rp_server.tool_run_cancel("rn-abc")
        self.assertFalse(payload["accepted"])
        self.assertNotIn("status", payload)

    def test_status_accepts_the_bare_run_record_envelope(self) -> None:
        """`status` has no `ok` key; `cancel` does. Both are successes.

        Locking the real envelope matters: requiring `ok is True` rejected every
        successful status read in the live API while the mocked test passed,
        because the mock had invented the envelope the implementation wanted.
        """
        def fake_run(args, **kwargs):
            return self._ok_proc(
                '{"run_id": "rn-abc", "status": "SUCCEEDED", "tool_id": "rip.kb.keyword_search"}'
            )

        with (
            patch.object(rp_server, "_tool_run_store", return_value=Path("/tmp/aux.db")),
            patch.object(rp_server.subprocess, "run", side_effect=fake_run),
        ):
            payload = rp_server.tool_run_status("rn-abc")
        self.assertNotIn("ok", payload)
        self.assertEqual(payload["status"], "SUCCEEDED")
        self.assertEqual(payload["run_id"], "rn-abc")

    def test_explicit_ok_false_still_fails_even_on_exit_zero(self) -> None:
        def fake_run(args, **kwargs):
            return self._ok_proc('{"ok": false, "run_id": "rn-abc"}')

        with (
            patch.object(rp_server, "_tool_run_store", return_value=Path("/tmp/aux.db")),
            patch.object(rp_server.subprocess, "run", side_effect=fake_run),
        ):
            with self.assertRaises(rp_server.ApiError) as caught:
                rp_server.tool_run_status("rn-abc")
        self.assertEqual(caught.exception.status, 422)

    def test_unknown_run_maps_to_404(self) -> None:
        def fake_run(args, **kwargs):
            return subprocess.CompletedProcess(
                args=[], returncode=1, stdout="",
                stderr="run not found: rn-abc",
            )

        with (
            patch.object(rp_server, "_tool_run_store", return_value=Path("/tmp/aux.db")),
            patch.object(rp_server.subprocess, "run", side_effect=fake_run),
        ):
            with self.assertRaises(rp_server.ApiError) as caught:
                rp_server.tool_run_status("rn-abc")
        self.assertEqual(caught.exception.status, 404)
        self.assertEqual(caught.exception.code, "tool_run_not_found")

    def test_non_json_child_output_is_a_bad_gateway_not_a_crash(self) -> None:
        def fake_run(args, **kwargs):
            return subprocess.CompletedProcess(args=[], returncode=0, stdout="<html>", stderr="")

        with (
            patch.object(rp_server, "_tool_run_store", return_value=Path("/tmp/aux.db")),
            patch.object(rp_server.subprocess, "run", side_effect=fake_run),
        ):
            with self.assertRaises(rp_server.ApiError) as caught:
                rp_server.tool_run_status("rn-abc")
        self.assertEqual(caught.exception.status, 502)
        self.assertEqual(caught.exception.code, "tool_run_bad_output")

    def test_timeout_is_a_504(self) -> None:
        def fake_run(args, **kwargs):
            raise subprocess.TimeoutExpired(cmd=args[0], timeout=1)

        with (
            patch.object(rp_server, "_tool_run_store", return_value=Path("/tmp/aux.db")),
            patch.object(rp_server.subprocess, "run", side_effect=fake_run),
        ):
            with self.assertRaises(rp_server.ApiError) as caught:
                rp_server.tool_run_status("rn-abc")
        self.assertEqual(caught.exception.status, 504)


class ToolRunRouteWiringTests(unittest.TestCase):
    """Both faces must be reachable; neither is a silent 405/404."""

    def test_status_and_cancel_paths_are_registered(self) -> None:
        source = (SERVER_DIR / "rp_server.py").read_text(encoding="utf-8")
        self.assertIn('parsed.path.startswith("/api/tool-runs/")', source)
        self.assertIn(r'r"/api/tool-runs/([^/]+)/cancel"', source)
        # Read face stays a read: no require_auth write gate on the GET branch,
        # and the cancel branch must demand a bearer token.
        cancel_idx = source.index(r'r"/api/tool-runs/([^/]+)/cancel"')
        window = source[cancel_idx: cancel_idx + 600]
        self.assertIn("require_auth", window)
        self.assertIn("auth_required_for_write", window)


if __name__ == "__main__":
    unittest.main()

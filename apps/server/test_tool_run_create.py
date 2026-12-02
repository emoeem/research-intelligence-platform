from __future__ import annotations

import importlib.util
import unittest
from pathlib import Path
from unittest.mock import Mock, patch

SERVER_DIR = Path(__file__).resolve().parent
SPEC = importlib.util.spec_from_file_location("rp_server_tool_run_test", SERVER_DIR / "rp_server.py")
assert SPEC and SPEC.loader
rp_server = importlib.util.module_from_spec(SPEC)
SPEC.loader.exec_module(rp_server)


class ToolRunCreateTests(unittest.TestCase):
    def test_rejects_unknown_fields_and_invalid_input_before_dispatch(self) -> None:
        invalid = [
            {"tool_id": "rip.kb.keyword_search", "input": [], "extra": True},
            {"tool_id": "rip.kb.keyword_search", "input": []},
            {"tool_id": "../outside", "input": {}},
            {"tool_id": "rip.kb.keyword_search", "input": {}, "workspace_id": "../outside"},
            {"tool_id": "rip.kb.keyword_search", "input": {}, "task_id": 123},
        ]
        for body in invalid:
            with self.subTest(body=body):
                with patch.object(rp_server, "_tool_manifest_for_ui") as manifest:
                    with self.assertRaises(rp_server.ApiError):
                        rp_server.tool_run_create(body)
                    manifest.assert_not_called()

    def test_repo_owned_readonly_t0_manifest_is_eligible(self) -> None:
        manifest = rp_server._tool_manifest_for_ui("rip.kb.keyword_search")
        self.assertEqual(manifest["permission_level"], "T0")
        self.assertEqual(manifest["network"]["mode"], "none")
        self.assertEqual(manifest["secrets"], [])

    def test_orchestrator_only_tool_is_refused_before_catalog_or_dispatch(self) -> None:
        with (
            patch.object(
                rp_server,
                "_tool_manifest_for_ui",
                return_value={"runtime": {"dispatch_scope": "orchestrator_only"}},
            ),
            patch.object(rp_server, "connect_ro") as connect,
            patch.object(rp_server, "_rp_tool_run_json") as run,
        ):
            with self.assertRaises(rp_server.ApiError) as caught:
                rp_server.tool_run_create(
                    {"tool_id": "rip.knowledge.stix.decode", "input": {}}
                )
        self.assertEqual(caught.exception.status, 403)
        self.assertEqual(caught.exception.code, "tool_orchestrator_only")
        connect.assert_not_called()
        run.assert_not_called()

    def test_requires_active_validated_catalog_entry(self) -> None:
        conn = Mock()
        with (
            patch.object(rp_server, "_tool_manifest_for_ui", return_value={"resources": {"timeout_seconds": 30}}),
            patch.object(rp_server, "connect_ro", return_value=conn),
            patch.object(rp_server, "handle_tools", return_value={
                "tool": {"governance": "QUARANTINED", "lifecycle": "VALIDATED", "permission_level": "T0"}
            }),
            patch.object(rp_server, "_rp_tool_run_json") as run,
        ):
            with self.assertRaises(rp_server.ApiError) as caught:
                rp_server.tool_run_create({"tool_id": "rip.kb.keyword_search", "input": {}})
        self.assertEqual(caught.exception.code, "tool_not_approved_for_ui_run")
        conn.close.assert_called_once()
        run.assert_not_called()

    def test_requires_t0_permission_even_when_catalog_is_active(self) -> None:
        conn = Mock()
        with (
            patch.object(rp_server, "_tool_manifest_for_ui", return_value={"resources": {"timeout_seconds": 30}}),
            patch.object(rp_server, "connect_ro", return_value=conn),
            patch.object(rp_server, "handle_tools", return_value={
                "tool": {"governance": "ACTIVE", "lifecycle": "ENABLED", "permission_level": "T1"}
            }),
            patch.object(rp_server, "_rp_tool_run_json") as run,
        ):
            with self.assertRaises(rp_server.ApiError) as caught:
                rp_server.tool_run_create({"tool_id": "rip.kb.keyword_search", "input": {}})
        self.assertEqual(caught.exception.code, "tool_permission_tier_denied")
        run.assert_not_called()

    def test_refuses_to_write_tool_runs_into_the_main_catalog_database(self) -> None:
        import tempfile

        with tempfile.TemporaryDirectory() as temp_dir:
            main_db = Path(temp_dir) / "main.db"
            main_db.write_bytes(b"isolated-test-db")
            with (
                patch.object(rp_server, "DB_PATH", str(main_db)),
                patch.object(rp_server, "TOOL_RUN_DB_PATH", str(main_db)),
            ):
                with self.assertRaises(rp_server.ApiError) as caught:
                    rp_server._rp_tool_run_json(
                        "rip.kb.keyword_search", {"keyword": "nmap"}, "default", None, 45
                    )
            self.assertEqual(caught.exception.code, "tool_run_store_not_isolated")

    def test_runs_only_after_manifest_and_catalog_gates(self) -> None:
        conn = Mock()
        expected = {
            "ok": True,
            "run_id": "rn-p6-toolrun",
            "tool_id": "rip.kb.keyword_search",
            "status": "SUCCEEDED",
            "result": {"total_hits": 2},
        }
        with (
            patch.object(rp_server, "_tool_manifest_for_ui", return_value={
                "resources": {"timeout_seconds": 30}
            }),
            patch.object(rp_server, "connect_ro", return_value=conn),
            patch.object(rp_server, "handle_tools", return_value={
                "tool": {"governance": "ACTIVE", "lifecycle": "VALIDATED", "permission_level": "T0"}
            }),
            patch.object(rp_server, "_rp_tool_run_json", return_value=expected) as run,
        ):
            result = rp_server.tool_run_create({
                "tool_id": "rip.kb.keyword_search",
                "input": {"keyword": "nmap"},
                "workspace_id": "default",
            }, requested_by="caller-p6", caller_token="unit-test-caller-token")
        self.assertEqual(result["run_id"], "rn-p6-toolrun")
        self.assertEqual(result["requested_by"], "caller-p6")
        self.assertEqual(result["execution_policy"]["network"], "none")
        run.assert_called_once_with(
            "rip.kb.keyword_search", {"keyword": "nmap"}, "default", None, 45, "unit-test-caller-token"
        )
        conn.close.assert_called_once()


if __name__ == "__main__":
    unittest.main()

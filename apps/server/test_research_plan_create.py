from __future__ import annotations

import importlib.util
import unittest
from pathlib import Path
from unittest.mock import patch

SERVER_DIR = Path(__file__).resolve().parent
SPEC = importlib.util.spec_from_file_location("rp_server_research_plan_create_test", SERVER_DIR / "rp_server.py")
assert SPEC and SPEC.loader
rp_server = importlib.util.module_from_spec(SPEC)
SPEC.loader.exec_module(rp_server)


class ResearchPlanCreateTests(unittest.TestCase):
    def test_creates_draft_through_rp_verify_cli(self) -> None:
        expected = {
            "plan_id": "vp-e2e-created",
            "status": "draft",
            "title": "E2E acceptance plan",
            "workspace_id": "rip3-e2e",
        }
        with patch.object(rp_server, "_rp_verify_json", return_value=expected) as invoke:
            result = rp_server.research_plan_create({
                "title": "E2E acceptance plan",
                "task_ref": "task-e2e-001",
                "workspace_id": "rip3-e2e",
                "target_summary": "localhost-only test target",
                "budget": {"max_requests": 0, "timeout_seconds": 1},
            })
        self.assertEqual(result, expected)
        args = invoke.call_args.args[0]
        self.assertEqual(args[:5], ["plan-create", "--title", "E2E acceptance plan", "--workspace", "rip3-e2e"])
        self.assertIn("--task", args)
        self.assertIn("task-e2e-001", args)
        self.assertIn("--target", args)
        self.assertIn("--budget", args)

    def test_rejects_invalid_title_task_workspace_and_budget_before_cli(self) -> None:
        invalid = [
            {},
            {"title": "x", "task_ref": "../unsafe"},
            {"title": "x", "workspace_id": "../unsafe"},
            {"title": "x", "budget": []},
            {"title": "x", "task_ref": 123},
            {"title": True},
            {"title": "x", "unexpected": "ignored-fields-are-not-allowed"},
            {"title": "x" * 201},
        ]
        for body in invalid:
            with self.subTest(body=body):
                with patch.object(rp_server, "_rp_verify_json") as invoke:
                    with self.assertRaises(rp_server.ApiError):
                        rp_server.research_plan_create(body)
                    invoke.assert_not_called()

    def test_rejects_unexpected_cli_result(self) -> None:
        with patch.object(rp_server, "_rp_verify_json", return_value={"plan_id": "bad", "status": "ready"}):
            with self.assertRaises(rp_server.ApiError) as caught:
                rp_server.research_plan_create({"title": "bad result"})
        self.assertEqual(caught.exception.code, "plan_create_bad_result")


    def test_verify_cli_receives_the_same_isolated_database_as_the_api(self) -> None:
        import json
        from types import SimpleNamespace

        completed = SimpleNamespace(returncode=0, stdout=json.dumps({"items": []}), stderr="")
        with patch("subprocess.run", return_value=completed) as invoke:
            rp_server._rp_verify_json(["plan-list"])
        kwargs = invoke.call_args.kwargs
        self.assertEqual(kwargs["env"]["RP_DB_PATH"], rp_server.DB_PATH)
        self.assertEqual(kwargs["env"]["RP_REPO_ROOT"], rp_server.REPO_ROOT)
        self.assertIn("env", kwargs)


if __name__ == "__main__":
    unittest.main()

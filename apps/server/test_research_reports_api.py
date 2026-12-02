"""P6 研究报告读面：/api/research/reports | reports/<id> | report-tasks。

这些测试只锁形状与门禁，不锁数据：报告台账是运行期产物，数量会变，
把「必须 12 条」写进测试就等于把数据库现状当日志断言。真正重要的是：
列表不带 report_ir、详情只收 rep- 前缀、参数错误先于子进程、错误码不
把内层 code 吞成 502。
"""

from __future__ import annotations

import importlib.util
import json
import unittest
from pathlib import Path
from unittest.mock import patch

SERVER_DIR = Path(__file__).resolve().parent
SPEC = importlib.util.spec_from_file_location(
    "rp_server_report_test", SERVER_DIR / "rp_server.py"
)
assert SPEC and SPEC.loader
rp_server = importlib.util.module_from_spec(SPEC)
SPEC.loader.exec_module(rp_server)


def _completed(returncode: int = 0, stdout: str = "", stderr: str = ""):
    class Result:
        pass

    result = Result()
    result.returncode = returncode
    result.stdout = stdout
    result.stderr = stderr
    return result


LIST_PAYLOAD = {
    "ok": True,
    "command": "list",
    "limit": 50,
    "returned": 2,
    "workspace_id": None,
    "items": [
        {
            "report_id": "rep-18ec90795e492c220003",
            "task_id": "task-p6b-237054-1795969202361267593",
            "created_at": "2026-11-29 16:20:02.361667+00",
            "title": "P6b 落库验收 roundtrip",
            "tag": "roundtrip",
            "schema": "report-ir-v1",
            "finding_count": 0,
            "format_exports": [],
        }
    ],
}

SHOW_PAYLOAD = {
    "ok": True,
    "command": "show",
    "report_id": "rep-18ec9078d92707e40000",
    "task_id": "task-ingestion-236917-1795969200127454581",
    "created_at": "2026-11-29 16:20:00.1282+00",
    "format_exports": {},
    "report_ir": {
        "schema": "report-ir-v1",
        "title": "示范源代码漏洞研究报告（中文验收面）",
        "findings": [{"finding_id": "f-1", "title": "未授权访问"}],
    },
}


class ReportListRouteTests(unittest.TestCase):
    def setUp(self) -> None:
        patcher = patch.object(rp_server, "BATCH_REVIEW_DSN", "postgres://x/y")
        patcher.start()
        self.addCleanup(patcher.stop)
        bin_patcher = patch.object(rp_server.os.path, "isfile", return_value=True)
        bin_patcher.start()
        self.addCleanup(bin_patcher.stop)

    def test_list_forwards_limit_and_strips_the_envelope(self) -> None:
        with patch.object(rp_server.subprocess, "run",
                          return_value=_completed(0, json.dumps(LIST_PAYLOAD))) as runner:
            out = rp_server.handle_research_reports(None, {"limit": ["10"]})
        self.assertNotIn("ok", out)
        self.assertNotIn("command", out)
        self.assertTrue(out["available"])
        self.assertEqual(out["source_system"], "rp-report")
        self.assertEqual(out["items"][0]["report_id"], "rep-18ec90795e492c220003")
        self.assertNotIn("report_ir", out["items"][0])
        argv = runner.call_args.args[0]
        self.assertEqual(argv[1:4], ["list", "--limit", "10"])

    def test_list_defaults_to_fifty_and_accepts_a_task_filter(self) -> None:
        with patch.object(rp_server.subprocess, "run",
                          return_value=_completed(0, json.dumps(LIST_PAYLOAD))) as runner:
            rp_server.handle_research_reports(None, {"task_id": ["task-abc"]})
        argv = runner.call_args.args[0]
        self.assertIn("--limit", argv)
        self.assertEqual(argv[argv.index("--limit") + 1], "50")
        self.assertEqual(argv[argv.index("--task") + 1], "task-abc")

    def test_list_rejects_a_bad_limit_before_spawning(self) -> None:
        for raw in ("0", "201", "-3", "abc", "1.5"):
            with self.subTest(raw=raw):
                with patch.object(rp_server.subprocess, "run") as runner:
                    with self.assertRaises(rp_server.ApiError) as raised:
                        rp_server.handle_research_reports(None, {"limit": [raw]})
                self.assertEqual(raised.exception.status, 400)
                self.assertEqual(raised.exception.code, "bad_limit")
                runner.assert_not_called()

    def test_list_rejects_a_bad_task_or_workspace_id(self) -> None:
        for params, code in (
            ({"task_id": ["../etc/passwd"]}, "bad_task_id"),
            ({"task_id": ["task with space"]}, "bad_task_id"),
            ({"workspace_id": ["a/b"]}, "bad_workspace_id"),
        ):
            with self.subTest(params=params):
                with patch.object(rp_server.subprocess, "run") as runner:
                    with self.assertRaises(rp_server.ApiError) as raised:
                        rp_server.handle_research_reports(None, params)
                self.assertEqual(raised.exception.status, 400)
                self.assertEqual(raised.exception.code, code)
                runner.assert_not_called()


class ReportDetailRouteTests(unittest.TestCase):
    def setUp(self) -> None:
        patcher = patch.object(rp_server, "BATCH_REVIEW_DSN", "postgres://x/y")
        patcher.start()
        self.addCleanup(patcher.stop)
        bin_patcher = patch.object(rp_server.os.path, "isfile", return_value=True)
        bin_patcher.start()
        self.addCleanup(bin_patcher.stop)

    def test_detail_returns_the_report_ir_verbatim(self) -> None:
        with patch.object(rp_server.subprocess, "run",
                          return_value=_completed(0, json.dumps(SHOW_PAYLOAD))) as runner:
            out = rp_server.handle_research_report_detail("rep-18ec9078d92707e40000")
        self.assertEqual(out["report_ir"], SHOW_PAYLOAD["report_ir"])
        self.assertEqual(out["report_id"], "rep-18ec9078d92707e40000")
        self.assertNotIn("ok", out)
        self.assertEqual(runner.call_args.args[0][1:],
                         ["show", "--report", "rep-18ec9078d92707e40000"])

    def test_detail_rejects_a_non_report_id_before_spawning(self) -> None:
        for raw in ("bogus", "rep-", "rep-a/b", "TER-123", "rep-" + "a" * 200):
            with self.subTest(raw=raw):
                with patch.object(rp_server.subprocess, "run") as runner:
                    with self.assertRaises(rp_server.ApiError) as raised:
                        rp_server.handle_research_report_detail(raw)
                self.assertEqual(raised.exception.status, 400)
                self.assertEqual(raised.exception.code, "bad_report_id")
                runner.assert_not_called()

    def test_missing_report_is_404_not_502(self) -> None:
        stdout = json.dumps(
            {
                "ok": False,
                "code": "report_not_found",
                "message": "rep-does-not-exist",
            }
        )
        with patch.object(rp_server.subprocess, "run",
                          return_value=_completed(1, stdout, "")):
            with self.assertRaises(rp_server.ApiError) as raised:
                rp_server.handle_research_report_detail("rep-does-not-exist")
        self.assertEqual(raised.exception.status, 404)
        self.assertEqual(raised.exception.code, "report_not_found")
        # 内层 message 必须原样上屏，不能变成 {'code': ...} 的 repr。
        self.assertEqual(raised.exception.message, "rep-does-not-exist")

    def test_a_dsn_failure_keeps_the_inner_code(self) -> None:
        stdout = json.dumps(
            {"ok": False, "code": "pg_dsn_missing", "message": "RP_PG_DSN is required"}
        )
        with patch.object(rp_server.subprocess, "run",
                          return_value=_completed(1, stdout, "")):
            with self.assertRaises(rp_server.ApiError) as raised:
                rp_server.handle_research_report_detail("rep-18ec9078d92707e40000")
        self.assertEqual(raised.exception.status, 422)
        self.assertEqual(raised.exception.code, "pg_dsn_missing")


class ReportEvaluationRouteTests(unittest.TestCase):
    def setUp(self) -> None:
        patcher = patch.object(rp_server, "BATCH_REVIEW_DSN", "postgres://x/y")
        patcher.start()
        self.addCleanup(patcher.stop)
        bin_patcher = patch.object(rp_server.os.path, "isfile", return_value=True)
        bin_patcher.start()
        self.addCleanup(bin_patcher.stop)

    def test_evaluation_forwards_report_and_keeps_incomplete_status(self) -> None:
        expected = {
            "ok": True,
            "command": "evaluate",
            "report_id": "rep-example",
            "evaluation_status": "INCOMPLETE",
            "assessment": {
                "report_id": "rep-example",
                "overall_status": "INCOMPLETE",
                "dimensions": {
                    "accuracy": {"status": "INCOMPLETE", "score": None},
                    "source_quality": {"status": "INCOMPLETE", "score": None},
                },
            },
        }
        with patch.object(rp_server, "_rp_report_json", return_value=expected) as invoke:
            out = rp_server.handle_research_report_evaluation("rep-example")
        self.assertEqual(out["evaluation_status"], "INCOMPLETE")
        self.assertTrue(out["available"])
        self.assertEqual(out["assessment"], expected["assessment"])
        invoke.assert_called_once_with(["evaluate", "--report", "rep-example"], "report_evaluate")

    def test_invalid_report_id_is_rejected_before_cli(self) -> None:
        with patch.object(rp_server, "_rp_report_json") as invoke:
            with self.assertRaises(rp_server.ApiError) as raised:
                rp_server.handle_research_report_evaluation("rep-../bad")
        self.assertEqual(raised.exception.status, 400)
        self.assertEqual(raised.exception.code, "bad_report_id")
        invoke.assert_not_called()

    def test_evaluation_cannot_return_a_success_shaped_pass(self) -> None:
        result = {
            "report_id": "rep-example",
            "evaluation_status": "PASS",
            "assessment": {
                "report_id": "rep-example",
                "overall_status": "PASS",
            },
        }
        with patch.object(rp_server, "_rp_report_json", return_value=result):
            with self.assertRaises(rp_server.ApiError) as raised:
                rp_server.handle_research_report_evaluation("rep-example")
        self.assertEqual(raised.exception.status, 502)
        self.assertEqual(raised.exception.code, "report_evaluation_bad_result")


class ReportTaskRouteTests(unittest.TestCase):
    def setUp(self) -> None:
        patcher = patch.object(rp_server, "BATCH_REVIEW_DSN", "postgres://x/y")
        patcher.start()
        self.addCleanup(patcher.stop)
        bin_patcher = patch.object(rp_server.os.path, "isfile", return_value=True)
        bin_patcher.start()
        self.addCleanup(bin_patcher.stop)

    def test_tasks_route_forwards_limit(self) -> None:
        payload = {"ok": True, "command": "tasks", "limit": 5, "returned": 0, "items": []}
        with patch.object(rp_server.subprocess, "run",
                          return_value=_completed(0, json.dumps(payload))) as runner:
            out = rp_server.handle_research_report_tasks(None, {"limit": ["5"]})
        self.assertNotIn("ok", out)
        self.assertEqual(runner.call_args.args[0][1:], ["tasks", "--limit", "5"])
        self.assertTrue(out["available"])

    def test_tasks_route_rejects_a_bad_limit(self) -> None:
        with patch.object(rp_server.subprocess, "run") as runner:
            with self.assertRaises(rp_server.ApiError) as raised:
                rp_server.handle_research_report_tasks(None, {"limit": ["999"]})
        self.assertEqual(raised.exception.status, 400)
        runner.assert_not_called()


class ReportGenerationRouteTests(unittest.TestCase):
    def test_completed_plan_generation_forwards_plan_and_returns_report(self) -> None:
        expected = {
            "report_id": "rep-" + "a" * 40,
            "task_id": "task-abc",
            "plan_id": "vp-plan-1",
            "evaluation_status": "INCOMPLETE",
        }
        with patch.object(rp_server, "_rp_report_json", return_value=expected) as invoke:
            out = rp_server.handle_research_plan_report("vp-plan-1")
        self.assertEqual(out["report_id"], expected["report_id"])
        self.assertEqual(out["evaluation_status"], "INCOMPLETE")
        invoke.assert_called_once()
        self.assertEqual(invoke.call_args.args[0], ["generate", "--plan", "vp-plan-1"])
        self.assertEqual(invoke.call_args.args[1], "report_generate")

    def test_invalid_plan_id_is_rejected_before_cli(self) -> None:
        with patch.object(rp_server, "_rp_report_json") as invoke:
            with self.assertRaises(rp_server.ApiError) as raised:
                rp_server.handle_research_plan_report("vp-../bad")
        self.assertEqual(raised.exception.status, 400)
        self.assertEqual(raised.exception.code, "bad_plan_id")
        invoke.assert_not_called()

    def test_incomplete_plan_is_conflict_not_generic_backend_failure(self) -> None:
        with patch.object(
            rp_server,
            "_rp_report_json",
            side_effect=rp_server.ApiError(409, "plan_not_completed", "plan is ready"),
        ):
            with self.assertRaises(rp_server.ApiError) as raised:
                rp_server.handle_research_plan_report("vp-plan-1")
        self.assertEqual(raised.exception.status, 409)
        self.assertEqual(raised.exception.code, "plan_not_completed")


class ReportRouteRegistrationTests(unittest.TestCase):
    def test_read_routes_and_authenticated_generation_route_are_registered(self) -> None:
        self.assertIn("/api/research/reports", rp_server.API_ROUTES)
        self.assertIn("/api/research/report-tasks", rp_server.API_ROUTES)
        source = (SERVER_DIR / "rp_server.py").read_text(encoding="utf-8")
        post = source[source.index("    def do_POST(self)"):]
        self.assertNotIn("/api/research/reports", post)
        self.assertIn('parts[4] == "report"', post)
        # 动态详情分支必须存在，否则 /api/research/reports/<id> 会 404。
        self.assertIn('parsed.path.startswith("/api/research/reports/")', source)
        evaluation_route = source.index("handle_research_report_evaluation(report_id)")
        detail_route = source.index("handle_research_report_detail(report_id)")
        self.assertLess(evaluation_route, detail_route)

    def test_unconfigured_dsn_is_503(self) -> None:
        with patch.object(rp_server, "BATCH_REVIEW_DSN", ""):
            with self.assertRaises(rp_server.ApiError) as raised:
                rp_server.handle_research_reports(None, {})
        self.assertEqual(raised.exception.status, 503)
        self.assertEqual(raised.exception.code, "report_unconfigured")

    def test_missing_binary_is_503(self) -> None:
        with patch.object(rp_server, "BATCH_REVIEW_DSN", "postgres://x/y"), \
                patch.object(rp_server.os.path, "isfile", return_value=False):
            with self.assertRaises(rp_server.ApiError) as raised:
                rp_server.handle_research_reports(None, {})
        self.assertEqual(raised.exception.status, 503)
        self.assertEqual(raised.exception.code, "report_cli_unavailable")


if __name__ == "__main__":
    unittest.main()

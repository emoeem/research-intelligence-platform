"""执行派发面 POST /api/research/plans/<id>/execute 的契约测试。

这条路由存在的理由：Web 能建计划、能暂停/取消，却没有任何入口让计划真的
跑起来——用户必须切到终端手敲 rp-verify execute-plan。测试因此重点钉三件事：
①派发前必须同步读一次计划状态（否则「已完成」与「不存在」都会被 202 受理，
错误推给日志）；②模板只做形状检查，正确性交给容器里的 nuclei；③响应是
「已受理」而不是「已成功」，必须自带轮询指针。
"""

from __future__ import annotations

import importlib.util
import json
import os
import unittest
from pathlib import Path
from unittest.mock import patch

SERVER_DIR = Path(__file__).resolve().parent
SPEC = importlib.util.spec_from_file_location(
    "rp_server_plan_execute_test", SERVER_DIR / "rp_server.py"
)
assert SPEC and SPEC.loader
rp_server = importlib.util.module_from_spec(SPEC)
SPEC.loader.exec_module(rp_server)

GOOD_TEMPLATE = """id: t-1
info:
  name: control
  author: tester
  description: never matches
http:
  - method: GET
    path:
      - "{{BaseURL}}/probe"
"""


def _plan(status: str = "ready"):
    return {"plan_id": "vp-20261201-000000-000-0000", "status": status}


class PlanExecuteRouteTests(unittest.TestCase):
    def setUp(self):
        self.tmp = Path(self.enterContext(
            __import__("tempfile").TemporaryDirectory()
        ))
        for name, value in (
            ("RESEARCH_PLAN_TEMPLATE_ROOT", str(self.tmp / "templates")),
            ("PLAN_EXECUTE_LOG_DIR", str(self.tmp / "logs")),
        ):
            patcher = patch.object(rp_server, name, value)
            patcher.start()
            self.addCleanup(patcher.stop)

    def _spawn_stub(self, status: str = "ready", *, plan_error=None):
        """拦截子进程；返回 (spawned argv 列表, 假的 Popen 记录)。"""
        spawned: list[list[str]] = []

        class FakeProc:
            pid = 4242

        def fake_popen(argv, **kwargs):
            spawned.append(list(argv))
            return FakeProc()

        def fake_verify(args, timeout_s=60):
            if plan_error is not None:
                raise plan_error
            return _plan(status)

        return spawned, fake_popen, fake_verify

    def _call(self, body, *, plan_id="vp-20261201-000000-000-0000", status="ready",
              plan_error=None, bin_exists=True):
        spawned, fake_popen, fake_verify = self._spawn_stub(status, plan_error=plan_error)
        with (
            patch.object(rp_server, "_rp_verify_json", side_effect=fake_verify),
            patch.object(rp_server.subprocess, "Popen", side_effect=fake_popen),
            patch.object(rp_server.os.path, "isfile", return_value=bin_exists),
            patch.object(rp_server.os, "access", return_value=bin_exists),
        ):
            payload = rp_server.research_plan_execute(plan_id, body)
        return payload, spawned

    # -- 拒绝面 ---------------------------------------------------------

    def test_plan_id_must_look_like_a_verify_plan(self):
        for bad in ("", "nope", "vp-1/../../etc", "vp-", "VP-2026"):
            with self.assertRaises(rp_server.ApiError) as ctx:
                rp_server.research_plan_execute(bad, {"template": GOOD_TEMPLATE})
            self.assertEqual(ctx.exception.status, 400)
            self.assertEqual(ctx.exception.code, "bad_plan_id")

    def test_unknown_fields_are_rejected_before_anything_else(self):
        with self.assertRaises(rp_server.ApiError) as ctx:
            rp_server.research_plan_execute(
                "vp-20261201-000000-000-0000",
                {"template": GOOD_TEMPLATE, "plan_id": "x"},
            )
        self.assertEqual(ctx.exception.code, "bad_execute_fields")

    def test_template_is_required_and_must_be_a_string(self):
        for body in ({}, {"template": ""}, {"template": "   "}, {"template": 3}):
            with self.assertRaises(rp_server.ApiError) as ctx:
                rp_server.research_plan_execute("vp-20261201-000000-000-0000", body)
            self.assertEqual(ctx.exception.code, "bad_template")

    def test_oversized_template_is_refused(self):
        huge = GOOD_TEMPLATE + ("#" * rp_server.PLAN_TEMPLATE_MAX_BYTES)
        with self.assertRaises(rp_server.ApiError) as ctx:
            rp_server.research_plan_execute(
                "vp-20261201-000000-000-0000", {"template": huge}
            )
        self.assertEqual(ctx.exception.code, "template_too_large")

    def test_template_shape_must_carry_the_fields_nuclei_filters_on(self):
        # nuclei 3.x 目录装载要求 info 含 author 与 description，缺者被静默
        # 过滤；在入口拦下比让容器报 "no templates provided" 好排查。
        for missing in ("id:", "info:", "author:", "description:"):
            body = {"template": GOOD_TEMPLATE.replace(missing, "x:")}
            with self.assertRaises(rp_server.ApiError) as ctx:
                rp_server.research_plan_execute("vp-20261201-000000-000-0000", body)
            self.assertEqual(ctx.exception.code, "bad_template_shape")
            self.assertIn(missing, ctx.exception.message)

    def test_network_mode_is_a_closed_vocabulary(self):
        with self.assertRaises(rp_server.ApiError) as ctx:
            rp_server.research_plan_execute(
                "vp-20261201-000000-000-0000",
                {"template": GOOD_TEMPLATE, "network": "host"},
            )
        self.assertEqual(ctx.exception.code, "bad_network")

    def test_plan_status_is_read_before_dispatch(self):
        """已完成/不存在都必须在派发前拒绝：先回 202 再让子进程在后台失败，
        等于把错误推进日志，客户端看到的是「受理成功」。"""
        with self.assertRaises(rp_server.ApiError) as ctx:
            self._call({"template": GOOD_TEMPLATE}, status="completed")
        self.assertEqual(ctx.exception.status, 409)
        self.assertEqual(ctx.exception.code, "plan_not_ready")

        missing = rp_server.ApiError(502, "not_found", "plan vp-x not found")
        with self.assertRaises(rp_server.ApiError) as ctx:
            self._call({"template": GOOD_TEMPLATE}, plan_error=missing)
        self.assertEqual(ctx.exception.status, 404)
        self.assertEqual(ctx.exception.code, "plan_not_found")

    def test_missing_binary_is_503_before_writing_a_template(self):
        with self.assertRaises(rp_server.ApiError) as ctx:
            self._call({"template": GOOD_TEMPLATE}, bin_exists=False)
        self.assertEqual(ctx.exception.status, 503)
        self.assertEqual(ctx.exception.code, "verify_binary_unavailable")
        self.assertFalse((self.tmp / "templates").exists())

    # -- 受理面 ---------------------------------------------------------

    def test_accepted_dispatch_reports_a_poll_pointer_not_a_result(self):
        payload, _ = self._call({"template": GOOD_TEMPLATE})
        self.assertEqual(payload["plan_id"], "vp-20261201-000000-000-0000")
        self.assertEqual(payload["pid"], 4242)
        self.assertEqual(payload["network"], "none")
        self.assertIn("accepted, not completed", payload["note"])
        self.assertEqual(
            payload["status_query"], "/api/research/plans/vp-20261201-000000-000-0000"
        )
        # 受理响应里不得出现执行结论字段——那要靠轮询 items 的五态。
        for key in ("result_status", "verdict", "findings"):
            self.assertNotIn(key, payload)

    def test_template_is_written_once_with_a_digest_and_private_mode(self):
        payload, _ = self._call({"template": GOOD_TEMPLATE})
        path = Path(payload["template_path"])
        self.assertTrue(path.is_file())
        self.assertEqual(path.read_text(encoding="utf-8"), GOOD_TEMPLATE)
        self.assertEqual(
            payload["template_sha256"],
            __import__("hashlib").sha256(GOOD_TEMPLATE.encode()).hexdigest(),
        )
        self.assertEqual(os.stat(path).st_mode & 0o777, 0o600)

    def test_dispatch_argv_carries_the_plan_template_workspace_and_network(self):
        _, spawned = self._call({"template": GOOD_TEMPLATE, "network": "egress"})
        self.assertEqual(len(spawned), 1)
        argv = spawned[0]
        self.assertEqual(argv[1], "execute-plan")
        self.assertEqual(argv[argv.index("--plan") + 1], "vp-20261201-000000-000-0000")
        self.assertTrue(Path(argv[argv.index("--template") + 1]).is_file())
        self.assertEqual(argv[argv.index("--network") + 1], "egress")

    def test_route_is_registered_under_the_auth_gate(self):
        source = (SERVER_DIR / "rp_server.py").read_text(encoding="utf-8")
        self.assertIn('parts[4] == "execute"', source)
        self.assertIn('"验证计划执行端点要求启用鉴权', source)
        self.assertIn("research_plan_execute(unquote(parts[3]), body)", source)


class PlanExecuteConstantsTests(unittest.TestCase):
    def test_defaults_are_private_and_bounded(self):
        self.assertEqual(rp_server.PLAN_NETWORK_MODES, ("none", "egress"))
        self.assertLessEqual(rp_server.PLAN_TEMPLATE_MAX_BYTES, 1024 * 1024)
        self.assertTrue(rp_server.RESEARCH_PLAN_TEMPLATE_ROOT)
        self.assertTrue(rp_server.PLAN_EXECUTE_LOG_DIR)


if __name__ == "__main__":
    unittest.main()

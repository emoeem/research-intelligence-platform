from __future__ import annotations

import importlib.util
import sqlite3
import json
import unittest
from pathlib import Path
from unittest.mock import patch

SERVER_DIR = Path(__file__).resolve().parent
SPEC = importlib.util.spec_from_file_location(
    "rp_server_graph_test", SERVER_DIR / "rp_server.py"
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


STATS_PAYLOAD = {
    "ok": True,
    "command": "stats",
    "source": None,
    "entity_total": 24752,
    "graph_entities": 3014,
    "evidence_entities": 21738,
    "relations_by_status": {"CANDIDATE": 21985, "REJECTED": 2},
    "relations_by_type": {"USES": 18419, "DETECTS": 707},
    "entities_by_type": {"attack_pattern": 706},
    "sources_by_status": {"UNREVIEWED": 24754},
}


class GraphRouteTests(unittest.TestCase):
    def _call(self, params=None, *, dsn="postgres://u:p@127.0.0.1:1/db", bin_exists=True,
              run=None):
        params = params or {}
        with (
            patch.object(rp_server, "BATCH_REVIEW_DSN", dsn),
            patch.object(rp_server, "GRAPH_REVIEW_BIN", "/stub/rp-graph-review"),
            patch.object(rp_server.os.path, "isfile", return_value=bin_exists),
            patch.object(rp_server.subprocess, "run",
                         return_value=run or _completed(
                             stdout=json.dumps(STATS_PAYLOAD))) as runner,
        ):
            return rp_server.handle_knowledge_graph(None, params), runner

    def test_aggregate_payload_is_passed_through_without_the_cli_envelope(self) -> None:
        payload, _ = self._call()
        self.assertTrue(payload["available"])
        self.assertEqual(payload["source_system"], "rp-graph-review")
        self.assertEqual(payload["entity_total"], 24752)
        self.assertEqual(payload["relations_by_status"]["CANDIDATE"], 21985)
        # ok/command belong to the CLI envelope, not to the API contract.
        self.assertNotIn("ok", payload)
        self.assertNotIn("command", payload)

    def test_missing_dsn_is_503_not_a_silent_empty_graph(self) -> None:
        with self.assertRaises(rp_server.ApiError) as caught:
            self._call(dsn="")
        self.assertEqual(caught.exception.status, 503)
        self.assertEqual(caught.exception.code, "graph_unconfigured")

    def test_missing_cli_is_503_with_the_path(self) -> None:
        with self.assertRaises(rp_server.ApiError) as caught:
            self._call(bin_exists=False)
        self.assertEqual(caught.exception.status, 503)
        self.assertEqual(caught.exception.code, "graph_cli_unavailable")

    def test_source_filter_is_forwarded_and_bounded(self) -> None:
        _, runner = self._call({"source": ["stix2.1:knowledge.attack-stix:0.1.2"]})
        argv = runner.call_args[0][0]
        self.assertEqual(argv[1], "stats")
        self.assertEqual(argv[2], "--source")
        self.assertEqual(argv[3], "stix2.1:knowledge.attack-stix:0.1.2")

    def test_overlong_source_is_rejected_before_the_cli_runs(self) -> None:
        with self.assertRaises(rp_server.ApiError) as caught:
            self._call({"source": ["x" * 301]})
        self.assertEqual(caught.exception.code, "bad_source")

    def test_cli_refusal_surfaces_its_code_and_message(self) -> None:
        refusal = json.dumps({"ok": False, "code": "pg_dsn_missing", "message": "no dsn"})
        with self.assertRaises(rp_server.ApiError) as caught:
            self._call(run=_completed(returncode=1, stdout=refusal))
        self.assertEqual(caught.exception.status, 502)
        self.assertEqual(caught.exception.code, "pg_dsn_missing")

    def test_non_json_output_is_502(self) -> None:
        with self.assertRaises(rp_server.ApiError) as caught:
            self._call(run=_completed(stdout="not json"))
        self.assertEqual(caught.exception.code, "graph_read_bad_output")

    def test_timeout_is_504(self) -> None:
        with (
            patch.object(rp_server, "BATCH_REVIEW_DSN", "postgres://u:p@127.0.0.1:1/db"),
            patch.object(rp_server, "GRAPH_REVIEW_BIN", "/stub/rp-graph-review"),
            patch.object(rp_server.os.path, "isfile", return_value=True),
            patch.object(rp_server.subprocess, "run",
                         side_effect=rp_server.subprocess.TimeoutExpired("x", 1)),
        ):
            with self.assertRaises(rp_server.ApiError) as caught:
                rp_server.handle_knowledge_graph(None, {})
        self.assertEqual(caught.exception.status, 504)

    def test_read_timeout_is_shorter_than_the_write_timeout(self) -> None:
        self.assertLess(rp_server.GRAPH_READ_TIMEOUT_S, rp_server.BATCH_REVIEW_TIMEOUT_S)

    def test_route_is_registered_read_only(self) -> None:
        self.assertIn("/api/graph", rp_server.API_ROUTES)
        source = (SERVER_DIR / "rp_server.py").read_text(encoding="utf-8")
        # /api/graph must not appear inside do_POST: the graph is a read face.
        post_body = source[source.index("def do_POST(self)"):]
        self.assertNotIn('"/api/graph"', post_body)


class GraphCliContractTests(unittest.TestCase):
    """The CLI is invoked by the server; its flags are a cross-language contract."""

    def test_stats_subcommand_and_source_flag_exist(self) -> None:
        path = SERVER_DIR.parent.parent / "crates/plugin-orchestrator/src/bin/rp-graph-review.rs"
        source = path.read_text(encoding="utf-8")
        self.assertIn('"stats" => cmd_stats(rest)', source)
        self.assertIn("fn cmd_stats(args: &[String]) -> Value", source)
        # Both naming faces have to be reachable from one filter value.
        self.assertIn("LIKE 'stix2.1:' || s.source_system || ':%'", source)


SKILL_GRAPH_PAYLOAD = {
    "ok": True,
    "command": "skill-tools",
    "limit": 200,
    "count": 2,
    "skill_count": 1,
    "items": [
        {"skill": "skill:active-scan", "tool": "tool:nmap", "relation_type": "USES_TOOL",
         "relation_source": "rip.skill-map-candidate:0.1.0", "confidence": 0.5,
         "review_status": "CANDIDATE", "evidence_links": 1},
        {"skill": "skill:active-scan", "tool": "tool:nuclei", "relation_type": "USES_TOOL",
         "relation_source": "rip.skill-map-candidate:0.1.0", "confidence": 0.5,
         "review_status": "CANDIDATE", "evidence_links": 1},
    ],
    "skills": [{"skill": "skill:active-scan", "tools": ["tool:nmap", "tool:nuclei"],
                "tool_count": 2}],
}


class SkillToolGraphRouteTests(unittest.TestCase):
    """技能 → 工具依赖视图：默认只看 CANDIDATE，参数校验先于子进程。

    这个视图存在的理由是可审核性：146 条 `USES_TOOL` 候选边在库里躺了很久，
    却没有任何界面能回答「这条技能要用哪些工具、哪些还没人审」。所以默认
    状态必须是 CANDIDATE —— 已批准的边不该占满待办。
    """

    def _call(self, params=None, *, run=None, dsn="postgres://u:p@127.0.0.1:1/db",
              bin_exists=True):
        params = params or {}
        with (
            patch.object(rp_server, "BATCH_REVIEW_DSN", dsn),
            patch.object(rp_server, "GRAPH_REVIEW_BIN", "/stub/rp-graph-review"),
            patch.object(rp_server.os.path, "isfile", return_value=bin_exists),
            patch.object(rp_server.subprocess, "run",
                         return_value=run or _completed(
                             stdout=json.dumps(SKILL_GRAPH_PAYLOAD))) as runner,
        ):
            return rp_server.handle_skill_tool_graph(None, params), runner

    def test_default_status_is_candidate(self) -> None:
        _, runner = self._call()
        argv = runner.call_args[0][0]
        self.assertEqual(argv[1], "skill-tools")
        self.assertIn("--status", argv)
        self.assertEqual(argv[argv.index("--status") + 1], "CANDIDATE")

    def test_skill_filter_is_forwarded(self) -> None:
        _, runner = self._call({"skill": ["active-scan"]})
        argv = runner.call_args[0][0]
        self.assertEqual(argv[argv.index("--skill") + 1], "active-scan")

    def test_envelope_keys_are_stripped(self) -> None:
        payload, _ = self._call()
        self.assertNotIn("ok", payload)
        self.assertNotIn("command", payload)
        self.assertTrue(payload["available"])
        self.assertEqual(payload["count"], 2)
        self.assertEqual(payload["skills"][0]["tool_count"], 2)

    def test_status_is_a_closed_vocabulary(self) -> None:
        with self.assertRaises(rp_server.ApiError) as caught:
            self._call({"status": ["SOMETHING_ELSE"]})
        self.assertEqual(caught.exception.status, 400)
        self.assertEqual(caught.exception.code, "bad_status")

    def test_skill_reference_cannot_escape_its_namespace(self) -> None:
        for bad in ("../etc/passwd", "a/b", "a b", "x" * 201, "skill:"):
            with self.assertRaises(rp_server.ApiError) as caught:
                self._call({"skill": [bad]})
            self.assertEqual(caught.exception.status, 400)
            self.assertEqual(caught.exception.code, "bad_skill_id")

    def test_limit_must_be_a_positive_integer_within_range(self) -> None:
        for bad in ("0", "-5", "abc", "1.5", "2001"):
            with self.assertRaises(rp_server.ApiError) as caught:
                self._call({"limit": [bad]})
            self.assertEqual(caught.exception.code, "bad_limit")

    def test_blank_limit_falls_back_to_the_default(self) -> None:
        _, runner = self._call({"limit": ["   "]})
        argv = runner.call_args[0][0]
        self.assertEqual(argv[argv.index("--limit") + 1], "200")

    def test_parameters_are_validated_before_the_cli_is_spawned(self) -> None:
        with patch.object(rp_server.subprocess, "run") as runner:
            with self.assertRaises(rp_server.ApiError):
                rp_server.handle_skill_tool_graph(None, {"status": ["NOPE"]})
        runner.assert_not_called()

    def test_cli_refusal_keeps_the_inner_code(self) -> None:
        refusal = json.dumps({"ok": False, "code": "pg_dsn_missing", "message": "no dsn"})
        with self.assertRaises(rp_server.ApiError) as caught:
            self._call(run=_completed(returncode=1, stdout=refusal))
        self.assertEqual(caught.exception.status, 502)
        self.assertEqual(caught.exception.code, "pg_dsn_missing")

    def test_route_is_registered_read_only(self) -> None:
        self.assertIn("/api/skills/graph", rp_server.API_ROUTES)
        source = (SERVER_DIR / "rp_server.py").read_text(encoding="utf-8")
        post_body = source[source.index("def do_POST(self)"):]
        self.assertNotIn('"/api/skills/graph"', post_body)


class GraphExportRouteTests(unittest.TestCase):
    """导出面：状态决定内容，参数错误先于 DSN 检查。

    用 mock.patch 而不是直接给 `self.module.os.path.isfile` 赋值——模块里的
    `os` 就是进程全局的 os，直接赋值会把整个测试进程的文件检查都改掉，
    后面的测试会静默拿到假结果。
    """

    def setUp(self):
        self.module = rp_server
        patcher = patch.object(rp_server, "BATCH_REVIEW_DSN", "postgres://fixture/db")
        patcher.start()
        self.addCleanup(patcher.stop)
        patcher = patch.object(rp_server, "GRAPH_BIN", "/fixture/rp-graph")
        patcher.start()
        self.addCleanup(patcher.stop)
        patcher = patch.object(rp_server.os.path, "isfile", return_value=True)
        patcher.start()
        self.addCleanup(patcher.stop)

    def test_limit_must_be_a_positive_integer_within_range(self):
        for bad in ("0", "-1", "abc", "1.5", str(rp_server.GRAPH_EXPORT_MAX_LIMIT + 1)):
            with self.assertRaises(rp_server.ApiError) as ctx:
                rp_server.handle_graph_export(None, {"limit": [bad]})
            self.assertEqual(ctx.exception.status, 400)
            self.assertEqual(ctx.exception.code, "bad_limit")

    def test_blank_limit_means_unspecified_not_zero(self):
        """空白 limit 走默认值。若把它当非法值拒绝，`?limit=` 这种空参数
        就会变成 400，而调用方表达的是"没指定"。"""
        seen = {}

        def fake_run(argv, **kwargs):
            seen["limit"] = argv[argv.index("--limit") + 1]
            return _completed(stdout=json.dumps({"ok": True, "objects": 0}))

        with patch.object(rp_server.subprocess, "run", side_effect=fake_run):
            payload = rp_server.handle_graph_export(None, {"limit": ["   "]})
        self.assertEqual(payload["limit"], rp_server.GRAPH_EXPORT_DEFAULT_LIMIT)
        self.assertEqual(seen["limit"], str(rp_server.GRAPH_EXPORT_DEFAULT_LIMIT))

    def test_source_rejects_characters_outside_the_namespace_alphabet(self):
        for bad in ("a b", "a/b", "a;b", "x" * 301):
            with self.assertRaises(rp_server.ApiError) as ctx:
                rp_server.handle_graph_export(None, {"source": [bad]})
            self.assertEqual(ctx.exception.status, 400)
            self.assertEqual(ctx.exception.code, "bad_source")

    def test_missing_dsn_reports_unconfigured_before_spawning(self):
        with patch.object(rp_server, "BATCH_REVIEW_DSN", ""):
            with self.assertRaises(rp_server.ApiError) as ctx:
                rp_server.handle_graph_export(None, {})
        self.assertEqual(ctx.exception.status, 503)
        self.assertEqual(ctx.exception.code, "graph_unconfigured")

    def test_missing_binary_reports_cli_unavailable(self):
        with patch.object(rp_server.os.path, "isfile", return_value=False):
            with self.assertRaises(rp_server.ApiError) as ctx:
                rp_server.handle_graph_export(None, {})
        self.assertEqual(ctx.exception.status, 503)
        self.assertEqual(ctx.exception.code, "graph_cli_unavailable")

    def test_default_limit_is_forwarded_and_envelope_is_stripped(self):
        captured = {}
        done = _completed(stdout=json.dumps({
            "ok": True, "command": "export", "objects": 0,
            "bundle_written": False, "note": "nothing approved",
        }))

        def fake_run(argv, **kwargs):
            captured["argv"] = argv
            captured["env"] = kwargs.get("env") or {}
            return done

        with patch.object(rp_server.subprocess, "run", side_effect=fake_run):
            payload = rp_server.handle_graph_export(None, {})
        self.assertTrue(payload["available"])
        self.assertEqual(payload["limit"], rp_server.GRAPH_EXPORT_DEFAULT_LIMIT)
        self.assertNotIn("ok", payload)
        self.assertNotIn("command", payload)
        argv = captured["argv"]
        self.assertEqual(argv[1], "export")
        self.assertIn("--limit", argv)
        self.assertEqual(argv[argv.index("--limit") + 1],
                         str(rp_server.GRAPH_EXPORT_DEFAULT_LIMIT))
        self.assertEqual(captured["env"]["RP_PG_DSN"], "postgres://fixture/db")

    def test_source_is_forwarded_when_present(self):
        captured = {}

        def fake_run(argv, **kwargs):
            captured["argv"] = argv
            return _completed(stdout=json.dumps({"ok": True, "objects": 0}))

        with patch.object(rp_server.subprocess, "run", side_effect=fake_run):
            rp_server.handle_graph_export(None, {"source": ["knowledge.attack-stix"]})
        argv = captured["argv"]
        self.assertEqual(argv[argv.index("--source") + 1], "knowledge.attack-stix")

    def test_cli_refusal_keeps_the_inner_code_and_message(self):
        failed = _completed(returncode=1, stdout=json.dumps({
            "ok": False, "code": "stix_interop_toolrun_failed",
            "message": "-32008: unsupported STIX export object"}))
        with patch.object(rp_server.subprocess, "run", return_value=failed):
            with self.assertRaises(rp_server.ApiError) as ctx:
                rp_server.handle_graph_export(None, {})
        self.assertEqual(ctx.exception.status, 502)
        self.assertEqual(ctx.exception.code, "stix_interop_toolrun_failed")
        self.assertIn("unsupported STIX export object", ctx.exception.message)

    def test_timeout_and_spawn_failure_are_distinguished(self):
        with patch.object(rp_server.subprocess, "run",
                          side_effect=rp_server.subprocess.TimeoutExpired("rp-graph", 1)):
            with self.assertRaises(rp_server.ApiError) as ctx:
                rp_server.handle_graph_export(None, {})
        self.assertEqual(ctx.exception.status, 504)
        self.assertEqual(ctx.exception.code, "graph_export_timeout")

        with patch.object(rp_server.subprocess, "run", side_effect=OSError("no such file")):
            with self.assertRaises(rp_server.ApiError) as ctx:
                rp_server.handle_graph_export(None, {})
        self.assertEqual(ctx.exception.status, 502)
        self.assertEqual(ctx.exception.code, "graph_export_spawn_failed")

    def test_export_route_is_registered(self):
        self.assertIn("/api/graph/export", rp_server.API_ROUTES)


if __name__ == "__main__":
    unittest.main()


class GraphReviewWriteTests(unittest.TestCase):
    """Review decisions must be attributable and must not fabricate assessment values."""

    def _call(self, fn, *args, body=None, run=None, **kwargs):
        body = body if body is not None else {}
        defaults = dict(dsn="postgres://u:p@127.0.0.1:1/db", bin_exists=True,
                        run=run or _completed(stdout=json.dumps({"ok": True, "relation_id": "krel-1"})))
        defaults.update(kwargs)
        with (
            patch.object(rp_server, "BATCH_REVIEW_DSN", defaults["dsn"]),
            patch.object(rp_server, "GRAPH_REVIEW_BIN", "/stub/rp-graph-review"),
            patch.object(rp_server.os.path, "isfile", return_value=defaults["bin_exists"]),
            patch.object(rp_server.subprocess, "run", return_value=defaults["run"]) as runner,
        ):
            return fn(*args, body), runner

    # --- identity -------------------------------------------------------
    def test_reviewer_and_reason_are_both_required(self) -> None:
        for body, code in [
            ({}, "reviewer_required"),
            ({"reviewer": "   ", "reason": "x"}, "reviewer_required"),
            ({"reviewer": "user:emo"}, "reason_required"),
            ({"reviewer": "user:emo", "reason": "  "}, "reason_required"),
        ]:
            with self.subTest(body=body):
                with self.assertRaises(rp_server.ApiError) as caught:
                    self._call(rp_server.graph_decide_relation, "krel-1", "approve", body=body)
                self.assertEqual(caught.exception.code, code)

    def test_reviewer_pattern_is_bounded(self) -> None:
        with self.assertRaises(rp_server.ApiError) as caught:
            self._call(rp_server.graph_decide_relation, "krel-1", "approve",
                       body={"reviewer": "a b", "reason": "x"})
        self.assertEqual(caught.exception.code, "bad_reviewer")

    def test_overlong_reason_is_rejected(self) -> None:
        with self.assertRaises(rp_server.ApiError) as caught:
            self._call(rp_server.graph_decide_relation, "krel-1", "approve",
                       body={"reviewer": "user:emo", "reason": "x" * 513})
        self.assertEqual(caught.exception.code, "bad_reason")

    # --- relation decisions ---------------------------------------------
    def test_relation_ids_are_validated_before_the_cli(self) -> None:
        for bad in ["krel-", "rn-abc", "../krel-1", "krel-1/extra"]:
            with self.subTest(relation_id=bad):
                with self.assertRaises(rp_server.ApiError) as caught:
                    self._call(rp_server.graph_decide_relation, bad, "approve",
                               body={"reviewer": "user:emo", "reason": "x"})
                self.assertEqual(caught.exception.code, "bad_relation_id")

    def test_unknown_relation_verb_is_404(self) -> None:
        with self.assertRaises(rp_server.ApiError) as caught:
            self._call(rp_server.graph_decide_relation, "krel-1", "quarantine",
                       body={"reviewer": "user:emo", "reason": "x"})
        self.assertEqual(caught.exception.status, 404)

    def test_approve_relation_forwards_identity_to_the_cli(self) -> None:
        payload, runner = self._call(
            rp_server.graph_decide_relation, "krel-1", "approve",
            body={"reviewer": "user:emo", "reason": "MITRE ATT&CK DETECTS edge"},
        )
        argv = runner.call_args[0][0]
        self.assertEqual(argv[1], "approve-relation")
        self.assertIn("krel-1", argv)
        self.assertIn("user:emo", argv)
        self.assertIn("MITRE ATT&CK DETECTS edge", argv)
        self.assertEqual(payload["source_system"], "rp-graph-review")
        self.assertNotIn("ok", payload)

    def test_engine_refusal_keeps_its_own_code_and_is_422(self) -> None:
        refusal = json.dumps({
            "ok": False, "code": "review_failed",
            "message": "invalid: relation approval requires at least one current, hashed Evidence source",
        })
        with self.assertRaises(rp_server.ApiError) as caught:
            self._call(rp_server.graph_decide_relation, "krel-1", "approve",
                       body={"reviewer": "user:emo", "reason": "x"},
                       run=_completed(returncode=1, stdout=refusal))
        self.assertEqual(caught.exception.status, 422)
        self.assertEqual(caught.exception.code, "review_failed")
        self.assertIn("hashed Evidence source", caught.exception.message)

    # --- source decisions -----------------------------------------------
    def test_approve_source_requires_trust_class_and_license_status(self) -> None:
        with self.assertRaises(rp_server.ApiError) as caught:
            self._call(rp_server.graph_decide_source, "kesrc-1", "approve",
                       body={"reviewer": "user:emo", "reason": "x"})
        self.assertEqual(caught.exception.code, "trust_class_required")

        with self.assertRaises(rp_server.ApiError) as caught:
            self._call(rp_server.graph_decide_source, "kesrc-1", "approve",
                       body={"reviewer": "user:emo", "reason": "x",
                             "trust_class": "OFFICIAL_PRIMARY"})
        self.assertEqual(caught.exception.code, "license_status_required")

    def test_reject_source_also_requires_an_explicit_license_status(self) -> None:
        # Defaulting to UNKNOWN here would overwrite a previously verified
        # license status on the assessment row.
        with self.assertRaises(rp_server.ApiError) as caught:
            self._call(rp_server.graph_decide_source, "kesrc-1", "reject",
                       body={"reviewer": "user:emo", "reason": "wrong snapshot"})
        self.assertEqual(caught.exception.code, "license_status_required")

    def test_vocabulary_is_closed(self) -> None:
        with self.assertRaises(rp_server.ApiError) as caught:
            self._call(rp_server.graph_decide_source, "kesrc-1", "approve",
                       body={"reviewer": "user:emo", "reason": "x",
                             "trust_class": "TOTALLY_TRUSTED",
                             "license_status": "VERIFIED"})
        self.assertEqual(caught.exception.code, "bad_trust_class")

        with self.assertRaises(rp_server.ApiError) as caught:
            self._call(rp_server.graph_decide_source, "kesrc-1", "reject",
                       body={"reviewer": "user:emo", "reason": "x",
                             "license_status": "MAYBE"})
        self.assertEqual(caught.exception.code, "bad_license_status")

    def test_approve_source_forwards_all_four_flags(self) -> None:
        payload, runner = self._call(
            rp_server.graph_decide_source, "kesrc-1", "approve",
            body={"reviewer": "user:emo", "reason": "LICENSE.txt verified",
                  "trust_class": "official_primary",
                  "license": "MITRE-ATTACK-License",
                  "license_status": "verified"},
        )
        argv = runner.call_args[0][0]
        self.assertEqual(argv[1], "approve-source")
        self.assertIn("--status", argv)
        self.assertIn("APPROVED", argv)
        self.assertIn("OFFICIAL_PRIMARY", argv)
        self.assertIn("MITRE-ATTACK-License", argv)
        self.assertIn("VERIFIED", argv)
        self.assertEqual(payload["source_system"], "rp-graph-review")

    def test_relation_type_vocabulary_matches_the_database_constraint(self) -> None:
        source = (SERVER_DIR.parent.parent / "migrations_pg/V0021__stix_relation_types.sql")
        chained = (SERVER_DIR.parent.parent / "migrations_pg/V0019__skill_workflow_verification_graph.sql")
        text = source.read_text(encoding="utf-8") + chained.read_text(encoding="utf-8")
        for value in sorted(rp_server.GRAPH_RELATION_TYPES):
            with self.subTest(relation_type=value):
                self.assertIn(f"'{value}'", text)


class FeedbackCandidateRouteTests(unittest.TestCase):
    """Report ingestion produces kfc-* candidates; before this face nothing but
    `rp-kc feedback-list` could see them, so the knowledge loop was broken in the
    browser."""

    def _call(self, fn, *args, params=None, body=None, run=None, **kwargs):
        defaults = dict(dsn="postgres://u:p@127.0.0.1:1/db", bin_exists=True,
                        run=run or _completed(stdout=json.dumps(
                            {"count": 0, "items": [], "workspace_id": "default"})))
        defaults.update(kwargs)
        with (
            patch.object(rp_server, "BATCH_REVIEW_DSN", defaults["dsn"]),
            patch.object(rp_server, "KC_BIN", "/stub/rp-kc"),
            patch.object(rp_server.os.path, "isfile", return_value=defaults["bin_exists"]),
            patch.object(rp_server.subprocess, "run", return_value=defaults["run"]) as runner,
        ):
            if body is not None:
                return fn(*args, body=body), runner
            return fn(None, params or {}, *args), runner

    def test_list_defaults_to_the_default_workspace(self) -> None:
        payload, runner = self._call(rp_server.handle_feedback_candidates)
        argv = runner.call_args[0][0]
        self.assertEqual(argv[1], "feedback-list")
        self.assertIn("--workspace", argv)
        self.assertEqual(argv[argv.index("--workspace") + 1], "default")
        self.assertTrue(payload["available"])

    def test_list_status_filter_is_closed_vocabulary(self) -> None:
        with self.assertRaises(rp_server.ApiError) as caught:
            self._call(rp_server.handle_feedback_candidates, params={"status": ["MAYBE"]})
        self.assertEqual(caught.exception.code, "bad_status")

    def test_list_forwards_a_valid_status(self) -> None:
        _, runner = self._call(rp_server.handle_feedback_candidates,
                               params={"status": ["pending_review"], "limit": ["7"]})
        argv = runner.call_args[0][0]
        self.assertEqual(argv[argv.index("--status") + 1], "PENDING_REVIEW")
        self.assertEqual(argv[argv.index("--limit") + 1], "7")

    def test_workspace_is_pattern_bounded(self) -> None:
        with self.assertRaises(rp_server.ApiError) as caught:
            self._call(rp_server.handle_feedback_candidates,
                       params={"workspace_id": ["ws with space"]})
        self.assertEqual(caught.exception.code, "bad_workspace_id")

    def test_detail_requires_a_kfc_id(self) -> None:
        for bad in ["ingc-1", "kfc-", "../kfc-1"]:
            with self.subTest(candidate=bad):
                with self.assertRaises(rp_server.ApiError) as caught:
                    self._call(rp_server.handle_feedback_candidate_detail, bad)
                self.assertEqual(caught.exception.code, "bad_feedback_candidate_id")

    def test_detail_forwards_show_verb(self) -> None:
        _, runner = self._call(rp_server.handle_feedback_candidate_detail, "kfc-1")
        argv = runner.call_args[0][0]
        self.assertEqual(argv[1], "feedback-show")
        self.assertIn("kfc-1", argv)

    def test_promote_requires_reviewer_and_reason(self) -> None:
        for body, code in [({}, "reviewer_required"),
                           ({"reviewer": "u"}, "reason_required")]:
            with self.subTest(body=body):
                with self.assertRaises(rp_server.ApiError) as caught:
                    self._call(rp_server.feedback_decide, "kfc-1", "promote", body=body)
                self.assertEqual(caught.exception.code, code)

    def test_promote_forwards_the_decision(self) -> None:
        payload, runner = self._call(
            rp_server.feedback_decide, "kfc-1", "promote",
            body={"reviewer": "user:emo", "reason": "finding backed by hashed evidence",
                  "workspace_id": "ws-a"},
        )
        argv = runner.call_args[0][0]
        self.assertEqual(argv[1], "feedback-promote")
        self.assertIn("kfc-1", argv)
        self.assertIn("ws-a", argv)
        self.assertIn("user:emo", argv)
        self.assertEqual(payload["workspace_id"], "ws-a")

    def test_unknown_verb_is_404(self) -> None:
        with self.assertRaises(rp_server.ApiError) as caught:
            self._call(rp_server.feedback_decide, "kfc-1", "publish",
                       body={"reviewer": "u", "reason": "r"})
        self.assertEqual(caught.exception.status, 404)

    def test_cli_refusal_is_422_and_a_missing_candidate_is_404(self) -> None:
        with self.assertRaises(rp_server.ApiError) as caught:
            self._call(rp_server.feedback_decide, "kfc-1", "promote",
                       body={"reviewer": "u", "reason": "r"},
                       run=_completed(returncode=1, stderr='{"error":"candidate not found: kfc-1"}'))
        self.assertEqual(caught.exception.status, 404)
        self.assertEqual(caught.exception.code, "feedback_candidate_not_found")

        with self.assertRaises(rp_server.ApiError) as caught:
            self._call(rp_server.feedback_decide, "kfc-1", "promote",
                       body={"reviewer": "u", "reason": "r"},
                       run=_completed(returncode=1, stderr='{"error":"reviewer and reason are required"}'))
        self.assertEqual(caught.exception.status, 422)
        self.assertEqual(caught.exception.code, "feedback_failed")

    def test_read_and_write_routes_are_registered(self) -> None:
        self.assertIn("/api/feedback-candidates", rp_server.API_ROUTES)
        source = (SERVER_DIR / "rp_server.py").read_text(encoding="utf-8")
        post_body = source[source.index("def do_POST(self)"):]
        self.assertIn("/api/feedback-candidates/", post_body)


class KnowledgeCardReviewTests(unittest.TestCase):
    """The card that a report closes out on still needs a review face, otherwise
    `rp-kc review` is the only way to move it into research context."""

    def _call(self, fn, *args, params=None, body=None, run=None, **kwargs):
        defaults = dict(dsn="postgres://u:p@127.0.0.1:1/db", bin_exists=True,
                        run=run or _completed(stdout=json.dumps({"items": []})))
        defaults.update(kwargs)
        with (
            patch.object(rp_server, "BATCH_REVIEW_DSN", defaults["dsn"]),
            patch.object(rp_server, "KC_BIN", "/stub/rp-kc"),
            patch.object(rp_server.os.path, "isfile", return_value=defaults["bin_exists"]),
            patch.object(rp_server.subprocess, "run", return_value=defaults["run"]) as runner,
        ):
            if body is not None:
                return fn(*args, body=body), runner
            return fn(None, params or {}, *args), runner

    def test_list_counts_items(self) -> None:
        payload, _ = self._call(
            rp_server.handle_knowledge_cards,
            run=_completed(stdout=json.dumps({"items": [{"knowledge_id": "kc-1"}]})),
        )
        self.assertEqual(payload["count"], 1)
        self.assertTrue(payload["available"])

    def test_list_status_vocabulary_is_closed(self) -> None:
        with self.assertRaises(rp_server.ApiError) as caught:
            self._call(rp_server.handle_knowledge_cards, params={"status": ["PUBLISHED"]})
        self.assertEqual(caught.exception.code, "bad_status")

    def test_list_forwards_status(self) -> None:
        _, runner = self._call(rp_server.handle_knowledge_cards,
                               params={"status": ["candidate"], "workspace_id": ["ws-a"]})
        argv = runner.call_args[0][0]
        self.assertEqual(argv[1], "list")
        self.assertEqual(argv[argv.index("--status") + 1], "CANDIDATE")
        self.assertEqual(argv[argv.index("--workspace") + 1], "ws-a")

    def test_detail_requires_a_kc_id(self) -> None:
        for bad in ["kfc-1", "kc-", "../kc-1"]:
            with self.subTest(card=bad):
                with self.assertRaises(rp_server.ApiError) as caught:
                    self._call(rp_server.handle_knowledge_card_detail, bad)
                self.assertEqual(caught.exception.code, "bad_knowledge_id")

    def test_decision_requires_identity(self) -> None:
        with self.assertRaises(rp_server.ApiError) as caught:
            self._call(rp_server.card_decide, "kc-1", "approve", body={})
        self.assertEqual(caught.exception.code, "reviewer_required")

    def test_approve_forwards_the_review_verb(self) -> None:
        payload, runner = self._call(
            rp_server.card_decide, "kc-1", "approve",
            body={"reviewer": "user:emo", "reason": "evidence checked", "workspace_id": "ws-a"},
        )
        argv = runner.call_args[0][0]
        self.assertEqual(argv[1], "review")
        self.assertIn("--decision", argv)
        self.assertEqual(argv[argv.index("--decision") + 1], "approve")
        self.assertIn("kc-1", argv)
        self.assertEqual(payload["workspace_id"], "ws-a")

    def test_decision_vocabulary_is_closed(self) -> None:
        with self.assertRaises(rp_server.ApiError) as caught:
            self._call(rp_server.card_decide, "kc-1", "publish",
                       body={"reviewer": "u", "reason": "r"})
        self.assertEqual(caught.exception.status, 404)

    def test_engine_refusal_keeps_its_message(self) -> None:
        refusal = {"error": {"code": "invalid",
                             "message": "approve blocked: hard risk flag present"}}
        with self.assertRaises(rp_server.ApiError) as caught:
            self._call(rp_server.card_decide, "kc-1", "approve",
                       body={"reviewer": "u", "reason": "r"},
                       run=_completed(returncode=1, stdout=json.dumps(refusal)))
        self.assertEqual(caught.exception.status, 422)
        self.assertEqual(caught.exception.code, "invalid")
        self.assertIn("hard risk flag", caught.exception.message)

    def test_routes_are_registered(self) -> None:
        self.assertIn("/api/knowledge-cards", rp_server.API_ROUTES)
        source = (SERVER_DIR / "rp_server.py").read_text(encoding="utf-8")
        self.assertIn("/api/knowledge-cards/", source[source.index("def do_POST(self)"):])

class SkillCatalogTests(unittest.TestCase):
    """Skill 目录读面：125 条技能此前在 Web 上完全没有入口。"""

    def _conn(self, rows=None, columns=("skill_id", "name", "version", "roles",
                                       "description", "when_to_use", "enabled",
                                       "governance", "lifecycle", "source_system",
                                       "created_at", "updated_at")):
        conn = sqlite3.connect(":memory:")
        # query_one/query_all 用 dict(row)，行工厂必须是 Row
        conn.row_factory = sqlite3.Row
        cols = ", ".join(columns)
        conn.execute(f"CREATE TABLE skill ({cols})")
        for row in rows or []:
            placeholders = ", ".join("?" for _ in columns)
            conn.execute(f"INSERT INTO skill VALUES ({placeholders})", row)
        return conn

    def _row(self, skill_id="active-scan", roles="recon", governance="ACTIVE"):
        return (skill_id, skill_id, None, roles, "desc", "when", 1,
                governance, None, "rtis-skills", "2026-01-01", "2026-01-01")

    def test_roles_are_split_on_commas_not_parsed_as_json(self) -> None:
        conn = self._conn([self._row(roles="recon,exploit")])
        payload = rp_server.handle_skills(conn, {"skill_id": ["active-scan"]})
        self.assertEqual(payload["skill"]["roles"], ["recon", "exploit"])
        self.assertEqual(payload["skill"]["enabled"], True)

    def test_a_single_role_is_still_a_list(self) -> None:
        conn = self._conn([self._row(roles="recon")])
        payload = rp_server.handle_skills(conn, {"skill_id": ["active-scan"]})
        self.assertEqual(payload["skill"]["roles"], ["recon"])

    def test_blank_role_fragments_are_dropped(self) -> None:
        conn = self._conn([self._row(roles="recon, ,exploit")])
        payload = rp_server.handle_skills(conn, {"skill_id": ["active-scan"]})
        self.assertEqual(payload["skill"]["roles"], ["recon", "exploit"])

    def test_role_filter_uses_comma_boundaries(self) -> None:
        conn = self._conn([self._row("a", "recon"), self._row("b", "recon-followup"),
                           self._row("c", "exploit,recon"), self._row("d", "exploit")])
        payload = rp_server.handle_skills(conn, {"role": ["recon"]})
        ids = sorted(item["skill_id"] for item in payload["items"])
        self.assertEqual(ids, ["a", "c"], "裸子串匹配会把 recon-followup 也算进来")

    def test_governance_vocabulary_is_closed(self) -> None:
        conn = self._conn([self._row()])
        with self.assertRaises(rp_server.ApiError) as caught:
            rp_server.handle_skills(conn, {"governance": ["PUBLISHED"]})
        self.assertEqual(caught.exception.code, "bad_governance")

    def test_keyword_searches_description_and_when_to_use(self) -> None:
        conn = self._conn([self._row("a"), self._row("b")])
        conn.execute("UPDATE skill SET when_to_use = 'port scanning' WHERE skill_id = 'b'")
        payload = rp_server.handle_skills(conn, {"q": ["scanning"]})
        self.assertEqual([i["skill_id"] for i in payload["items"]], ["b"])

    def test_empty_result_explains_itself(self) -> None:
        conn = self._conn([self._row()])
        payload = rp_server.handle_skills(conn, {"q": ["nothing-matches"]})
        self.assertEqual(payload["total"], 0)
        self.assertIn("message", payload)

    def test_missing_table_reports_the_real_reason(self) -> None:
        conn = sqlite3.connect(":memory:")
        conn.row_factory = sqlite3.Row
        with patch.object(rp_server, "AUX_DB_PATH", None):
            payload = rp_server.handle_skills(conn, {})
        self.assertFalse(payload["available"])
        self.assertEqual(payload["reason"], "aux_db_not_configured")

    def test_body_path_must_stay_inside_the_skill_root(self) -> None:
        with patch.object(rp_server, "SKILL_BODY_ROOT", "/srv/skills"):
            with self.assertRaises(rp_server.ApiError) as caught:
                rp_server._skill_body_path("/etc/passwd")
        self.assertEqual(caught.exception.code, "bad_skill_body_ref")

    def test_body_path_rejects_relative_escapes(self) -> None:
        with patch.object(rp_server, "SKILL_BODY_ROOT", "/srv/skills"):
            with self.assertRaises(rp_server.ApiError) as caught:
                rp_server._skill_body_path("../../etc/passwd")
        self.assertEqual(caught.exception.code, "bad_skill_body_ref")

    def test_body_endpoint_rejects_a_malformed_id(self) -> None:
        for bad in ["../x", "a/b", "a" * 200]:
            with self.subTest(skill=bad):
                with self.assertRaises(rp_server.ApiError) as caught:
                    rp_server.get_skill_body(bad)
                self.assertEqual(caught.exception.code, "bad_skill_id")

    def test_skill_routes_are_registered(self) -> None:
        self.assertIn("/api/skills", rp_server.API_ROUTES)
        source = (SERVER_DIR / "rp_server.py").read_text(encoding="utf-8")
        self.assertIn('"/api/skills/"', source, "动态详情/正文分支必须存在")
        self.assertIn('endswith("/body")', source)

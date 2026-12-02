from __future__ import annotations

import importlib.util
import json
import sqlite3
import unittest
from pathlib import Path
from types import SimpleNamespace
from unittest.mock import patch

SERVER_DIR = Path(__file__).resolve().parent
SPEC = importlib.util.spec_from_file_location(
    "rp_server_research_task_create_test", SERVER_DIR / "rp_server.py"
)
assert SPEC and SPEC.loader
rp_server = importlib.util.module_from_spec(SPEC)
SPEC.loader.exec_module(rp_server)


TASK_ID = "rtis-20261202-002000-0001"
TASK_DOCUMENT = {
    "task": {
        "id": TASK_ID,
        "title": "Authorized local review",
        "objective": "Review the local test service",
        "target": "localhost",
        "task_type": "recon",
        "status": "CREATED",
        "status_history": [{"at": "2026-12-02T00:20:00+08:00", "state": "CREATED"}],
        "created_at": "2026-12-02T00:20:00+08:00",
        "updated_at": "2026-12-02T00:20:00+08:00",
    },
    "authorization": {
        "status": "declared",
        "authorized_assets": ["localhost"],
        "excluded_assets": [],
    },
}


def memory_tasks_db() -> sqlite3.Connection:
    conn = sqlite3.connect(":memory:")
    conn.row_factory = sqlite3.Row
    conn.execute(
        "CREATE TABLE research_task (task_id TEXT PRIMARY KEY, title TEXT, objective TEXT, "
        "target TEXT, task_type TEXT, state TEXT, source_file TEXT, source_system TEXT, "
        "created_at TEXT, updated_at TEXT, status_history TEXT)"
    )
    conn.execute(
        "INSERT INTO research_task VALUES (?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?)",
        (
            "rtis-imported-1",
            "Imported task",
            "Imported objective",
            "example.test",
            "recon",
            "CREATED",
            "task.json",
            "rtis-tasks",
            "2026-12-01",
            "2026-12-01",
            "[]",
        ),
    )
    conn.commit()
    return conn


class ResearchTaskCreateTests(unittest.TestCase):
    def test_creates_through_rtis_and_returns_the_source_task(self) -> None:
        expected = {"ok": True, "task_id": TASK_ID, "status": "CREATED", "task": TASK_DOCUMENT}
        with patch.object(rp_server, "_rtis_json", return_value=expected) as invoke:
            result = rp_server.research_task_create(
                {
                    "objective": " Review the local test service ",
                    "target": " localhost ",
                    "task_type": "recon",
                    "authorized_assets": ["localhost"],
                    "excluded_assets": [],
                }
            )

        self.assertEqual(result["item"]["task_id"], TASK_ID)
        self.assertEqual(result["item"]["state"], "CREATED")
        self.assertEqual(result["source"], "rtis")
        args = invoke.call_args.args[0]
        self.assertEqual(
            args,
            [
                "task",
                "new",
                "--objective",
                "Review the local test service",
                "--type",
                "recon",
                "--target",
                "localhost",
                "--authorized",
                "localhost",
            ],
        )

    def test_rejects_bad_task_fields_and_conflicting_scope_before_cli(self) -> None:
        invalid = [
            {},
            {"objective": ""},
            {"objective": 12},
            {"objective": "x", "task_type": []},
            {"objective": "x", "target": 7},
            {"objective": "x", "authorized_assets": "localhost"},
            {"objective": "x", "authorized_assets": ["a,b"]},
            {"objective": "x", "authorized_assets": ["localhost"], "excluded_assets": ["localhost"]},
            {"objective": "x", "unknown": True},
            {"objective": "x" * 2001},
        ]
        for body in invalid:
            with self.subTest(body=body):
                with patch.object(rp_server, "_rtis_json") as invoke:
                    with self.assertRaises(rp_server.ApiError) as caught:
                        rp_server.research_task_create(body)
                self.assertEqual(caught.exception.status, 400)
                invoke.assert_not_called()

    def test_rejects_invalid_rtis_create_result(self) -> None:
        with patch.object(
            rp_server,
            "_rtis_json",
            return_value={"ok": True, "task_id": "unexpected", "status": "CREATED", "task": {}},
        ):
            with self.assertRaises(rp_server.ApiError) as caught:
                rp_server.research_task_create({"objective": "Test"})
        self.assertEqual(caught.exception.code, "rtis_task_create_bad_result")

    def test_list_merges_live_rtis_tasks_without_writing_the_imported_mirror(self) -> None:
        conn = memory_tasks_db()
        self.addCleanup(conn.close)
        live = {
            "ok": True,
            "count": 1,
            "tasks": [
                {
                    "task_id": TASK_ID,
                    "title": "Live task",
                    "objective": "Objective from RTIS",
                    "target": "localhost",
                    "task_type": "vuln",
                    "status": "CREATED",
                    "status_history": [],
                    "created_at": "2026-12-02",
                    "updated_at": "2026-12-02",
                }
            ],
        }
        with patch.object(rp_server, "_rtis_json", return_value=live) as invoke:
            result = rp_server.handle_tasks(conn, {"limit": ["20"]})

        self.assertEqual(result["total"], 2)
        self.assertEqual(result["by_type"]["recon"], 1)
        self.assertEqual(result["by_type"]["vuln"], 1)
        self.assertEqual([row["task_id"] for row in result["items"]][0], TASK_ID)
        self.assertEqual(result["items"][0]["objective"], "Objective from RTIS")
        self.assertEqual(invoke.call_args.args[0], ["task", "list", "--limit", "1000"])
        self.assertEqual(conn.execute("SELECT COUNT(*) FROM research_task").fetchone()[0], 1)

    def test_detail_reads_live_rtis_task_then_falls_back_to_imported_mirror(self) -> None:
        conn = memory_tasks_db()
        self.addCleanup(conn.close)
        with patch.object(
            rp_server,
            "_rtis_json",
            return_value={"ok": True, "task": TASK_DOCUMENT},
        ) as invoke:
            live = rp_server.handle_tasks(conn, {"task_id": [TASK_ID]})
        self.assertEqual(live["source"], "rtis")
        self.assertEqual(live["item"]["task_id"], TASK_ID)
        self.assertEqual(invoke.call_args.args[0], ["task", "show", TASK_ID])

        with patch.object(
            rp_server,
            "_rtis_json",
            side_effect=rp_server.ApiError(404, "no_task", "not present in RTIS"),
        ):
            imported = rp_server.handle_tasks(conn, {"task_id": ["rtis-imported-1"]})
        self.assertEqual(imported["source"], "imported-mirror")
        self.assertEqual(imported["item"]["task_id"], "rtis-imported-1")

    def test_rtis_subprocess_receives_configured_source_root(self) -> None:
        completed = SimpleNamespace(
            returncode=0,
            stdout=json.dumps({"ok": True, "count": 0, "tasks": []}),
            stderr="",
        )
        with (
            patch.object(rp_server, "RTIS_ROOT", "/tmp/rip-rtis-test"),
            patch.object(rp_server.subprocess, "run", return_value=completed) as invoke,
        ):
            rp_server._rtis_json(["task", "list", "--limit", "10"])
        self.assertEqual(invoke.call_args.kwargs["env"]["RTIS_ROOT"], "/tmp/rip-rtis-test")
        self.assertEqual(invoke.call_args.kwargs["cwd"], rp_server.REPO_ROOT)


if __name__ == "__main__":
    unittest.main()

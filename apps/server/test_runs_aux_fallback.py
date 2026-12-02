from __future__ import annotations

import importlib.util
import sqlite3
import unittest
from pathlib import Path

SERVER_DIR = Path(__file__).resolve().parent
SPEC = importlib.util.spec_from_file_location("rp_server_runs_aux_fallback_test", SERVER_DIR / "rp_server.py")
assert SPEC and SPEC.loader
rp_server = importlib.util.module_from_spec(SPEC)
SPEC.loader.exec_module(rp_server)


TOOL_RUN_SCHEMA = """
CREATE TABLE {schema}.tool_run (
    run_id TEXT PRIMARY KEY,
    tool_id TEXT NOT NULL,
    tool_version TEXT,
    task_id TEXT,
    workspace_id TEXT NOT NULL,
    status TEXT NOT NULL,
    error_category TEXT,
    duration_ms INTEGER,
    created_at TEXT NOT NULL,
    started_at TEXT,
    finished_at TEXT,
    updated_at TEXT,
    trace_id TEXT,
    caller_id TEXT,
    submit_key TEXT,
    input_refs_json TEXT,
    permission_ctx TEXT,
    budget_json TEXT,
    error_json TEXT,
    usage_json TEXT,
    environment_json TEXT,
    replay_json TEXT
)
"""


def insert_run(conn: sqlite3.Connection, schema: str, run_id: str, tool_id: str, created_at: str) -> None:
    conn.execute(
        f"INSERT INTO {schema}.tool_run "
        "(run_id,tool_id,workspace_id,status,created_at,updated_at,trace_id,caller_id) "
        "VALUES (?,?,?,'SUCCEEDED',?,?,?,?)",
        (run_id, tool_id, "ws-workflow", created_at, created_at, "wfr-parent", "caller-test"),
    )


class RunsAuxFallbackTests(unittest.TestCase):
    def setUp(self) -> None:
        self.conn = sqlite3.connect(":memory:")
        self.conn.row_factory = sqlite3.Row
        self.conn.execute("ATTACH DATABASE ':memory:' AS aux")
        self.conn.executescript(TOOL_RUN_SCHEMA.format(schema="main"))
        self.conn.executescript(TOOL_RUN_SCHEMA.format(schema="aux"))

    def tearDown(self) -> None:
        self.conn.close()

    def test_detail_finds_aux_tool_run_when_main_has_an_empty_table(self) -> None:
        insert_run(self.conn, "aux", "rn-aux-001", "rip.kb.keyword_search", "2026-12-01T00:00:00Z")

        result = rp_server.handle_runs(self.conn, {"run_id": ["rn-aux-001"]})

        self.assertTrue(result["available"])
        self.assertEqual(result["source"], "aux")
        self.assertEqual(result["run"]["run_id"], "rn-aux-001")
        self.assertEqual(result["run"]["tool_id"], "rip.kb.keyword_search")
        self.assertEqual(result["run"]["status"], "SUCCEEDED")

    def test_list_merges_main_and_aux_runs_without_duplicate_ids(self) -> None:
        insert_run(self.conn, "main", "rn-main-001", "main.tool", "2026-12-01T00:00:01Z")
        insert_run(self.conn, "aux", "rn-aux-001", "rip.kb.keyword_search", "2026-12-01T00:00:02Z")
        insert_run(self.conn, "aux", "rn-main-001", "duplicate.copy", "2026-12-01T00:00:03Z")

        result = rp_server.handle_runs(self.conn, {"limit": ["10"]})

        self.assertEqual(result["source"], "main+aux")
        self.assertEqual(result["total"], 2)
        self.assertEqual(result["returned"], 2)
        self.assertEqual(
            {row["run_id"] for row in result["items"]},
            {"rn-main-001", "rn-aux-001"},
        )
        # Main is authoritative when an ID exists in both stores.
        main_row = next(row for row in result["items"] if row["run_id"] == "rn-main-001")
        self.assertEqual(main_row["tool_id"], "main.tool")

    def test_caller_filter_ignores_legacy_store_without_caller_column(self) -> None:
        self.conn.execute("ALTER TABLE main.tool_run RENAME TO tool_run_old")
        self.conn.executescript(
            """
            CREATE TABLE main.tool_run (
                run_id TEXT PRIMARY KEY, tool_id TEXT, tool_version TEXT, task_id TEXT,
                workspace_id TEXT, status TEXT, error_category TEXT, duration_ms INTEGER,
                created_at TEXT, started_at TEXT, finished_at TEXT, updated_at TEXT,
                trace_id TEXT
            )
            """
        )
        insert_run(self.conn, "aux", "rn-aux-001", "rip.kb.keyword_search", "2026-12-01T00:00:02Z")

        result = rp_server.handle_runs(self.conn, {"caller": ["caller-test"], "limit": ["10"]})

        self.assertEqual(result["source"], "aux")
        self.assertEqual(result["total"], 1)
        self.assertEqual(result["items"][0]["run_id"], "rn-aux-001")


if __name__ == "__main__":
    unittest.main()

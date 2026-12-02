from __future__ import annotations

import importlib.util
import sqlite3
import tempfile
import unittest
from pathlib import Path
from unittest.mock import patch

SERVER_DIR = Path(__file__).resolve().parent
SPEC = importlib.util.spec_from_file_location("rp_server_tool_evidence_test", SERVER_DIR / "rp_server.py")
assert SPEC and SPEC.loader
rp_server = importlib.util.module_from_spec(SPEC)
SPEC.loader.exec_module(rp_server)


EVIDENCE_SCHEMA = """
CREATE TABLE evidence (
    evidence_id TEXT PRIMARY KEY,
    evidence_type TEXT NOT NULL,
    storage_ref TEXT,
    content_hash TEXT,
    captured_at TEXT,
    captured_by TEXT,
    task_ref TEXT,
    permission_level TEXT,
    sensitivity TEXT,
    lifecycle TEXT,
    governance TEXT NOT NULL DEFAULT 'ACTIVE',
    source_system TEXT,
    source_pk TEXT,
    created_at TEXT NOT NULL,
    updated_at TEXT NOT NULL,
    schema_version INTEGER NOT NULL DEFAULT 1,
    trace_id TEXT
);
"""


class ToolEvidenceDetailTests(unittest.TestCase):
    def test_reads_tool_evidence_from_aux_with_hash_and_run_provenance(self) -> None:
        with tempfile.TemporaryDirectory() as temp_dir:
            main_db = Path(temp_dir) / "main.db"
            aux_db = Path(temp_dir) / "aux.db"
            for path in (main_db, aux_db):
                conn = sqlite3.connect(path)
                conn.executescript(EVIDENCE_SCHEMA)
                conn.commit()
                conn.close()
            content_hash = "a" * 64
            conn = sqlite3.connect(aux_db)
            conn.execute(
                """INSERT INTO evidence(
                    evidence_id, evidence_type, storage_ref, content_hash,
                    captured_at, captured_by, permission_level, sensitivity,
                    lifecycle, governance, source_system, source_pk,
                    created_at, updated_at, schema_version, trace_id
                ) VALUES (?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?)""",
                (
                    "ev-toolrun-test", "tool_result", "evidence://ev-toolrun-test",
                    content_hash, "2026-12-01T06:00:00.000Z", "caller-p6",
                    "T0", "internal", "ACTIVE", "ACTIVE", "tool-engine",
                    "rn-toolrun-test", "2026-12-01T06:00:00.000Z",
                    "2026-12-01T06:00:00.000Z", 1, "tr-toolrun-test",
                ),
            )
            conn.commit()
            conn.close()

            with (
                patch.object(rp_server, "DB_PATH", str(main_db)),
                patch.object(rp_server, "AUX_DB_PATH", str(aux_db)),
            ):
                result = rp_server.handle_research_evidence_detail("ev-toolrun-test")

        self.assertTrue(result["available"])
        self.assertEqual(result["source"], "aux")
        self.assertEqual(result["evidence"]["content_hash"], content_hash)
        self.assertEqual(result["evidence"]["source_pk"], "rn-toolrun-test")
        self.assertEqual(result["evidence"]["trace_id"], "tr-toolrun-test")
        self.assertEqual(result["run_id"], "rn-toolrun-test")
        self.assertFalse(result["payload_available"])

    def test_missing_tool_evidence_returns_404(self) -> None:
        with tempfile.TemporaryDirectory() as temp_dir:
            main_db = Path(temp_dir) / "main.db"
            aux_db = Path(temp_dir) / "aux.db"
            for path in (main_db, aux_db):
                conn = sqlite3.connect(path)
                conn.executescript(EVIDENCE_SCHEMA)
                conn.commit()
                conn.close()
            with (
                patch.object(rp_server, "DB_PATH", str(main_db)),
                patch.object(rp_server, "AUX_DB_PATH", str(aux_db)),
            ):
                with self.assertRaises(rp_server.ApiError) as caught:
                    rp_server.handle_research_evidence_detail("ev-missing")
        self.assertEqual(caught.exception.status, 404)
        self.assertEqual(caught.exception.code, "evidence_not_found")

    def test_rejects_invalid_evidence_id(self) -> None:
        with self.assertRaises(rp_server.ApiError) as caught:
            rp_server.handle_research_evidence_detail("../outside")
        self.assertEqual(caught.exception.status, 400)
        self.assertEqual(caught.exception.code, "bad_evidence_id")


if __name__ == "__main__":
    unittest.main()

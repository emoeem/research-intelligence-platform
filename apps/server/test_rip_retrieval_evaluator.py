#!/usr/bin/env python3
from __future__ import annotations

import importlib.util
import json
import subprocess
import sys
import tempfile
import unittest
from pathlib import Path
from unittest.mock import patch


ROOT = Path(__file__).resolve().parents[2]
EVALUATOR = ROOT / "apps/server/rip_retrieval_evaluator.py"
SERVER_SPEC = importlib.util.spec_from_file_location(
    "rp_server_retrieval_evaluation_test", ROOT / "apps/server/rp_server.py"
)
assert SERVER_SPEC and SERVER_SPEC.loader
rp_server = importlib.util.module_from_spec(SERVER_SPEC)
SERVER_SPEC.loader.exec_module(rp_server)


def row(rank: int, annotator: str) -> dict:
    return {
        "query_id": "q1",
        "category": "keyword",
        "query": "test",
        "include_candidates": False,
        "rank": rank,
        "doc_id": f"doc-{rank}",
        "title": f"Doc {rank}",
        "source_system": "fixture",
        "governance_status": "APPROVED",
        "relevance": 3 if rank == 1 else 0,
        "notes": "",
        "annotator": annotator,
    }


class RetrievalEvaluatorTests(unittest.TestCase):
    def run_evaluator(self, rows: list[dict], mode: str):
        with tempfile.TemporaryDirectory() as tmp:
            path = Path(tmp) / "labeled.jsonl"
            path.write_text(
                "".join(json.dumps(r, ensure_ascii=False) + "\n" for r in rows),
                encoding="utf-8",
            )
            return subprocess.run(
                [sys.executable, str(EVALUATOR), "--labeled", str(path),
                 "--label-mode", mode],
                capture_output=True,
                text=True,
            )

    def test_ai_assisted_mode_has_explicit_non_ground_truth_claim(self) -> None:
        result = self.run_evaluator(
            [row(rank, "ai-assist") for rank in range(1, 11)],
            "ai-assisted-characterization",
        )
        self.assertEqual(result.returncode, 0)
        payload = json.loads(result.stdout)
        self.assertFalse(payload["human_ground_truth_claim"])
        self.assertEqual(payload["label_mode"], "ai-assisted-characterization")

    def test_human_mode_rejects_ai_labels(self) -> None:
        result = self.run_evaluator(
            [row(rank, "ai-assist") for rank in range(1, 11)],
            "human-ground-truth",
        )
        self.assertEqual(result.returncode, 2)
        payload = json.loads(result.stdout)
        self.assertEqual(payload["error"], "human_annotation_required")


class RetrievalEvaluationApiTests(unittest.TestCase):
    def write_snapshot(self, path: Path, annotator: str) -> None:
        rows = [row(1, annotator), row(2, annotator)]
        path.write_text(
            "".join(json.dumps(item, ensure_ascii=False) + "\n" for item in rows),
            encoding="utf-8",
        )

    def test_api_exposes_ai_characterization_without_human_ground_truth(self) -> None:
        with tempfile.TemporaryDirectory() as temp_dir:
            allowed = Path(temp_dir).resolve()
            source = allowed / "retrieval-qrel-labeled-fixture.jsonl"
            self.write_snapshot(source, "ai-assist")
            with (
                patch.object(rp_server, "QREL_EVAL_DIR", str(allowed)),
                patch.object(rp_server, "QREL_EVAL_FILE", str(source)),
                patch.object(rp_server, "QREL_HUMAN_CALLERS", set()),
            ):
                result = rp_server.handle_retrieval_evaluation(None, {})

        self.assertEqual(result["evaluation_mode"], "ai-assisted-characterization")
        self.assertFalse(result["human_ground_truth_claim"])
        self.assertEqual(result["source_file"], source.name)
        self.assertEqual(result["labeled_row_count"], 2)
        self.assertNotIn(str(allowed), json.dumps(result))
        self.assertIs(
            rp_server.API_ROUTES["/api/retrieval-evaluation"],
            rp_server.handle_retrieval_evaluation,
        )

    def test_api_rejects_human_labels_in_ai_characterization_mode(self) -> None:
        with tempfile.TemporaryDirectory() as temp_dir:
            allowed = Path(temp_dir).resolve()
            source = allowed / "retrieval-qrel-labeled-human.jsonl"
            self.write_snapshot(source, "human-review")
            with (
                patch.object(rp_server, "QREL_EVAL_DIR", str(allowed)),
                patch.object(rp_server, "QREL_EVAL_FILE", str(source)),
            ):
                with self.assertRaises(rp_server.ApiError) as rejected:
                    rp_server.handle_retrieval_evaluation(None, {})
        self.assertEqual(rejected.exception.code, "retrieval_evaluation_rejected")

    def test_api_rejects_snapshot_outside_the_approved_directory(self) -> None:
        with tempfile.TemporaryDirectory() as temp_dir:
            root = Path(temp_dir).resolve()
            allowed = root / "allowed"
            allowed.mkdir()
            outside = root / "retrieval-qrel-labeled-outside.jsonl"
            self.write_snapshot(outside, "ai-assist")
            with (
                patch.object(rp_server, "QREL_EVAL_DIR", str(allowed)),
                patch.object(rp_server, "QREL_EVAL_FILE", str(outside)),
            ):
                with self.assertRaises(rp_server.ApiError) as rejected:
                    rp_server.handle_retrieval_evaluation(None, {})
        self.assertEqual(rejected.exception.code, "retrieval_evaluation_source_forbidden")

    def test_api_rejects_snapshot_above_size_limit(self) -> None:
        with tempfile.TemporaryDirectory() as temp_dir:
            allowed = Path(temp_dir).resolve()
            source = allowed / "retrieval-qrel-labeled-large.jsonl"
            source.write_text("x" * 20, encoding="utf-8")
            with (
                patch.object(rp_server, "QREL_EVAL_DIR", str(allowed)),
                patch.object(rp_server, "QREL_EVAL_FILE", str(source)),
                patch.object(rp_server, "QREL_EVAL_MAX_BYTES", 10),
            ):
                with self.assertRaises(rp_server.ApiError) as rejected:
                    rp_server.handle_retrieval_evaluation(None, {})
        self.assertEqual(rejected.exception.code, "retrieval_evaluation_source_too_large")


if __name__ == "__main__":
    raise SystemExit(unittest.main())

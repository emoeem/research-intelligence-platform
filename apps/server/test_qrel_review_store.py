#!/usr/bin/env python3
from __future__ import annotations

import importlib.util
import os
import sys
import tempfile
import unittest
from pathlib import Path
from unittest.mock import patch


SERVER_DIR = Path(__file__).resolve().parent
sys.path.insert(0, str(SERVER_DIR))
import rip_qrel_review_store as store  # noqa: E402
from rip_retrieval_evaluator import evaluate_rows  # noqa: E402
VALIDATE_STORE_PATH = store.validate_store_path

SERVER_SPEC = importlib.util.spec_from_file_location("rp_server_qrel_review_test", SERVER_DIR / "rp_server.py")
assert SERVER_SPEC and SERVER_SPEC.loader
rp_server = importlib.util.module_from_spec(SERVER_SPEC)
SERVER_SPEC.loader.exec_module(rp_server)


def task(rank: int) -> dict:
    return {
        "query_id": "q1",
        "category": "keyword",
        "query": "fixture query",
        "include_candidates": False,
        "rank": rank,
        "doc_id": f"doc-{rank}",
        "title": f"Document {rank}",
        "source_system": "fixture",
        "governance_status": "APPROVED",
        "relevance": None,
        "notes": "",
        "annotator": "",
    }


class QrelReviewStoreTests(unittest.TestCase):
    def setUp(self) -> None:
        self.memory_patch = patch.object(
            store, "validate_store_path", return_value=Path(":memory:")
        )
        self.memory_patch.start()
        self.allowlist_patch = patch.object(
            store, "HUMAN_CALLERS", {"reviewer-1", "reviewer-2"}
        )
        self.allowlist_patch.start()
        self.db = store.connect(":memory:")
        assert self.db is not None
        store.create_batch(
            self.db,
            "p5-qrel-test",
            [task(1), task(2)],
            "a" * 64,
            "retrieval-qrel-task-test.jsonl",
        )

    def tearDown(self) -> None:
        self.db.close()
        self.allowlist_patch.stop()
        self.memory_patch.stop()

    def test_metrics_stay_absent_until_all_explicit_grades_exist(self) -> None:
        initial = store.batch_detail(self.db, "p5-qrel-test")
        self.assertFalse(initial["complete"])
        self.assertIsNone(initial["metrics"])
        with self.assertRaises(store.ReviewError) as invalid:
            store.submit_judgment(self.db, "p5-qrel-test", "q1:1", True, "reviewer-1", "")
        self.assertEqual(invalid.exception.code, "invalid_grade")

        first = store.submit_judgment(
            self.db, "p5-qrel-test", "q1:1", 3, "reviewer-1", "Exact match"
        )
        self.assertEqual(first["judgment_source"], "human-explicit")
        self.assertEqual(first["source_snapshot_sha256"], "a" * 64)
        self.assertEqual(first["annotator"], "reviewer-1")
        self.assertEqual(first["authenticated_caller"], "reviewer-1")
        still_incomplete = store.batch_detail(self.db, "p5-qrel-test")
        self.assertFalse(still_incomplete["complete"])
        self.assertIsNone(still_incomplete["metrics"])

        store.submit_judgment(
            self.db, "p5-qrel-test", "q1:2", 0, "reviewer-2", "Unrelated"
        )
        completed = store.batch_detail(self.db, "p5-qrel-test")
        self.assertTrue(completed["complete"])
        self.assertEqual(completed["judged_count"], 2)
        self.assertTrue(completed["metrics"]["human_ground_truth_claim"])
        self.assertEqual(completed["metrics"]["source_snapshot_sha256"], "a" * 64)
        self.assertEqual(completed["metrics"]["ndcg@10"], 1.0)

    def test_ai_identity_and_waived_batch_are_rejected(self) -> None:
        with self.assertRaises(store.ReviewError) as ai:
            store.submit_judgment(
                self.db, "p5-qrel-test", "q1:1", 3, "ai-assist", ""
            )
        self.assertEqual(ai.exception.code, "ai_annotator_rejected")
        with self.assertRaises(store.ReviewError) as waived:
            store.create_batch(
                self.db,
                store.WAIVED_BATCH_ID,
                [task(1)],
                "b" * 64,
                "retrieval-qrel-task-test.jsonl",
            )
        self.assertEqual(waived.exception.code, "invalid_or_waived_batch")
        rows = store.list_batches(self.db)["batches"]
        self.assertEqual(len(rows), 1)
        self.assertEqual(rows[0]["batch_id"], "p5-qrel-test")
        self.assertEqual(rows[0]["source_snapshot_sha256"], "a" * 64)

    def test_only_allowlisted_human_caller_can_submit_and_revise(self) -> None:
        with self.assertRaises(store.ReviewError) as unlisted:
            store.submit_judgment(
                self.db, "p5-qrel-test", "q1:1", 2, "caller-not-listed", ""
            )
        self.assertEqual(unlisted.exception.code, "human_reviewer_not_allowlisted")
        with patch.object(store, "HUMAN_CALLERS", {"default"}):
            with self.assertRaises(store.ReviewError) as shared:
                store.submit_judgment(
                    self.db, "p5-qrel-test", "q1:1", 2, "default", ""
                )
        self.assertEqual(shared.exception.code, "individual_reviewer_identity_required")
        store.submit_judgment(
            self.db, "p5-qrel-test", "q1:1", 2, "reviewer-1", ""
        )
        with self.assertRaises(store.ReviewError) as cross_reviewer:
            store.submit_judgment(
                self.db, "p5-qrel-test", "q1:1", 3, "reviewer-2", ""
            )
        self.assertEqual(cross_reviewer.exception.code, "judgment_owned_by_another_reviewer")

    def test_rank_zero_probe_is_not_gradeable_or_judged(self) -> None:
        probe = task(0)
        probe["notes"] = "NO_RESULT"
        store.create_batch(
            self.db, "p5-qrel-probe", [task(1), probe], "c" * 64, "retrieval-qrel-task-test.jsonl"
        )
        detail = store.batch_detail(self.db, "p5-qrel-probe")
        self.assertEqual(detail["batch"]["gradeable_count"], 1)
        self.assertEqual(detail["judged_count"], 0)
        with self.assertRaises(store.ReviewError) as not_gradeable:
            store.submit_judgment(
                self.db, "p5-qrel-probe", "q1:0", 0, "reviewer-1", ""
            )
        self.assertEqual(not_gradeable.exception.code, "no_result_not_gradeable")

    def test_existing_full_task_snapshot_is_not_imported_by_bounded_slice(self) -> None:
        source = (
            SERVER_DIR.parent.parent
            / "docs"
            / "knowledge-governance"
            / "retrieval-qrel-task-2026-11-28.jsonl"
        )
        with self.assertRaises(store.ReviewError) as too_large:
            store.read_tasks(source)
        self.assertEqual(too_large.exception.code, "bounded_sample_required")
        self.assertIn("299 gradeable rows", str(too_large.exception))

    def test_store_path_cannot_target_production_database(self) -> None:
        with self.assertRaises(store.ReviewError) as production:
            VALIDATE_STORE_PATH(SERVER_DIR.parent.parent / "migrations" / "platform.db")
        self.assertEqual(production.exception.code, "isolated_store_required")

    def test_isolated_store_directory_and_file_permissions(self) -> None:
        with tempfile.TemporaryDirectory() as temp_dir:
            expected_store = Path(temp_dir) / "review.sqlite3"
            os.chmod(temp_dir, 0o755)
            with (
                patch.object(store, "EXPECTED_STORE", expected_store),
                patch.object(store, "validate_store_path", VALIDATE_STORE_PATH),
            ):
                connection = store.connect(expected_store)
            assert connection is not None
            connection.close()
            self.assertEqual(Path(temp_dir).stat().st_mode & 0o777, 0o700)
            self.assertEqual(expected_store.stat().st_mode & 0o777, 0o600)


class QrelReviewApiTests(unittest.TestCase):
    def test_api_rejects_ai_suggestion_fields_and_bool_grades(self) -> None:
        with self.assertRaises(rp_server.ApiError) as extra:
            rp_server.qrel_review_judge(
                "p5-qrel-test",
                {
                    "task_key": "q1:1",
                    "grade": 3,
                    "ai_suggested_grade": 3,
                },
                "caller-a",
            )
        self.assertEqual(extra.exception.code, "bad_qrel_judgment_body")
        with self.assertRaises(rp_server.ApiError) as boolean:
            rp_server.qrel_review_judge(
                "p5-qrel-test",
                {"task_key": "q1:1", "grade": True},
                "caller-a",
            )
        self.assertEqual(boolean.exception.code, "invalid_grade")

    def test_authenticated_caller_is_passed_outside_request_body(self) -> None:
        with (
            patch.object(rp_server, "QREL_HUMAN_CALLERS", {"caller-a"}),
            patch.object(rp_server, "_qrel_review_json", return_value={"ok": True}) as command,
        ):
            rp_server.qrel_review_judge(
                "p5-qrel-test",
                {"task_key": "q1:1", "grade": 2},
                "caller-a",
            )
        self.assertIn("--caller", command.call_args.args)
        caller_index = command.call_args.args.index("--caller")
        self.assertEqual(command.call_args.args[caller_index + 1], "caller-a")

    def test_shared_legacy_caller_cannot_be_a_human_reviewer(self) -> None:
        with patch.object(rp_server, "QREL_HUMAN_CALLERS", {"default"}):
            with self.assertRaises(rp_server.ApiError) as shared:
                rp_server.qrel_review_judge(
                    "p5-qrel-test",
                    {"task_key": "q1:1", "grade": 2},
                    "default",
                )
        self.assertEqual(shared.exception.code, "individual_reviewer_identity_required")

    def test_existing_evaluator_keeps_ai_assisted_mode_out_of_human_claim(self) -> None:
        row = {**task(1), "relevance": 3, "annotator": "ai-assist"}
        ai_result, error = evaluate_rows(
            [row], "ai-assisted-characterization", "d" * 64, "fixture"
        )
        self.assertIsNone(error)
        self.assertFalse(ai_result["human_ground_truth_claim"])
        human_result, human_error = evaluate_rows(
            [row], "human-ground-truth", "d" * 64, "fixture"
        )
        self.assertIsNone(human_result)
        self.assertEqual(human_error["error"], "human_annotation_required")


if __name__ == "__main__":
    unittest.main(verbosity=2)

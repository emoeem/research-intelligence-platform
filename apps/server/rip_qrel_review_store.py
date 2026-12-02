#!/usr/bin/env python3
"""Isolated human qrel review store; all writes happen outside rp_server."""
from __future__ import annotations

import argparse
import hashlib
import json
import os
import re
import sqlite3
import sys
from datetime import datetime, timezone
from pathlib import Path
from typing import Any


ROOT = Path(__file__).resolve().parents[2]
EXPECTED_STORE = ROOT / "apps" / "server" / ".qrel-review-dev" / "review.sqlite3"
TASKS_DIR = (ROOT / "docs" / "knowledge-governance").resolve()
MAX_GRADEABLE_ITEMS = 50
MAX_TASK_FILE_BYTES = 2_000_000
WAIVED_BATCH_ID = "m4-cross-source-qrel-review-batch-001"
ANNOTATOR_RE = re.compile(r"^[A-Za-z0-9._@-]{1,64}$")
BATCH_RE = re.compile(r"^p5-qrel-[A-Za-z0-9._-]{1,80}$")
HUMAN_CALLERS = {
    caller.strip()
    for caller in os.environ.get("RP_QREL_HUMAN_CALLERS", "").split(",")
    if caller.strip() and caller.strip() != "default"
}
TASK_FIELDS = {
    "query_id",
    "category",
    "query",
    "include_candidates",
    "rank",
    "doc_id",
    "title",
    "source_system",
    "governance_status",
    "deep_link",
    "notes",
}


class ReviewError(Exception):
    def __init__(self, code: str, message: str, status: int = 400) -> None:
        super().__init__(message)
        self.code = code
        self.status = status


def validate_store_path(path: str | Path) -> Path:
    target = Path(path).resolve()
    if target != EXPECTED_STORE:
        raise ReviewError(
            "isolated_store_required",
            f"Review writes are limited to the isolated development store {EXPECTED_STORE}",
            403,
        )
    return target


def validate_task_path(path: str | Path) -> Path:
    target = Path(path).resolve()
    if not target.is_relative_to(TASKS_DIR) or not re.fullmatch(
        r"retrieval-qrel-task[^/]*\.jsonl", target.name
    ):
        raise ReviewError(
            "ungraded_task_snapshot_required",
            "Source must be an ungraded retrieval-qrel-task*.jsonl file under docs/knowledge-governance",
            403,
        )
    if not target.is_file():
        raise ReviewError("task_snapshot_not_found", "Configured task snapshot does not exist", 404)
    return target


def connect(path: str | Path, *, initialize: bool = True) -> sqlite3.Connection | None:
    target = validate_store_path(path)
    if not target.is_file() and not initialize:
        return None
    if str(target) == ":memory:":
        connection = sqlite3.connect(":memory:", timeout=10)
    else:
        target.parent.mkdir(mode=0o700, parents=True, exist_ok=True)
        os.chmod(target.parent, 0o700)
        connection = sqlite3.connect(target, timeout=10)
        os.chmod(target, 0o600)
    connection.row_factory = sqlite3.Row
    connection.execute("PRAGMA foreign_keys = ON")
    if not initialize:
        found = connection.execute(
            "SELECT 1 FROM sqlite_master WHERE type = 'table' AND name = 'qrel_review_batch'"
        ).fetchone()
        if not found:
            connection.close()
            return None
    connection.executescript(
        """
        CREATE TABLE IF NOT EXISTS qrel_review_batch (
            batch_id TEXT PRIMARY KEY,
            source_snapshot_sha256 TEXT NOT NULL,
            source_file TEXT NOT NULL,
            created_at TEXT NOT NULL,
            task_count INTEGER NOT NULL,
            gradeable_count INTEGER NOT NULL
        );
        CREATE TABLE IF NOT EXISTS qrel_review_task (
            batch_id TEXT NOT NULL REFERENCES qrel_review_batch(batch_id),
            task_key TEXT NOT NULL,
            rank INTEGER NOT NULL,
            payload_json TEXT NOT NULL,
            PRIMARY KEY (batch_id, task_key)
        );
        CREATE TABLE IF NOT EXISTS qrel_review_judgment (
            judgment_id INTEGER PRIMARY KEY,
            batch_id TEXT NOT NULL,
            task_key TEXT NOT NULL,
            revision INTEGER NOT NULL,
            grade INTEGER NOT NULL CHECK (grade BETWEEN 0 AND 3),
            annotator TEXT NOT NULL,
            authenticated_caller TEXT NOT NULL,
            judged_at TEXT NOT NULL,
            source_snapshot_sha256 TEXT NOT NULL,
            judgment_source TEXT NOT NULL CHECK (judgment_source = 'human-explicit'),
            notes TEXT NOT NULL,
            FOREIGN KEY (batch_id, task_key)
                REFERENCES qrel_review_task(batch_id, task_key),
            UNIQUE (batch_id, task_key, revision)
        );
        CREATE INDEX IF NOT EXISTS qrel_review_judgment_latest
            ON qrel_review_judgment(batch_id, task_key, revision DESC);
        """
    )
    return connection


def read_tasks(path: str | Path) -> tuple[list[dict[str, Any]], str, str]:
    source = validate_task_path(path)
    if source.stat().st_size > MAX_TASK_FILE_BYTES:
        raise ReviewError("task_snapshot_too_large", "Task snapshot exceeds the 2 MB input limit", 413)
    raw = source.read_bytes()
    rows: list[dict[str, Any]] = []
    for line_no, line in enumerate(raw.decode("utf-8").splitlines(), 1):
        if not line.strip():
            continue
        try:
            row = json.loads(line)
        except json.JSONDecodeError as exc:
            raise ReviewError("invalid_task_snapshot", f"Invalid JSON on line {line_no}") from exc
        if not isinstance(row, dict):
            raise ReviewError("invalid_task_snapshot", f"Task line {line_no} must be an object")
        if row.get("relevance") is not None or str(row.get("annotator") or "").strip():
            raise ReviewError(
                "source_must_be_ungraded",
                f"Task line {line_no} already contains a label or annotator; AI-assisted labels are not accepted",
                409,
            )
        rows.append({key: value for key, value in row.items() if key in TASK_FIELDS})
    if not rows:
        raise ReviewError("empty_task_snapshot", "Task snapshot is empty")
    gradeable = [row for row in rows if type(row.get("rank")) is int and row["rank"] > 0]
    if not gradeable:
        raise ReviewError("no_gradeable_tasks", "Snapshot must contain at least one ranked result")
    if len(gradeable) > MAX_GRADEABLE_ITEMS:
        raise ReviewError(
            "bounded_sample_required",
            f"Snapshot has {len(gradeable)} gradeable rows; this workflow is limited to {MAX_GRADEABLE_ITEMS}. Select an explicitly approved smaller sample.",
            413,
        )
    seen: set[str] = set()
    by_query: dict[str, list[dict[str, Any]]] = {}
    for row in rows:
        query_id = row.get("query_id")
        rank = row.get("rank")
        if not isinstance(query_id, str) or not query_id or type(rank) is not int or rank < 0:
            raise ReviewError("invalid_task_snapshot", "Each row needs query_id and a non-negative integer rank")
        task_key = f"{query_id}:{rank}"
        if task_key in seen:
            raise ReviewError("duplicate_task", f"Duplicate query/rank task: {task_key}")
        seen.add(task_key)
        if rank > 0:
            by_query.setdefault(query_id, []).append(row)
        if rank == 0 and row.get("notes") != "NO_RESULT":
            raise ReviewError("invalid_no_result_probe", f"Rank 0 task {task_key} must be a NO_RESULT probe")
        if rank > 0 and not row.get("doc_id"):
            raise ReviewError("invalid_task_snapshot", f"Ranked task {task_key} has no doc_id")
    for query_id, query_rows in by_query.items():
        query_rows.sort(key=lambda row: row["rank"])
        if [row["rank"] for row in query_rows] != list(range(1, len(query_rows) + 1)):
            raise ReviewError(
                "non_contiguous_ranks",
                f"Query {query_id} must have a contiguous rank sequence starting at 1",
            )
        doc_keys = [
            (row.get("doc_id"), row.get("source_system") or "")
            for row in query_rows
        ]
        if len(doc_keys) != len(set(doc_keys)):
            raise ReviewError("duplicate_doc_id", f"Query {query_id} has duplicate documents")
    return rows, hashlib.sha256(raw).hexdigest(), source.name


def create_batch(
    connection: sqlite3.Connection,
    batch_id: str,
    tasks: list[dict[str, Any]],
    snapshot_sha256: str,
    source_file: str,
) -> dict[str, Any]:
    if batch_id == WAIVED_BATCH_ID or not BATCH_RE.fullmatch(batch_id):
        raise ReviewError(
            "invalid_or_waived_batch",
            "Use a new p5-qrel-* batch ID; the waived M4 batch cannot be reopened",
            409,
        )
    gradeable = sum(1 for row in tasks if row["rank"] > 0)
    try:
        with connection:
            connection.execute("BEGIN IMMEDIATE")
            existing = connection.execute(
                "SELECT source_snapshot_sha256 FROM qrel_review_batch WHERE batch_id = ?",
                (batch_id,),
            ).fetchone()
            if existing:
                if existing["source_snapshot_sha256"] != snapshot_sha256:
                    raise ReviewError("batch_snapshot_conflict", "Batch ID already refers to a different source snapshot", 409)
            else:
                connection.execute(
                    "INSERT INTO qrel_review_batch VALUES (?, ?, ?, ?, ?, ?)",
                    (
                        batch_id,
                        snapshot_sha256,
                        source_file,
                        datetime.now(timezone.utc).isoformat(),
                        len(tasks),
                        gradeable,
                    ),
                )
                connection.executemany(
                    "INSERT INTO qrel_review_task VALUES (?, ?, ?, ?)",
                    [
                        (
                            batch_id,
                            f"{row['query_id']}:{row['rank']}",
                            row["rank"],
                            json.dumps(row, ensure_ascii=False, sort_keys=True),
                        )
                        for row in tasks
                    ],
                )
    except sqlite3.IntegrityError as exc:
        raise ReviewError("batch_store_conflict", "Review batch conflicts with existing store data", 409) from exc
    return {"batch_id": batch_id, "task_count": len(tasks), "gradeable_count": gradeable, "source_snapshot_sha256": snapshot_sha256}


def submit_judgment(
    connection: sqlite3.Connection,
    batch_id: str,
    task_key: str,
    grade: Any,
    authenticated_caller: str,
    notes: str,
) -> dict[str, Any]:
    if type(grade) is not int or grade not in (0, 1, 2, 3):
        raise ReviewError("invalid_grade", "grade must be an explicitly selected integer from 0 to 3")
    if not authenticated_caller or len(authenticated_caller) > 128:
        raise ReviewError("authenticated_caller_required", "Authenticated caller identity is required", 403)
    if not ANNOTATOR_RE.fullmatch(authenticated_caller) or authenticated_caller.lower() in {
        "ai-assist",
        "ai-assisted",
        "model",
    }:
        raise ReviewError("ai_annotator_rejected", "AI identities cannot submit human judgments", 403)
    if authenticated_caller == "default":
        raise ReviewError(
            "individual_reviewer_identity_required",
            "The shared legacy caller cannot identify an individual human reviewer",
            403,
        )
    if authenticated_caller not in HUMAN_CALLERS:
        raise ReviewError(
            "human_reviewer_not_allowlisted",
            "The authenticated caller is not configured as a human qrel reviewer",
            403,
        )
    if len(notes) > 512:
        raise ReviewError("notes_too_long", "notes must be 512 characters or fewer")
    batch = connection.execute(
        "SELECT source_snapshot_sha256 FROM qrel_review_batch WHERE batch_id = ?",
        (batch_id,),
    ).fetchone()
    if not batch:
        raise ReviewError("batch_not_found", "Review batch not found", 404)
    task = connection.execute(
        "SELECT rank FROM qrel_review_task WHERE batch_id = ? AND task_key = ?",
        (batch_id, task_key),
    ).fetchone()
    if not task:
        raise ReviewError("task_not_found", "Task not found in this batch", 404)
    if task["rank"] == 0:
        raise ReviewError("no_result_not_gradeable", "NO_RESULT probes are not gradeable", 400)
    judged_at = datetime.now(timezone.utc).isoformat()
    with connection:
        connection.execute("BEGIN IMMEDIATE")
        previous = connection.execute(
            "SELECT authenticated_caller FROM qrel_review_judgment "
            "WHERE batch_id = ? AND task_key = ? ORDER BY revision DESC LIMIT 1",
            (batch_id, task_key),
        ).fetchone()
        if previous and previous["authenticated_caller"] != authenticated_caller:
            raise ReviewError(
                "judgment_owned_by_another_reviewer",
                "Only the original reviewer may revise this task's judgment",
                409,
            )
        revision = connection.execute(
            "SELECT COALESCE(MAX(revision), 0) + 1 FROM qrel_review_judgment WHERE batch_id = ? AND task_key = ?",
            (batch_id, task_key),
        ).fetchone()[0]
        connection.execute(
            """
            INSERT INTO qrel_review_judgment
                (batch_id, task_key, revision, grade, annotator, authenticated_caller,
                 judged_at, source_snapshot_sha256, judgment_source, notes)
            VALUES (?, ?, ?, ?, ?, ?, ?, ?, 'human-explicit', ?)
            """,
            (
                batch_id,
                task_key,
                revision,
                grade,
                authenticated_caller,
                authenticated_caller,
                judged_at,
                batch["source_snapshot_sha256"],
                notes,
            ),
        )
    return {
        "batch_id": batch_id,
        "task_key": task_key,
        "grade": grade,
        "annotator": authenticated_caller,
        "authenticated_caller": authenticated_caller,
        "judged_at": judged_at,
        "source_snapshot_sha256": batch["source_snapshot_sha256"],
        "judgment_source": "human-explicit",
        "revision": revision,
    }


def batch_detail(connection: sqlite3.Connection, batch_id: str) -> dict[str, Any]:
    batch = connection.execute(
        "SELECT * FROM qrel_review_batch WHERE batch_id = ?", (batch_id,)
    ).fetchone()
    if not batch:
        raise ReviewError("batch_not_found", "Review batch not found", 404)
    tasks = connection.execute(
        """
        SELECT t.task_key, t.rank, t.payload_json, j.grade, j.annotator,
               j.authenticated_caller, j.judged_at, j.revision,
               j.source_snapshot_sha256, j.judgment_source, j.notes
        FROM qrel_review_task t
        LEFT JOIN qrel_review_judgment j ON j.judgment_id = (
            SELECT MAX(j2.judgment_id) FROM qrel_review_judgment j2
            WHERE j2.batch_id = t.batch_id AND j2.task_key = t.task_key
        )
        WHERE t.batch_id = ? ORDER BY t.payload_json
        """,
        (batch_id,),
    ).fetchall()
    items = []
    for row in tasks:
        item = json.loads(row["payload_json"])
        item["task_key"] = row["task_key"]
        item["judgment"] = (
            {
                key: row[key]
                for key in (
                    "grade",
                    "annotator",
                    "authenticated_caller",
                    "judged_at",
                    "revision",
                    "source_snapshot_sha256",
                    "judgment_source",
                    "notes",
                )
            }
            if row["grade"] is not None
            else None
        )
        items.append(item)
    items.sort(key=lambda item: (item.get("query_id") or "", item["rank"]))
    judged = sum(1 for item in items if item["rank"] > 0 and item["judgment"])
    result = {
        "batch": dict(batch),
        "items": items,
        "judged_count": judged,
        "complete": judged == batch["gradeable_count"],
        "metrics": None,
    }
    if result["complete"]:
        from rip_retrieval_evaluator import evaluate_rows

        evaluation_rows = []
        for item in items:
            row = {key: value for key, value in item.items() if key not in {"task_key", "judgment"}}
            if item["rank"] == 0:
                row["relevance"] = None
                row["annotator"] = "human-review"
                row["notes"] = "NO_RESULT"
                evaluation_rows.append(row)
                continue
            judgment = item["judgment"]
            row.update(
                relevance=judgment["grade"],
                annotator=judgment["annotator"],
                authenticated_caller=judgment["authenticated_caller"],
                judgment_source=judgment["judgment_source"],
            )
            evaluation_rows.append(row)
        canonical = "".join(
            json.dumps(row, ensure_ascii=False, sort_keys=True) + "\n"
            for row in evaluation_rows
        ).encode("utf-8")
        metrics, error = evaluate_rows(
            evaluation_rows,
            "human-ground-truth",
            hashlib.sha256(canonical).hexdigest(),
            f"isolated-review:{batch_id}",
            authenticated_human_source=True,
        )
        if error:
            raise ReviewError("evaluation_failed", f"Completed judgments failed evaluator validation: {error}")
        result["metrics"] = {
            **metrics,
            "source_snapshot_sha256": batch["source_snapshot_sha256"],
            "human_annotators": sorted({
                item["judgment"]["annotator"]
                for item in items
                if item["judgment"] is not None
            }),
        }
    return result


def list_batches(connection: sqlite3.Connection) -> dict[str, Any]:
    rows = connection.execute(
        "SELECT batch_id, source_snapshot_sha256, source_file, created_at, task_count, gradeable_count FROM qrel_review_batch ORDER BY created_at DESC"
    ).fetchall()
    return {"batches": [dict(row) for row in rows]}


def main() -> int:
    parser = argparse.ArgumentParser()
    parser.add_argument("action", choices=("list", "create", "show", "judge"))
    parser.add_argument("--db", required=True)
    parser.add_argument("--task-file")
    parser.add_argument("--batch-id", required=False)
    parser.add_argument("--task-key")
    parser.add_argument("--grade")
    parser.add_argument("--caller")
    parser.add_argument("--notes", default="")
    args = parser.parse_args()
    try:
        connection = connect(args.db, initialize=args.action == "create")
        if connection is None:
            if args.action == "list":
                print(json.dumps({"batches": []}, ensure_ascii=False))
                return 0
            raise ReviewError("batch_not_found", "Review store or batch not found", 404)
        try:
            if args.action == "list":
                result = list_batches(connection)
            elif args.action == "create":
                if not args.batch_id or not args.task_file:
                    raise ReviewError("create_arguments_required", "create needs --batch-id and --task-file")
                tasks, digest, source_file = read_tasks(args.task_file)
                result = create_batch(connection, args.batch_id, tasks, digest, source_file)
            elif args.action == "show":
                if not args.batch_id:
                    raise ReviewError("batch_id_required", "show needs --batch-id")
                result = batch_detail(connection, args.batch_id)
            else:
                if not all((args.batch_id, args.task_key, args.grade, args.caller)):
                    raise ReviewError("judgment_arguments_required", "judge needs batch, task, grade and authenticated caller")
                try:
                    grade: Any = int(args.grade)
                except ValueError as exc:
                    raise ReviewError("invalid_grade", "grade must be an integer from 0 to 3") from exc
                result = submit_judgment(
                    connection,
                    args.batch_id,
                    args.task_key,
                    grade,
                    args.caller,
                    args.notes,
                )
        finally:
            connection.close()
        print(json.dumps(result, ensure_ascii=False))
        return 0
    except ReviewError as exc:
        print(json.dumps({"error": exc.code, "message": str(exc), "status": exc.status}, ensure_ascii=False))
        return 2
    except (OSError, sqlite3.Error, UnicodeDecodeError) as exc:
        print(json.dumps({"error": "review_store_failed", "message": str(exc)}, ensure_ascii=False))
        return 3


if __name__ == "__main__":
    raise SystemExit(main())

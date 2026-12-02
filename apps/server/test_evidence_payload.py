from __future__ import annotations

import base64
import hashlib
import importlib.util
import json
import tempfile
import unittest
from pathlib import Path
from unittest.mock import patch

SERVER_DIR = Path(__file__).resolve().parent
SPEC = importlib.util.spec_from_file_location(
    "rp_server_evidence_payload_test", SERVER_DIR / "rp_server.py"
)
assert SPEC and SPEC.loader
rp_server = importlib.util.module_from_spec(SPEC)
SPEC.loader.exec_module(rp_server)


class EvidencePayloadPathTests(unittest.TestCase):
    """storage_ref reaches the filesystem from a DB row; treat it as untrusted."""

    def setUp(self) -> None:
        self._tmp = tempfile.TemporaryDirectory()
        self.root = Path(self._tmp.name) / "artifacts"
        self.root.mkdir()
        self._patch = patch.object(rp_server, "EVIDENCE_ARTIFACTS_ROOT", str(self.root))
        self._patch.start()
        self._repo = patch.object(rp_server, "REPO_ROOT", str(Path(self._tmp.name)))
        self._repo.start()

    def tearDown(self) -> None:
        self._repo.stop()
        self._patch.stop()
        self._tmp.cleanup()

    def _write(self, rel: str, body: bytes) -> Path:
        path = Path(self._tmp.name) / rel
        path.parent.mkdir(parents=True, exist_ok=True)
        path.write_bytes(body)
        return path

    def test_repo_relative_artifact_resolves(self) -> None:
        self._write("artifacts/rn-x/art-1.json", b'{"a":1}')
        path = rp_server._evidence_payload_path("artifacts/rn-x/art-1.json")
        self.assertTrue(path.is_file())

    def test_absolute_artifact_path_inside_root_resolves(self) -> None:
        path = self._write("artifacts/rn-x/art-1.json", b'{"a":1}')
        self.assertEqual(rp_server._evidence_payload_path(str(path)), path.resolve())

    def test_absolute_paths_outside_root_are_rejected(self) -> None:
        with self.assertRaises(rp_server.ApiError) as caught:
            rp_server._evidence_payload_path("/etc/passwd")
        self.assertEqual(caught.exception.code, "bad_storage_ref")

    def test_traversal_is_rejected(self) -> None:
        for bad in [
            "artifacts/../../etc/passwd",
            "artifacts/rn-x/../../../etc/shadow",
        ]:
            with self.subTest(ref=bad):
                with self.assertRaises(rp_server.ApiError) as caught:
                    rp_server._evidence_payload_path(bad)
                self.assertEqual(caught.exception.code, "bad_storage_ref")

    def test_paths_outside_the_artifacts_root_are_rejected(self) -> None:
        # A well-formed relative path that simply is not under the root.
        self._write("elsewhere/secret.txt", b"secret")
        with self.assertRaises(rp_server.ApiError) as caught:
            rp_server._evidence_payload_path("elsewhere/secret.txt")
        self.assertEqual(caught.exception.code, "bad_storage_ref")

    def test_symlink_is_rejected(self) -> None:
        target = self._write("outside.txt", b"secret")
        link = self.root / "link.json"
        link.symlink_to(target)
        with self.assertRaises(rp_server.ApiError) as caught:
            rp_server._evidence_payload_path("artifacts/link.json")
        self.assertEqual(caught.exception.code, "bad_storage_ref")

    def test_opaque_artifact_uri_is_unavailable_not_a_filesystem_path(self) -> None:
        for ref in ("ripartifact://rn-x/art-1", "worker://artifacts/art-1"):
            with self.subTest(ref=ref):
                with self.assertRaises(rp_server.ApiError) as caught:
                    rp_server._evidence_payload_path(ref)
                self.assertEqual(caught.exception.status, 404)
                self.assertEqual(caught.exception.code, "evidence_payload_unavailable")

    def test_missing_file_is_404_not_a_crash(self) -> None:
        with self.assertRaises(rp_server.ApiError) as caught:
            rp_server._evidence_payload_path("artifacts/rn-x/absent.json")
        self.assertEqual(caught.exception.status, 404)
        self.assertEqual(caught.exception.code, "evidence_payload_missing")

    def test_empty_storage_ref_is_404(self) -> None:
        with self.assertRaises(rp_server.ApiError) as caught:
            rp_server._evidence_payload_path("")
        self.assertEqual(caught.exception.code, "evidence_payload_unavailable")


class EvidencePayloadReadTests(unittest.TestCase):
    def setUp(self) -> None:
        self._tmp = tempfile.TemporaryDirectory()
        self.root = Path(self._tmp.name) / "artifacts"
        self.root.mkdir()
        for name, value in (
            ("EVIDENCE_ARTIFACTS_ROOT", str(self.root)),
            ("REPO_ROOT", str(Path(self._tmp.name))),
        ):
            p = patch.object(rp_server, name, value)
            p.start()
            self.addCleanup(p.stop)

    def tearDown(self) -> None:
        self._tmp.cleanup()

    def _artifact(self, rel: str, body: bytes) -> str:
        path = Path(self._tmp.name) / rel
        path.parent.mkdir(parents=True, exist_ok=True)
        path.write_bytes(body)
        return rel

    def _detail(self, ref: str, sha: str | None, run_id: str = "rn-x") -> dict:
        return {
            "evidence": {"storage_ref": ref, "content_hash": sha},
            "run_id": run_id,
        }

    def test_payload_is_returned_and_hash_verified(self) -> None:
        body = b'{"hits": 3}'
        ref = self._artifact("artifacts/rn-x/art-1.json", body)
        sha = hashlib.sha256(body).hexdigest()
        with patch.object(rp_server, "_tool_evidence_detail_from_conn",
                          return_value=self._detail(ref, sha)):
            result = rp_server.get_evidence_payload("ev-abc")
        self.assertEqual(result["content_hash"], sha)
        self.assertEqual(result["len"], len(body))
        self.assertEqual(base64.b64decode(result["payload"]), body)
        self.assertEqual(result["run_id"], "rn-x")
        self.assertEqual(result["encoding"], "base64")

    def test_hash_mismatch_refuses_to_serve_the_bytes(self) -> None:
        body = b'{"hits": 3}'
        ref = self._artifact("artifacts/rn-x/art-1.json", body)
        with patch.object(rp_server, "_tool_evidence_detail_from_conn",
                          return_value=self._detail(ref, "0" * 64)):
            with self.assertRaises(rp_server.ApiError) as caught:
                rp_server.get_evidence_payload("ev-abc")
        self.assertEqual(caught.exception.status, 500)
        self.assertEqual(caught.exception.code, "evidence_payload_integrity_mismatch")
        self.assertNotIn("payload", caught.exception.message)

    def test_oversized_payload_is_413(self) -> None:
        ref = self._artifact("artifacts/rn-x/big.json", b"x" * 16)
        with (
            patch.object(rp_server, "_tool_evidence_detail_from_conn",
                         return_value=self._detail(ref, hashlib.sha256(b"x" * 16).hexdigest())),
            patch.object(rp_server, "EVIDENCE_PAYLOAD_CAP", 8),
        ):
            with self.assertRaises(rp_server.ApiError) as caught:
                rp_server.get_evidence_payload("ev-abc")
        self.assertEqual(caught.exception.status, 413)

    def test_non_ev_ids_are_rejected_before_any_read(self) -> None:
        for bad in ["re-abc", "rn-abc", "", "../ev-1"]:
            with self.subTest(evidence_id=bad):
                with patch.object(rp_server, "_tool_evidence_detail_from_conn") as detail:
                    with self.assertRaises(rp_server.ApiError) as caught:
                        rp_server.get_evidence_payload(bad)
                self.assertEqual(caught.exception.code, "bad_evidence_id")
                detail.assert_not_called()


class EvidencePayloadRouteTests(unittest.TestCase):
    def test_payload_branch_precedes_the_plain_detail_branch(self) -> None:
        source = (SERVER_DIR / "rp_server.py").read_text(encoding="utf-8")
        payload_idx = source.index('evidence_id.endswith("/payload")')
        plain_idx = source.index(
            'if evidence_id and "/" not in evidence_id:\n'
            '                        self.send_json(handle_research_evidence_detail(evidence_id))'
        )
        self.assertLess(
            payload_idx, plain_idx,
            "the /payload branch must be matched first; the plain-detail guard "
            "rejects any id containing a slash",
        )


if __name__ == "__main__":
    unittest.main()

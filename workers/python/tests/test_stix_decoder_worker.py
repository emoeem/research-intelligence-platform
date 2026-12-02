import importlib.util
import json
import os
import sys
import tempfile
import unittest
from pathlib import Path
from unittest.mock import patch

WORKERS_PY = Path(__file__).resolve().parents[1]
sys.path.insert(0, str(WORKERS_PY))

if importlib.util.find_spec("stix2") is not None:
    from stix_decoder_worker import (
        MAX_SOURCE_BYTES,
        StixDecoderWorker,
    )
    from worker_runtime import InputError
else:
    StixDecoderWorker = None
    InputError = Exception
    MAX_SOURCE_BYTES = 0


class _Context:
    def check_cancelled(self):
        return None


@unittest.skipIf(StixDecoderWorker is None, "stix2 is not installed in this interpreter")
class TestStixDecoderWorker(unittest.TestCase):
    def setUp(self):
        self.temp_dir = tempfile.TemporaryDirectory()
        self.package_root = Path(self.temp_dir.name)
        self.source = self.package_root / "enterprise-attack.json"
        self.document = {
            "type": "bundle",
            "id": "bundle--00000000-0000-4000-8000-000000000001",
            "objects": [
                {
                    "type": "attack-pattern",
                    "spec_version": "2.1",
                    "id": "attack-pattern--00000000-0000-4000-8000-000000000002",
                    "created": "2025-01-01T00:00:00.000Z",
                    "modified": "2025-01-01T00:00:00.000Z",
                    "name": "Example Technique",
                    "description": "A test description",
                    "external_references": [
                        {"source_name": "mitre-attack", "external_id": "T1000"}
                    ],
                    "x_mitre_platforms": ["Windows"],
                    "x_mitre_domains": ["enterprise-attack"],
                    "x_mitre_deprecated": False,
                },
                {
                    "type": "tool",
                    "spec_version": "2.1",
                    "id": "tool--00000000-0000-4000-8000-000000000003",
                    "created": "2025-01-01T00:00:00.000Z",
                    "modified": "2025-01-01T00:00:00.000Z",
                    "name": "Example Tool",
                },
                {
                    "type": "campaign",
                    "spec_version": "2.1",
                    "id": "campaign--00000000-0000-4000-8000-000000000005",
                    "created": "2025-01-01T00:00:00.000Z",
                    "modified": "2025-01-01T00:00:00.000Z",
                    "name": "Example Campaign",
                    "aliases": ["Campaign Alias"],
                },
                {
                    "type": "x-mitre-detection-strategy",
                    "spec_version": "2.1",
                    "id": "x-mitre-detection-strategy--00000000-0000-4000-8000-000000000006",
                    "created": "2025-01-01T00:00:00.000Z",
                    "modified": "2025-01-01T00:00:00.000Z",
                    "name": "Example Detection Strategy",
                    "x_mitre_id": "DS0001",
                },
                {
                    "type": "relationship",
                    "spec_version": "2.1",
                    "id": "relationship--00000000-0000-4000-8000-000000000007",
                    "created": "2025-01-01T00:00:00.000Z",
                    "modified": "2025-01-01T00:00:00.000Z",
                    "relationship_type": "uses",
                    "source_ref": "attack-pattern--00000000-0000-4000-8000-000000000002",
                    "target_ref": "tool--00000000-0000-4000-8000-000000000003",
                    "confidence": 80,
                },
                {
                    "type": "relationship",
                    "spec_version": "2.1",
                    "id": "relationship--00000000-0000-4000-8000-000000000008",
                    "created": "2025-01-01T00:00:00.000Z",
                    "modified": "2025-01-01T00:00:00.000Z",
                    "relationship_type": "uses",
                    "source_ref": "campaign--00000000-0000-4000-8000-000000000005",
                    "target_ref": "attack-pattern--00000000-0000-4000-8000-000000000002",
                },
                {
                    "type": "relationship",
                    "spec_version": "2.1",
                    "id": "relationship--00000000-0000-4000-8000-000000000009",
                    "created": "2025-01-01T00:00:00.000Z",
                    "modified": "2025-01-01T00:00:00.000Z",
                    "relationship_type": "detects",
                    "source_ref": "x-mitre-detection-strategy--00000000-0000-4000-8000-000000000006",
                    "target_ref": "attack-pattern--00000000-0000-4000-8000-000000000002",
                }
            ],
        }
        self.write_document(self.document)
        self.worker = StixDecoderWorker()

    def tearDown(self):
        self.temp_dir.cleanup()

    def write_document(self, document):
        self.source.write_text(json.dumps(document), encoding="utf-8")

    def decode(self):
        with patch.dict(
            os.environ, {"STIX_PACKAGE_ROOT": str(self.package_root)}, clear=True
        ):
            return self.worker.execute(_Context(), {})

    def test_valid_stix_21_bundle_preserves_attack_custom_properties(self):
        result = self.decode()
        self.assertEqual(result["source_bytes"], self.source.stat().st_size)
        self.assertEqual(len(result["source_sha256"]), 64)
        self.assertEqual(result["objects"][0]["id"], self.document["objects"][0]["id"])
        self.assertEqual(result["objects"][0]["x_mitre_platforms"], ["Windows"])
        self.assertEqual(result["objects"][0]["x_mitre_deprecated"], False)
        self.assertEqual(
            result["objects"][0]["external_references"][0]["external_id"], "T1000"
        )
        graph_by_id = {item["id"]: item for item in result["graph_objects"]}
        self.assertEqual(len(graph_by_id), 7)
        self.assertIn("relationship--00000000-0000-4000-8000-000000000007", graph_by_id)
        self.assertEqual(graph_by_id["relationship--00000000-0000-4000-8000-000000000007"]["confidence"], 80)
        self.assertEqual(graph_by_id["campaign--00000000-0000-4000-8000-000000000005"]["aliases"], ["Campaign Alias"])
        self.assertEqual(graph_by_id["x-mitre-detection-strategy--00000000-0000-4000-8000-000000000006"]["x_mitre_id"], "DS0001")
        self.assertNotIn("description", graph_by_id["attack-pattern--00000000-0000-4000-8000-000000000002"])
        self.assertNotIn("pattern", graph_by_id.get("indicator--not-present", {}))

    def test_result_is_deterministic(self):
        self.assertEqual(self.decode(), self.decode())

    def test_unapproved_environment_variables_are_rejected(self):
        with patch.dict(
            os.environ,
            {"STIX_PACKAGE_ROOT": str(self.package_root), "HOME": "/tmp"},
            clear=True,
        ):
            with self.assertRaisesRegex(InputError, "unapproved environment"):
                self.worker.execute(_Context(), {})

    def test_duplicate_json_keys_are_rejected(self):
        self.source.write_text('{"type":"bundle","type":"bundle","objects":[]}')
        with self.assertRaises(InputError):
            self.decode()

    def test_malformed_stix_objects_are_rejected(self):
        self.write_document(
            {
                "type": "bundle",
                "objects": [
                    {
                        "type": "attack-pattern",
                        "id": "not-a-stix-id",
                        "created": "not-a-date",
                        "modified": "not-a-date",
                        "name": "Invalid",
                    }
                ],
            }
        )
        with self.assertRaises(InputError):
            self.decode()

    def test_non_21_spec_version_is_rejected(self):
        self.document["spec_version"] = "2.0"
        self.write_document(self.document)
        with self.assertRaises(InputError):
            self.decode()

    def test_source_size_limit_is_checked_before_reading(self):
        with self.source.open("wb") as file:
            file.truncate(MAX_SOURCE_BYTES + 1)
        with self.assertRaises(InputError):
            self.decode()


if __name__ == "__main__":
    unittest.main()

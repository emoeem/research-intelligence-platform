import importlib.util
import json
import os
import sys
import unittest
from pathlib import Path
from unittest.mock import patch

WORKERS_PY = Path(__file__).resolve().parents[1]
sys.path.insert(0, str(WORKERS_PY))

if importlib.util.find_spec("stix2") is not None:
    from stix_interop_worker import InputError, StixInteropWorker
else:
    StixInteropWorker = None
    InputError = Exception


class _Context:
    def check_cancelled(self):
        return None


@unittest.skipIf(StixInteropWorker is None, "stix2 is not installed in this interpreter")
class TestStixInteropWorker(unittest.TestCase):
    def setUp(self):
        self.worker = StixInteropWorker()
        self.bundle = {
            "type": "bundle",
            "id": "bundle--00000000-0000-4000-8000-000000000001",
            "objects": [
                {
                    "type": "identity",
                    "spec_version": "2.1",
                    "id": "identity--00000000-0000-4000-8000-000000000002",
                    "created": "2025-01-01T00:00:00.000Z",
                    "modified": "2025-01-01T00:00:00.000Z",
                    "name": "Example Org",
                    "identity_class": "organization",
                },
                {
                    "type": "marking-definition",
                    "spec_version": "2.1",
                    "id": "marking-definition--00000000-0000-4000-8000-000000000005",
                    "created": "2025-01-01T00:00:00.000Z",
                    "definition_type": "statement",
                    "definition": {"statement": "TLP:CLEAR"},
                },
                {
                    "type": "attack-pattern",
                    "spec_version": "2.1",
                    "id": "attack-pattern--00000000-0000-4000-8000-000000000003",
                    "created": "2025-01-01T00:00:00.000Z",
                    "modified": "2025-01-01T00:00:00.000Z",
                    "name": "Example Technique",
                    "external_references": [
                        {"source_name": "mitre-attack", "external_id": "T1000"}
                    ],
                    "x_mitre_domains": ["enterprise-attack"],
                    "object_marking_refs": ["marking-definition--00000000-0000-4000-8000-000000000005"],
                },
                {
                    "type": "relationship",
                    "spec_version": "2.1",
                    "id": "relationship--00000000-0000-4000-8000-000000000004",
                    "created": "2025-01-01T00:00:00.000Z",
                    "modified": "2025-01-01T00:00:00.000Z",
                    "relationship_type": "uses",
                    "source_ref": "identity--00000000-0000-4000-8000-000000000002",
                    "target_ref": "attack-pattern--00000000-0000-4000-8000-000000000003",
                },
            ],
        }

    def run_worker(self, task):
        with patch.dict(os.environ, {}, clear=True):
            return self.worker.execute(_Context(), task)

    def test_import_preserves_objects_relationships_external_refs_and_custom_props(self):
        result = self.run_worker({"op": "import", "bundle_json": json.dumps(self.bundle)})
        self.assertEqual(result["object_count"], 4)
        self.assertEqual(result["relationship_count"], 1)
        self.assertEqual(result["unresolved_relationship_refs"], [])
        attack = next(item for item in result["objects"] if item["type"] == "attack-pattern")
        self.assertEqual(attack["external_references"][0]["external_id"], "T1000")
        self.assertEqual(attack["x_mitre_domains"], ["enterprise-attack"])
        self.assertEqual(attack["object_marking_refs"], ["marking-definition--00000000-0000-4000-8000-000000000005"])
        self.assertTrue(any(item["type"] == "marking-definition" for item in result["objects"]))
        self.assertFalse(result["write_performed"])

    def test_import_reports_external_relationship_endpoints_without_fabricating_them(self):
        altered = dict(self.bundle)
        altered["objects"] = [self.bundle["objects"][3]]
        result = self.run_worker({"op": "import", "bundle_json": json.dumps(altered)})
        self.assertEqual(len(result["unresolved_relationship_refs"]), 2)

    def test_duplicate_json_keys_are_rejected(self):
        with self.assertRaises(InputError):
            self.run_worker({"op": "import", "bundle_json": '{"type":"bundle","type":"bundle","objects":[]}'})

    def test_duplicate_stix_ids_are_rejected(self):
        duplicate = dict(self.bundle)
        duplicate["objects"] = [self.bundle["objects"][0], self.bundle["objects"][0]]
        with self.assertRaises(InputError):
            self.run_worker({"op": "import", "bundle_json": json.dumps(duplicate)})

    def test_non_21_bundle_is_rejected(self):
        altered = dict(self.bundle, spec_version="2.0")
        with self.assertRaises(InputError):
            self.run_worker({"op": "import", "bundle_json": json.dumps(altered)})

    def test_export_creates_valid_stix_21_bundle_and_roundtrips(self):
        imported = self.run_worker({"op": "import", "bundle_json": json.dumps(self.bundle)})
        exported = self.run_worker({"op": "export", "objects": imported["objects"]})
        self.assertEqual(exported["spec_version"], "2.1")
        self.assertEqual(exported["object_count"], 4)
        self.assertEqual(len(exported["bundle_sha256"]), 64)
        roundtrip = self.run_worker({"op": "import", "bundle_json": exported["bundle_json"]})
        self.assertEqual(roundtrip["object_count"], 4)
        self.assertEqual(roundtrip["relationship_count"], 1)

    def test_export_rejects_unsupported_or_invalid_objects(self):
        with self.assertRaises(InputError):
            self.run_worker({"op": "export", "objects": [{"type": "unknown", "id": "unknown--x"}]})

    def test_export_accepts_attack_extension_types(self):
        """ATT&CK 的 x-mitre-* 不是 STIX 2.1 核心类型，但 ATT&CK 数据与所有
        ATT&CK 消费方都在用。缺了它们，已批准的图谱根本导不出去——检测策略
        是投影映射里的端点类型，它的关系会永远在导出侧失败。"""
        objects = [
            {
                "type": "attack-pattern",
                "spec_version": "2.1",
                "id": "attack-pattern--66666666-6666-4666-8666-666666666666",
                "name": "T1000",
            },
            {
                "type": "x-mitre-detection-strategy",
                "spec_version": "2.1",
                "id": "x-mitre-detection-strategy--77777777-7777-4777-8777-777777777777",
                "name": "DET0001",
            },
            {
                "type": "relationship",
                "spec_version": "2.1",
                "id": "relationship--88888888-8888-4888-8888-888888888888",
                "relationship_type": "detects",
                "source_ref": "x-mitre-detection-strategy--77777777-7777-4777-8777-777777777777",
                "target_ref": "attack-pattern--66666666-6666-4666-8666-666666666666",
            },
        ]
        exported = self.run_worker({"op": "export", "objects": objects})
        self.assertEqual(exported["object_count"], 3)
        self.assertEqual(exported["object_type_counts"]["x-mitre-detection-strategy"], 1)
        # 自定义类型在 stix2 里是 dict，不是对象；id 必须照样被读到。
        bundle = json.loads(exported["bundle_json"])
        ids = {item["id"] for item in bundle["objects"]}
        self.assertIn("x-mitre-detection-strategy--77777777-7777-4777-8777-777777777777", ids)

    def test_export_is_deterministic_for_the_same_objects(self):
        """同一片图谱导出两次必须得到同一个 bundle_id 与同一个语义摘要。

        `bundle_sha256` 允许不同：stix2 会给缺少 created/modified 的对象填
        当前时间。所以导出身份不能建立在字节上，只能建立在内容上。
        """
        objects = [
            {
                "type": "attack-pattern",
                "spec_version": "2.1",
                "id": "attack-pattern--99999999-9999-4999-8999-999999999999",
                "name": "T2000",
            },
            {
                "type": "x-mitre-detection-strategy",
                "spec_version": "2.1",
                "id": "x-mitre-detection-strategy--aaaaaaaa-aaaa-4aaa-8aaa-aaaaaaaaaaaa",
                "name": "DET0002",
            },
        ]
        first = self.run_worker({"op": "export", "objects": objects})
        second = self.run_worker({"op": "export", "objects": objects})
        self.assertEqual(first["bundle_id"], second["bundle_id"])
        self.assertEqual(first["semantic_sha256"], second["semantic_sha256"])
        self.assertEqual(len(first["semantic_sha256"]), 64)

    def test_export_semantic_digest_ignores_object_order(self):
        """语义摘要按 id 排序后计算：调用方排列顺序不同不算不同图谱。"""
        a = {
            "type": "attack-pattern",
            "spec_version": "2.1",
            "id": "attack-pattern--bbbbbbbb-bbbb-4bbb-8bbb-bbbbbbbbbbbb",
            "name": "T2001",
        }
        b = {
            "type": "attack-pattern",
            "spec_version": "2.1",
            "id": "attack-pattern--cccccccc-cccc-4ccc-8ccc-cccccccccccc",
            "name": "T2002",
        }
        forward = self.run_worker({"op": "export", "objects": [a, b]})
        backward = self.run_worker({"op": "export", "objects": [b, a]})
        self.assertEqual(forward["semantic_sha256"], backward["semantic_sha256"])

    def test_export_semantic_digest_changes_with_content(self):
        base = {
            "type": "attack-pattern",
            "spec_version": "2.1",
            "id": "attack-pattern--dddddddd-dddd-4ddd-8ddd-dddddddddddd",
            "name": "T2003",
        }
        changed = dict(base, name="T2003 renamed")
        before = self.run_worker({"op": "export", "objects": [base]})
        after = self.run_worker({"op": "export", "objects": [changed]})
        self.assertNotEqual(before["semantic_sha256"], after["semantic_sha256"])

    def test_import_requires_exact_task_shape(self):
        with self.assertRaises(InputError):
            self.run_worker({"op": "import", "bundle_json": json.dumps(self.bundle), "extra": True})


if __name__ == "__main__":
    unittest.main()

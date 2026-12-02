#!/usr/bin/env python3
"""Offline STIX 2.1 import/export validation worker.

Import is read-only: it validates and normalizes a Bundle and returns typed
objects plus unresolved relationship references. It never writes a database.
Export validates supplied STIX objects and emits a standards-compliant Bundle.
"""
from __future__ import annotations

import hashlib
import uuid
import json
import os
import sys
from collections import Counter
from pathlib import Path
from typing import Any

sys.path.insert(0, str(Path(__file__).resolve().parent / "runtime"))

import stix2
from stix2.v21 import Bundle
from worker_runtime import InputError, WorkerContext, WorkerRuntime

MAX_INPUT_BYTES = 32 * 1024 * 1024
MAX_OBJECTS = 10_000
MAX_OUTPUT_BYTES = 48 * 1024 * 1024
SUPPORTED_EXPORT_TYPES = {
    "attack-pattern", "vulnerability", "malware", "tool", "indicator",
    "report", "relationship", "sighting", "marking-definition", "identity",
    "intrusion-set", "course-of-action", "observed-data", "grouping",
    "note", "opinion", "location", "file", "artifact", "ipv4-addr",
    "ipv6-addr", "domain-name", "url", "email-message", "process",
    "software", "x509-certificate",
    # ATT&CK custom objects. They are not in the STIX 2.1 core spec, so stix2
    # hands them back as plain dicts, but ATT&CK data and every ATT&CK consumer
    # (OpenCTI, Navigator) use them. Without these the approved graph cannot be
    # exported at all: detection strategies are an endpoint type in the
    # projection mapping, so their relationships would always fail here.
    "x-mitre-detection-strategy", "x-mitre-analytic", "x-mitre-data-component",
    "x-mitre-data-source", "x-mitre-tactic", "x-mitre-matrix",
    "x-mitre-collection",
}


def _reject_duplicate_keys(pairs: list[tuple[str, Any]]) -> dict[str, Any]:
    result: dict[str, Any] = {}
    for key, value in pairs:
        if key in result:
            raise ValueError(f"duplicate JSON key {key!r}")
        result[key] = value
    return result


def _parse_bundle(raw: str) -> tuple[Bundle, bytes]:
    if not isinstance(raw, str) or not raw.strip():
        raise InputError("bundle_json must be a non-empty JSON string")
    encoded = raw.encode("utf-8")
    if len(encoded) > MAX_INPUT_BYTES:
        raise InputError(f"STIX input exceeds {MAX_INPUT_BYTES} bytes")
    try:
        document = json.loads(raw, object_pairs_hook=_reject_duplicate_keys)
    except (json.JSONDecodeError, ValueError) as error:
        raise InputError(f"invalid STIX JSON: {error}") from error
    if not isinstance(document, dict) or document.get("type") != "bundle":
        raise InputError("STIX import requires a Bundle object")
    if document.get("spec_version", "2.1") != "2.1":
        raise InputError("only STIX 2.1 Bundles are accepted")
    try:
        bundle = stix2.parse(document, allow_custom=True, version="2.1")
    except (stix2.exceptions.STIXError, TypeError, ValueError) as error:
        raise InputError(f"STIX 2.1 validation failed: {error}") from error
    if not isinstance(bundle, Bundle):
        raise InputError("input did not validate as a STIX 2.1 Bundle")
    if len(bundle.objects) > MAX_OBJECTS:
        raise InputError(f"STIX object count exceeds {MAX_OBJECTS}")
    return bundle, encoded


def _normalized_objects(bundle: Bundle) -> list[dict[str, Any]]:
    result: list[dict[str, Any]] = []
    seen: set[str] = set()
    for obj in bundle.objects:
        try:
            record = json.loads(obj.serialize())
        except (AttributeError, TypeError, ValueError) as error:
            raise InputError(f"unable to serialize validated STIX object: {error}") from error
        object_id = record.get("id")
        if not isinstance(object_id, str) or not object_id:
            raise InputError("every imported STIX object must have an id")
        if object_id in seen:
            raise InputError(f"duplicate STIX object id: {object_id}")
        seen.add(object_id)
        result.append(record)
    result.sort(key=lambda item: (str(item.get("type", "")), str(item.get("id", ""))))
    return result


def _relationship_audit(objects: list[dict[str, Any]]) -> dict[str, Any]:
    ids = {item["id"] for item in objects}
    relationships = [item for item in objects if item.get("type") == "relationship"]
    unresolved: list[dict[str, str]] = []
    for relation in relationships:
        for field in ("source_ref", "target_ref"):
            ref = relation.get(field)
            if isinstance(ref, str) and ref not in ids:
                unresolved.append({"relationship_id": relation["id"], "field": field, "ref": ref})
    unresolved.sort(key=lambda item: (item["relationship_id"], item["field"], item["ref"]))
    return {
        "relationship_count": len(relationships),
        "unresolved_relationship_refs": unresolved,
    }


class StixInteropWorker(WorkerRuntime):
    NAME = "stix-interop-worker"
    VERSION = "0.1.0"
    CAPABILITIES = ["stix2.1.import.validate", "stix2.1.export.validate"]

    def execute(self, ctx: WorkerContext, task: dict) -> dict:
        if set(os.environ) - {"LC_CTYPE"}:
            raise InputError("STIX interop worker received an unapproved environment")
        ctx.check_cancelled()
        operation = task.get("op")
        if operation == "import":
            if set(task) != {"op", "bundle_json"}:
                raise InputError("import accepts only op and bundle_json")
            bundle, raw = _parse_bundle(task["bundle_json"])
            objects = _normalized_objects(bundle)
            counts = dict(sorted(Counter(str(item.get("type", "unknown")) for item in objects).items()))
            audit = _relationship_audit(objects)
            return {
                "operation": "import",
                "spec_version": "2.1",
                "bundle_id": bundle.id,
                "source_sha256": hashlib.sha256(raw).hexdigest(),
                "object_count": len(objects),
                "object_type_counts": counts,
                **audit,
                "objects": objects,
                "write_performed": False,
            }

        if operation == "export":
            if set(task) != {"op", "objects"}:
                raise InputError("export accepts only op and objects")
            objects = task["objects"]
            if not isinstance(objects, list) or not objects:
                raise InputError("export objects must be a non-empty array")
            if len(objects) > MAX_OBJECTS:
                raise InputError(f"STIX object count exceeds {MAX_OBJECTS}")
            parsed = []
            seen: set[str] = set()
            for index, raw_object in enumerate(objects):
                ctx.check_cancelled()
                if not isinstance(raw_object, dict) or raw_object.get("type") not in SUPPORTED_EXPORT_TYPES:
                    raise InputError(f"unsupported STIX export object at index {index}")
                try:
                    item = stix2.parse(raw_object, allow_custom=True, version="2.1")
                except (stix2.exceptions.STIXError, TypeError, ValueError) as error:
                    raise InputError(f"invalid STIX export object at index {index}: {error}") from error
                # `stix2.parse` returns a plain dict for custom types instead of
                # an object, so `getattr` alone loses the id of every ATT&CK
                # extension object and rejects it as "missing id".
                object_id = item.get("id") if isinstance(item, dict) else getattr(item, "id", None)
                if not isinstance(object_id, str) or object_id in seen:
                    raise InputError(f"missing or duplicate STIX object id at index {index}")
                seen.add(object_id)
                parsed.append(item)
            # Bundle id 必须由内容决定，否则每次导出的 Bundle 身份都变，
            # 下游无法用 id 判断"这是不是同一份图谱"。
            bundle_id = "bundle--" + str(
                uuid.uuid5(uuid.NAMESPACE_URL, "\n".join(sorted(seen)))
            )
            try:
                bundle = Bundle(id=bundle_id, objects=parsed, allow_custom=True)
                validated = stix2.parse(bundle.serialize(), allow_custom=True, version="2.1")
                serialized = validated.serialize(pretty=True)
            except (stix2.exceptions.STIXError, TypeError, ValueError) as error:
                raise InputError(f"STIX export Bundle validation failed: {error}") from error
            encoded = serialized.encode("utf-8")
            if len(encoded) > MAX_OUTPUT_BYTES:
                raise InputError(f"STIX export exceeds {MAX_OUTPUT_BYTES} bytes")
            normalized = json.loads(serialized)
            exported_objects = normalized.get("objects", [])
            # `bundle_sha256` 是字节摘要，能验证 bundle_json 未被改动；但 stix2
            # 会给缺 created/modified 的对象填当前时间，所以字节摘要每次运行都
            # 不同。语义摘要只覆盖调用方声明的内容（按 id 排序、键排序），
            # 它才是"这是哪一片图谱"的稳定身份。
            semantic = hashlib.sha256(
                json.dumps(
                    sorted(objects, key=lambda item: str(item.get("id", ""))),
                    sort_keys=True,
                    separators=(",", ":"),
                    ensure_ascii=False,
                ).encode("utf-8")
            ).hexdigest()
            return {
                "operation": "export",
                "spec_version": "2.1",
                "bundle_id": normalized.get("id"),
                "bundle_json": serialized,
                "bundle_sha256": hashlib.sha256(encoded).hexdigest(),
                "semantic_sha256": semantic,
                "object_count": len(exported_objects),
                "object_type_counts": dict(sorted(Counter(
                    str(item.get("type", "unknown")) for item in exported_objects
                ).items())),
                "write_performed": False,
            }

        raise InputError("op must be either 'import' or 'export'")


if __name__ == "__main__":
    StixInteropWorker().serve()

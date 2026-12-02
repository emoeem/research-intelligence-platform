#!/usr/bin/env python3
"""Validate the pinned MITRE ATT&CK STIX bundle and return bounded objects."""

import hashlib
import json
import os
import sys
from pathlib import Path

sys.path.insert(0, str(Path(__file__).resolve().parent / "runtime"))

import stix2
from stix2.v21 import AttackPattern, Bundle
from worker_runtime import InputError, WorkerContext, WorkerRuntime

MAX_SOURCE_BYTES = 256 * 1024 * 1024
MAX_OBJECTS = 50_000
MAX_ATTACK_PATTERNS = 10_000
SOURCE_FILENAME = "enterprise-attack.json"
ATTACK_PATTERN_FIELDS = (
    "type",
    "id",
    "created",
    "modified",
    "name",
    "description",
    "revoked",
    "external_references",
    "kill_chain_phases",
    "x_mitre_platforms",
    "x_mitre_domains",
    "x_mitre_is_subtechnique",
    "x_mitre_deprecated",
    "x_mitre_detection",
)
GRAPH_OBJECT_FIELDS = {
    "attack-pattern": ("type", "id", "name", "external_references", "revoked", "x_mitre_deprecated"),
    "vulnerability": ("type", "id", "name", "external_references", "revoked"),
    "malware": ("type", "id", "name", "is_family", "malware_types", "external_references", "revoked"),
    "tool": ("type", "id", "name", "tool_types", "external_references", "revoked"),
    "intrusion-set": ("type", "id", "name", "aliases", "external_references", "revoked"),
    "indicator": ("type", "id", "name", "pattern_type", "valid_from", "valid_until", "external_references", "revoked"),
    "course-of-action": ("type", "id", "name", "external_references", "revoked"),
    "campaign": ("type", "id", "name", "aliases", "first_seen", "last_seen", "external_references", "revoked"),
    "x-mitre-detection-strategy": ("type", "id", "name", "x_mitre_id", "external_references", "revoked", "x_mitre_deprecated"),
    "relationship": ("type", "id", "relationship_type", "source_ref", "target_ref", "created", "modified", "revoked", "confidence"),
}


def _reject_duplicate_keys(pairs: list[tuple[str, object]]) -> dict[str, object]:
    result: dict[str, object] = {}
    for key, value in pairs:
        if key in result:
            raise ValueError(f"duplicate JSON key {key!r}")
        result[key] = value
    return result


class StixDecoderWorker(WorkerRuntime):
    NAME = "stix-decoder-worker"
    VERSION = "0.1.0"
    CAPABILITIES = []

    def execute(self, ctx: WorkerContext, task: dict) -> dict:
        if task:
            raise InputError("STIX decoder does not accept task fields")
        # Python may add LC_CTYPE when it coerces the locale in an empty environment.
        if set(os.environ) - {"STIX_PACKAGE_ROOT", "LC_CTYPE"}:
            raise InputError("STIX decoder received an unapproved environment")
        ctx.check_cancelled()
        package_root_value = os.environ.get("STIX_PACKAGE_ROOT")
        if not package_root_value:
            raise InputError("STIX_PACKAGE_ROOT is required")
        try:
            package_root = Path(package_root_value).resolve(strict=True)
        except OSError as error:
            raise InputError(f"Unable to resolve STIX package root: {error}") from error
        if not package_root.is_dir():
            raise InputError("STIX_PACKAGE_ROOT must be a directory")

        try:
            source_path = (package_root / SOURCE_FILENAME).resolve(strict=True)
        except OSError as error:
            raise InputError(f"Unable to resolve ATT&CK STIX source: {error}") from error
        if not source_path.is_relative_to(package_root) or not source_path.is_file():
            raise InputError("ATT&CK STIX source must be a file inside the pinned package")
        source_size = source_path.stat().st_size
        if not 0 < source_size <= MAX_SOURCE_BYTES:
            raise InputError(
                f"ATT&CK STIX source size must be in 1..={MAX_SOURCE_BYTES} bytes"
            )
        try:
            source_bytes = source_path.read_bytes()
            source_text = source_bytes.decode("utf-8")
        except (OSError, UnicodeDecodeError) as error:
            raise InputError(f"Unable to read UTF-8 STIX bundle: {error}") from error
        if len(source_bytes) != source_size:
            raise InputError("ATT&CK STIX source changed while it was being read")

        ctx.check_cancelled()
        try:
            document = json.loads(source_text, object_pairs_hook=_reject_duplicate_keys)
        except (json.JSONDecodeError, ValueError) as error:
            raise InputError(f"Invalid STIX JSON bundle: {error}") from error
        if not isinstance(document, dict) or document.get("type") != "bundle":
            raise InputError("STIX document must be a bundle object")
        spec_version = document.get("spec_version")
        if spec_version is not None and spec_version != "2.1":
            raise InputError("STIX bundle spec_version must be 2.1 when present")
        try:
            bundle = stix2.parse(document, allow_custom=True, version="2.1")
        except (stix2.exceptions.STIXError, TypeError, ValueError) as error:
            raise InputError(f"Invalid STIX bundle: {error}") from error
        if not isinstance(bundle, Bundle):
            raise InputError("STIX document must be a STIX 2.1 Bundle")
        objects = bundle.objects
        if not isinstance(objects, list) or len(objects) > MAX_OBJECTS:
            raise InputError(f"STIX bundle object count exceeds {MAX_OBJECTS}")

        attack_patterns = []
        graph_objects = []
        for stix_object in objects:
            ctx.check_cancelled()
            object_type = (
                stix_object.get("type")
                if isinstance(stix_object, dict)
                else getattr(stix_object, "type", None)
            )
            if object_type not in GRAPH_OBJECT_FIELDS:
                continue
            record = (
                json.loads(stix_object.serialize())
                if callable(getattr(stix_object, "serialize", None))
                else dict(stix_object)
            )
            if object_type == "attack-pattern":
                if not isinstance(stix_object, AttackPattern):
                    raise InputError("STIX attack-pattern was not validated as a 2.1 object")
                attack_patterns.append(
                    {
                        key: record[key]
                        for key in ATTACK_PATTERN_FIELDS
                        if key in record
                    }
                )
            graph_objects.append(
                {
                    key: record[key]
                    for key in GRAPH_OBJECT_FIELDS[object_type]
                    if key in record
                }
            )
        if len(attack_patterns) > MAX_ATTACK_PATTERNS:
            raise InputError(
                f"ATT&CK attack-pattern count exceeds {MAX_ATTACK_PATTERNS}"
            )
        attack_patterns.sort(key=lambda item: item.get("id", ""))
        graph_objects.sort(key=lambda item: (item.get("type", ""), item.get("id", "")))
        ctx.check_cancelled()
        return {
            "source_sha256": hashlib.sha256(source_bytes).hexdigest(),
            "source_bytes": len(source_bytes),
            "object_count": len(objects),
            "objects": attack_patterns,
            "graph_objects": graph_objects,
        }


if __name__ == "__main__":
    StixDecoderWorker().serve()

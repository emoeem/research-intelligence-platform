#!/usr/bin/env python3
"""Regression: plugin knowledge statistics must be scoped to a plugin version."""
import importlib.util
import json
import sqlite3
from pathlib import Path

SERVER = Path(__file__).with_name("rp_server.py")
spec = importlib.util.spec_from_file_location("rp_server_stats_test", SERVER)
assert spec and spec.loader
module = importlib.util.module_from_spec(spec)
spec.loader.exec_module(module)

conn = sqlite3.connect(":memory:")
conn.row_factory = sqlite3.Row
conn.execute("""CREATE TABLE knowledge_source_entry (
    plugin_id TEXT NOT NULL,
    plugin_version TEXT NOT NULL,
    review_status TEXT NOT NULL,
    entry_kind TEXT NOT NULL,
    last_seen_at TEXT NOT NULL,
    source_url TEXT NOT NULL DEFAULT 'https://source.test',
    source_commit TEXT
)""")
conn.execute("""CREATE TABLE knowledge_source_rights (
    plugin_id TEXT NOT NULL,
    plugin_version TEXT NOT NULL,
    source_url TEXT NOT NULL,
    source_commit TEXT NOT NULL DEFAULT '',
    rights_status TEXT NOT NULL
)""")
conn.executemany(
    "INSERT INTO knowledge_source_entry VALUES (?, ?, ?, ?, ?, 'https://source.test', NULL)",
    [
        ("knowledge.example", "0.1.0", "APPROVED", "catalog_entry", "2026-11-24T00:00:00Z"),
        ("knowledge.example", "0.1.0", "DISCOVERED", "catalog_entry", "2026-11-24T00:00:00Z"),
        ("knowledge.example", "0.2.0", "APPROVED", "catalog_entry", "2026-11-26T00:00:00Z"),
        ("knowledge.example", "0.3.0", "APPROVED", "catalog_entry", "2026-11-27T00:00:00Z"),
    ],
)
conn.executemany(
    "INSERT INTO knowledge_source_rights VALUES (?, ?, 'https://source.test', '', ?)",
    [
        ("knowledge.example", "0.1.0", "APPROVED"),
        ("knowledge.example", "0.2.0", "APPROVED"),
        ("knowledge.example", "0.3.0", "REVOKED"),
    ],
)

result = module.knowledge_source_stats(conn)
assert result["available"] is True
versions = result["stats"]["knowledge.example"]
assert versions["0.1.0"]["review"] == {"APPROVED": 1, "DISCOVERED": 1}
assert versions["0.1.0"]["entry_kinds"] == {"catalog_entry": 2}
assert versions["0.1.0"]["last_seen_at"] == "2026-11-24T00:00:00Z"
assert versions["0.2.0"]["review"] == {"APPROVED": 1}
assert versions["0.2.0"]["entry_kinds"] == {"catalog_entry": 1}
assert versions["0.2.0"]["last_seen_at"] == "2026-11-26T00:00:00Z"
assert "0.3.0" not in versions, "revoked source rights must hide the snapshot"

without_rights = sqlite3.connect(":memory:")
without_rights.row_factory = sqlite3.Row
without_rights.execute("""CREATE TABLE knowledge_source_entry (
    plugin_id TEXT, plugin_version TEXT, review_status TEXT,
    entry_kind TEXT, last_seen_at TEXT
)""")
missing_rights = module.knowledge_source_stats(without_rights)
assert missing_rights == {
    "available": False,
    "reason": "knowledge_source_rights_missing",
}

api_conn = sqlite3.connect(":memory:")
api_conn.row_factory = sqlite3.Row
api_conn.executescript("""
CREATE TABLE plugin (
    plugin_id TEXT, name TEXT, version TEXT, state TEXT, license TEXT, is_active INTEGER
);
CREATE TABLE knowledge_source_entry (
    plugin_id TEXT, plugin_version TEXT, corpus_id TEXT, entry_kind TEXT, item_key TEXT,
    title TEXT, description TEXT, category_path_json TEXT, canonical_url TEXT,
    license_status TEXT, rights_policy TEXT, review_status TEXT, source_commit TEXT,
    source_url TEXT, source_location_json TEXT, body_bytes INTEGER, first_seen_at TEXT,
    last_seen_at TEXT, meta_json TEXT
);
CREATE TABLE knowledge_source_rights (
    plugin_id TEXT, plugin_version TEXT, source_url TEXT, source_commit TEXT,
    rights_status TEXT, storage_scope TEXT, license_identifier TEXT
);
INSERT INTO plugin VALUES ('knowledge.example', 'Example', '0.1.0', 'ENABLED', 'MIT', 1);
""")
api_rows = [
    ("knowledge.example", "0.1.0", "c", "nuclei_template", "allowed", "Allowed metadata",
     "{}", "https://source.test/allowed", "metadata_only", "APPROVED", 128,
     '{"nuclei_template":{"body":"must not be exposed"}}'),
    ("knowledge.example", "0.1.0", "c", "nuclei_template", "revoked", "Revoked metadata",
     "{}", "https://source.test/revoked", "approved_only", "APPROVED", 256,
     '{"nuclei_template":{"body":"revoked content"}}'),
]
for (plugin, version, corpus, kind, key, title, source_location, source_url,
     rights_policy, review, body_bytes, meta_json) in api_rows:
    api_conn.execute(
        "INSERT INTO knowledge_source_entry VALUES "
        "(?, ?, ?, ?, ?, ?, 'Description', '[]', ?, 'MIT', ?, ?, NULL, ?, ?, ?, "
        "'2026-11-27T00:00:00Z', '2026-11-27T00:00:00Z', ?)",
        (plugin, version, corpus, kind, key, title, source_url, rights_policy,
         review, source_url, source_location, body_bytes, meta_json),
    )
api_conn.executemany(
    "INSERT INTO knowledge_source_rights VALUES "
    "('knowledge.example', '0.1.0', ?, '', ?, ?, 'MIT')",
    [
        ("https://source.test/allowed", "APPROVED", "metadata_only"),
        ("https://source.test/revoked", "REVOKED", "none"),
    ],
)
payload = module._knowledge_sources_payload(api_conn, {})
assert payload["total"] == 1
item = payload["items"][0]
assert item["item_key"] == "allowed"
assert item["body_bytes"] == 0
assert item["nuclei_template"] == {}, "metadata-only rights must not expose raw metadata"
assert item["rights_storage_scope"] == "metadata_only"
print("PASS: knowledge source statistics are isolated by plugin version")

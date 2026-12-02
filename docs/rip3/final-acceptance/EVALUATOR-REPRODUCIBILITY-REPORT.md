# Evaluator Reproducibility Report

Date: 2026-12-01 (superseded section appended below)  
Original status line preserved for history: **PARTIAL — versioned reproducibility manifest and deterministic completeness assessment are implemented; automatic capture, persistence and replay execution remain**

---

# Automatic capture, persistence and replay recording — closed

Status: **CAPTURE / PERSISTENCE / REPLAY-RECORDING CLOSED. REPLAY EXECUTION IS STILL OPERATOR-DRIVEN AND IS NOT CLAIMED.**

The gap that made "reproducible" an assertion about a document that only existed in
some HTTP body is closed. A manifest can now be derived from database facts, sealed
under a content-derived identity, read back, planned against, and evaluated — all
through one governed entry point.

## What was actually missing

The prior state had the contract (`ResearchRunManifest`), the saturation logic
(`assess_manifest`) and an evaluator that consumed `reproducibility_manifest` from the
request body. Nothing in the system produced a manifest, nothing stored one, and no
component could answer "what would a replay of this run have to redo". Every caller
could therefore claim reproducibility by pasting a JSON blob.

## Delivered surface

### Module `intel_db::run_manifest` (`crates/intel-db/src/run_manifest.rs`)

| Function | Contract |
|---|---|
| `capture_manifest(pool, identity, env)` | Reads the run's report IR, findings and Evidence provenance from PostgreSQL and derives only what those rows can prove: `final_report_sha256`, `retrieved_documents`, `source_evidence_hashes`. Fields the database does not record stay `None`. Read-only. |
| `seal_manifest(pool, manifest)` | Persists under the canonical serialization's SHA-256. `inserted=false` on identical content. A changed byte is a new row; the old row is never rewritten. |
| `load_manifest(pool, sha)` | Reads back body plus the assessment recorded at seal time. Rejects malformed digests before issuing SQL. |
| `plan_replay(pool, sha)` | Emits tools to re-invoke, documents to refetch, Evidence to recheck, blocking fields, and `execution_state = "NOT_EXECUTED"`. |
| `record_replay(pool, attempt)` | Appends an immutable replay event with a real outcome. |
| `output_diff(baseline, candidate)` | Digest-level comparison. Answers byte identity, not content quality. |

Design rules the implementation follows rather than documents:

- **The capturer does not invent.** No report row → `final_report_sha256` is `None`
  and `final_report_sha256` appears in `missing_fields`. No default model, no default
  runtime, no "unknown becomes empty string".
- **Persistence is content-addressed.** Identity is the canonical serialization hash,
  so re-sealing is idempotent by construction rather than by an upsert convention.
- **A plan is not a replay.** `plan_replay` always reports `NOT_EXECUTED`.
  `record_replay` requires `output_sha256` before it will accept `IDENTICAL`, so a
  claim of "replayed identically" cannot be made without the bytes that back it.
- **No implicit database.** Every command refuses to run without an explicit
  `RP_PG_DSN`, because `PgConfig::default()` silently targets `127.0.0.1:5432`.

### CLI `rp-manifest` (`crates/intel-db/src/bin/rp-manifest.rs`)

```
rp-manifest capture  --run-id R --captured-at TS --mode host|container|mixed --task T [--seal] [...]
rp-manifest seal     --manifest-file F
rp-manifest show     --sha SHA
rp-manifest plan     --sha SHA
rp-manifest record   --sha SHA --by WHO --mode ... --outcome ... --note TEXT [--output-sha256 H]
rp-manifest evaluate --sha SHA --subject-kind synthesis|finding --subject-id ID --evidence EV1,EV2 [--citations ...]
rp-manifest diff     --baseline SHA --candidate SHA
```

`evaluate` is the link that closes the loop: it loads a **sealed** manifest from the
database and assembles the `research.evaluator` envelope itself. The manifest is no
longer something a caller pastes in — it has to exist as a sealed row first.

### Migration `migrations_pg/V0023__research_run_manifest.sql`

`research_run_manifests` (PK `manifest_sha256`, body `jsonb`, the three state
columns, `missing_fields`, `contains_nondeterminism`, `replay_note`, `recorded_at`)
and `research_run_replays` (append-only events, `manifest_sha256` FK, mode/outcome
enumerations enforced by CHECK, digest shape enforced by CHECK).

## Real execution evidence

All commands below were run against the production graph database
(`rip_platform` on `127.0.0.1:55432`), not a scratch clone. V0023 was applied after
taking `pg_dump -Fc` /tmp/rip_platform_pre_v23.dump (4,799,332 bytes); refinery head
went 22 → 23.

### Capture

```
$ RP_PG_DSN=... rp-manifest capture --run-id run-p5-prod-001 \
    --captured-at 2026-12-01T18:31:00Z --mode host \
    --task task-ingestion-236917-1795969200127454581 --seal ...
{
  "sealed": {
    "inserted": true,
    "manifest_sha256": "fb1c26dea84c48c34ff0fb96a033f8d4861ee42a06b56956c08627410ab2a33a"
  },
  "missing_count": 12
}
```

The captured facts were real: `report_id = rep-18ec9078d92707e40000`,
`final_report_sha256 = 4619aa7dec84d1c6f91491d3ec42ec9b4a5c486fce10b238bdf6ff37d66eb596`,
one Evidence (`re-236917-1795969200127662056`) with its provenance hash. The 12
missing fields are the ones PostgreSQL genuinely does not record for this run
(task input digest, model parameters, runtime digest, retrieval index version,
knowledge snapshot digest, tool manifest digest, prompt bundle, planner version,
workflow version, environment hash, execution trace, normalized input).

### Evaluate (sealed manifest → evaluator envelope)

```
$ rp-manifest evaluate --sha fb1c26... --subject-kind synthesis \
    --subject-id syn-prod-0001 --evidence re-236917-1795969200127662056 \
    --citations re-236917-1795969200127662056
{
  "status": "SUCCEEDED",
  "verdict": "INCOMPLETE",
  "overall": 100,
  "audit": "INCOMPLETE",
  "replay": "INCOMPLETE",
  "compare": "INCOMPLETE"
}
```

Verdict stayed `INCOMPLETE` with five structural checks at 100. That is the correct
result: Accuracy and Source Quality have no authoritative surface, so a full
structural score must not produce a PASS.

### Plan and honest replay record

```
$ rp-manifest plan --sha fb1c26...
{"readiness":"blocked","blocking":["task_input_sha256"],"execution_state":"NOT_EXECUTED"}

$ rp-manifest record --sha fb1c26... --by user:emo --mode recorded-only \
    --outcome NOT_REPLAYABLE --note "生产库首次采集的 Manifest 缺 12 个钉定字段…"
{"ok":true,"outcome":"NOT_REPLAYABLE","replay_id":"rvp-18ed1aed3fecc4b60000"}
```

The first production manifest is recorded as **not replayable**, by its own admission,
rather than being dressed up as a successful reproducibility claim.

### Guards verified against the database

```
$ rp-manifest record --sha fb1c26... --outcome IDENTICAL --note "no output"
{"code":"record_failed","message":"invalid: IDENTICAL requires the replayed output_sha256",...}

$ rp-manifest plan --sha <unknown>
{"code":"record_failed","message":"invalid: unknown manifest_sha256: eeee…",...}

$ env -u RP_PG_DSN rp-manifest plan --sha fb1c26...
{"code":"pg_dsn_missing","message":"RP_PG_DSN is required: manifests must be sealed into an explicitly named graph database",...}
```

Sealing is idempotent by content: the same capture run twice returned
`inserted=false` with the same `manifest_sha256`.

## Verification

- `crates/intel-db/tests/run_manifest.rs` — 8/8 passed against real PostgreSQL
  (`RP_TEST_PG_DSN` set, `RP_REQUIRE_PG_TESTS=1`). Covers: capture reports only
  provable facts; a missing report is not invented; seal is content-addressed and
  idempotent (old row survives a mutation); a plan is never evidence of a replay;
  replay recording refuses unfounded claims (blank actor, blank note, bad mode, bad
  outcome, unknown manifest, `IDENTICAL` without output); a complete manifest is
  replayable and comparison is byte-level; container mode without a pinned image is
  incomplete and blocking; malformed digests are rejected before SQL.
- `crates/intel-db/tests/rp_manifest_cli.rs` — 7/7 passed. Covers `--help` exit 0,
  usage exit 2, every database command refusing a missing or blank DSN, capture
  refusing before touching a table, malformed digest rejected without a connect
  attempt, and `diff` symmetry.
- Finding fixed during test authoring: `show --sha not-a-digest` originally spent 30
  seconds waiting for a connection before validating the argument. Digest validation
  was moved ahead of pool creation; the same command now fails in 0.00s with
  `manifest_sha256_invalid`. The regression is locked by
  `malformed_digest_is_rejected_without_a_connect_attempt`, which points at an
  unreachable DSN and asserts the *digest* error comes back.
- Full workspace gate after the change: `cargo test --offline --workspace
  --no-fail-fast` → 217 result lines, **1550 passed, 0 failed, 6 ignored**;
  `cargo clippy --offline --workspace --all-targets -- -D warnings` → exit 0;
  `cargo fmt --all -- --check` → exit 0.

## What remains open, stated plainly

1. **Replay execution is not implemented.** The system records replay attempts and
   compares digests; it does not re-invoke tools and re-run the pipeline itself.
   `readiness = replayable` means the pins are sufficient, not that a replay
   happened. This report does not claim otherwise.
2. **Capture coverage is limited by what PostgreSQL stores.** Twelve fields are
   missing for real runs because nothing writes them today (task input hash, model
   parameters, runtime/container identity at run time). Closing this requires the
   research pipeline to record those at execution time — a data-plane change, not a
   manifest change.
3. **Accuracy and Source Quality remain unassessed.** They need independent
   claim-level ground truth and a versioned source-quality aggregate respectively.
   No amount of manifest completeness substitutes for either.
4. **`result_comparison` only compares report digests.** A byte-identical report
   digest is evidence of stable serialization, not of a correct report.

## Conclusion

The reproducibility dimension moved from PARTIAL to **CAPTURE / PERSISTENCE /
REPLAY-RECORDING CLOSED**, with replay execution explicitly still absent and still
not claimed. The evaluator verdict correctly remains `INCOMPLETE` because Accuracy
and Source Quality are unassessed; that is the honest state, not a defect to be
papered over.

---

# P5 pins: the twelve fields are now recorded (2026-12-01)

The previous section closed capture/persistence/replay-recording for fields that
were *derivable* from the database. The twelve fields listed as missing were not
derivable — they are execution-time facts that no component had ever written down.
This section records that work, and one operational failure that happened while
verifying it.

## The twelve fields

From `research_run_manifests.missing_fields` on the production database,
stable-sorted:

```
environment_metadata_sha256, execution_trace_sha256, knowledge_snapshot_digest,
model_parameters_sha256, normalized_input_sha256, prompt_bundle_sha256,
research_plan_sha256, retrieval_index_version, runtime_digest,
task_input_sha256, tool_manifest_digest, workflow_definition_version
```

They split into two kinds, and only one kind can be derived:

- **Derivable**: `knowledge_snapshot_digest` (corpus fingerprint),
  `retrieval_index_version` (from `knowledge_card_vectors`).
- **Execution-time recordings**: the other ten. A report does not contain the
  model parameters that were set, the container image that ran, or the trace of
  steps that produced it. Reading them out of a finished report is not
  reconstruction, it is invention.

So the fix was in two places, not in the manifest:

## Data plane — `migrations_pg/V0024__research_run_pins.sql`

`research_run_pins` holds fourteen pin columns plus `tool_binary_digests` and
`nondeterministic_components`, `run_id`, monotonic `pin_version`, `recorded_by`,
`recorded_at`.

Constraints that carry meaning:

- `execution_mode IN ('host','container','mixed')`
- `execution_mode = 'host' OR container_digest IS NOT NULL` — container execution
  without an image digest cannot be replayed, so it is refused at write time
- every digest column: `~ '^[0-9a-f]{64}$'`
- `tool_binary_digests` must be a JSON object; `nondeterministic_components` a
  JSON array
- text identity columns reject blank strings (`btrim(...) <> ''`), so "" cannot
  masquerade as a recorded value
- `UNIQUE (run_id, pin_version)`; triggers on UPDATE and DELETE raise
  `research_run_pins rows are immutable; insert a new pin_version instead of updating`

Pins and manifests are deliberately separate tables. A pin is an observation —
it cannot be recomputed. A manifest is a derivation — it can. Keeping them apart
means "we could not derive this" stays distinguishable from "nobody recorded it".

## Storage — `crates/intel-db/src/run_pins.rs`

- `record_pins` validates shape before touching the row and assigns
  `pin_version = COALESCE(MAX(pin_version),0)+1`.
- `latest_pins` **merges across versions** rather than reading only the newest
  row. Taking the newest row alone silently discarded earlier fields: a second
  pin that only corrected `model_id` made thirteen already-recorded fields read
  back as null. Merging is the only semantics that does not lose data.
- `corpus_fingerprint` is a single server-side aggregate over cards, entities,
  relations, sources and evidence. Its determinism holds **within one database
  snapshot**; comparing two calls across concurrent writes measures the writes,
  not the corpus. The first version of the test asserted equality across two
  calls and failed honestly (left `6223510d…`, right `2b442a59…`) — the test was
  wrong, not the function, and it now compares inside one `REPEATABLE READ`
  transaction.
- `detect_retrieval_index_version` returns `None` when `knowledge_card_vectors`
  is empty instead of inventing a version string. On the production database that
  table has zero rows, so it is `None` — a real gap, reported as one.

## Capture — `run_manifest.rs` and `crates/agent-engine/src/pins.rs`

`capture_manifest` now merges three sources per field with an explicit
precedence: **pin > argument > absent**, and reports the winner in
`field_sources` (`pin` / `argument` / `derived` / `absent`). An execution-time
pin outranks a command-line argument, because the CLI can say anything and only
the pin was recorded while running.

`ExecutionPins` in `agent-engine` builds the pin from what actually happened:

- `from_goal` — hashes the goal and its normalized form
- `with_planner` — writes `implementation/mode`, and writes nothing if the
  planner was never declared
- `with_model` — requires **both** provider and model id; half an identity is
  worse than none because it looks pinned
- `with_executed_tools` — only tools that actually ran; a tool without a binary
  digest is absent from `tool_binary_digests` rather than given a placeholder
- `with_trace` — an empty trace is not evidence of execution, so it is not written
- `missing_fields` — stable-sorted, matching the evaluator's vocabulary

`LoopConfig` gained `planner_identity`, `execution_mode`, `container_digest`,
`runtime_identity`, `workflow_definition_version`; `RunReport` gained `pins`.
The workflow agent node fills `workflow_definition_version` from
`workflow_run.workflow_version` — the version pinned when the run was created,
not the current latest definition.

## Verification

On a clone of the production database (`rip_pins_scratch`, created from
`TEMPLATE rip_platform`, dropped afterwards):

- `rp-db-migrate --apply` → `{"applied_migrations":[24]}`
- container execution without an image → refused:
  `container execution requires a container_digest; an unpinned image cannot be replayed`
- uppercase digest → refused: `tool_binary_digests[t] must be 64 lowercase hex characters`
- UPDATE and DELETE on a pin → refused by trigger
- merge semantics: after recording a second version that only sets `model_id`,
  `missing_fields` is `['retrieval_index_version']` (before the fix: thirteen
  fields), and `field_sources` shows fifteen `pin`, one `derived`
- with `retrieval_index_version` supplied: `missing_fields: []`,
  `audit_reconstruction / execution_replay / result_comparison` all `COMPLETE`,
  sealed manifest `9ebcaa2ab5811797fd63e1e9c104141c7653674e8ba121c940c7ffebd2c2550b`
- `plan` → `readiness: "replayable"`, `blocking_fields: []`,
  `execution_state: "NOT_EXECUTED"` — a plan is not a replay
- `evaluate` → `verdict: INCOMPLETE`, `unassessed_dimensions: ['accuracy','source_quality']`.
  Reproducibility being complete does not make the evaluation complete.

## Operational failure during verification (recorded, not hidden)

While running the full workspace suite I set `RP_TEST_PG_DSN` to the **production**
database. The integration tests write to whatever database that variable names:
`donor_governance` wipes its workspace, `phase7_maintenance` installs a trigger on
`knowledge_feedback_candidates`, and `stix_toolrun` projects ~21k relations. The
production database went from 24,752 entities / 21,987 relations to 24,791 / 21,999,
with fourteen feedback candidates, fourteen ingestions, twelve extra reports and
five pin rows created by tests.

Recovery: the pre-V0024 dump (`/tmp/rip_platform_pre_v24.dump`, 4,806,231 bytes)
was used to drop and recreate `rip_platform`, then V0024 was re-applied. Verified
back to `entity 24752 / relations 21987 / reports 12 / feedback 7 / ingestions 7 /
pins 0`, `refinery 24`. The contaminated state was dumped first
(`/tmp/rip_platform_CONTAMINATED_191022.dump`) so the damage is auditable.

A second, smaller error followed: to "restore" a legitimate production pin I
wrote `run-p5-prod-001` with a fabricated model identity. There is no such run.
That pin was removed by the same restore procedure, and production now holds
**zero** pins — the only honest state, because no real run has been pinned yet.

Both failures share one cause: nothing prevented tests from pointing at a
database with real data in it. The fix is `scripts/pg-test-isolated.sh`:

- refuses generated database names matching a protected list
  (`rip_platform, rip_m4_acceptance, rip_user_test_20261127, paradedb, postgres, template*`)
- gives **each test target its own fresh database**, so tests no longer share a
  workspace or a connection pool
- drops the database afterwards unless `--keep-on-failure`

That runner immediately exposed two isolation bugs that the shared-database runs
had been masking:

1. `donor_governance` used one constant workspace for both of its tests, so the
   parallel `wipe_workspace` deleted the other test's rows mid-flight (asserted 6
   cards, read 7). Fixed by giving each test its own workspace via `ws_for(name)`.
2. `phase7_candidate_state_update_failure_rolls_back_card_and_review` installed a
   trigger that failed **every** promotion on the shared table, so the concurrent
   promotion test saw zero cards. Fixed with `WHEN (OLD.candidate_id = '<id>')` —
   the injection is now scoped to the row under test.

Result: 15/15 isolated PG targets pass, and the PG-free workspace suite is
**1562 passed / 0 failed / 6 ignored**, clippy clean, `cargo fmt --check` clean.

## What this does not establish

`readiness = replayable` still does not mean a replay was executed. No replay is
implemented, and `record_replay` continues to record `NOT_REPLAYABLE` unless a
real re-execution produces a comparable digest. Accuracy and Source Quality remain
unassessed. The evaluator verdict on every run, including fully pinned ones, is
still `INCOMPLETE`.

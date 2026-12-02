-- V0024: 运行执行期钉定（P5 钉定字段补齐的数据面）。
--
-- 背景：V0023 建了 research_run_manifests，但真实运行的 12 个钉定字段没有任何
-- 组件在执行时写入，于是生产 Manifest 只能永远是 INCOMPLETE。缺的不是表结构，
-- 是**记录动作**。本迁移建执行期钉定的落库面：一次运行在执行时写下它用的
-- 任务输入摘要、plan 摘要、planner/prompt/model 身份、工具二进制摘要、运行时
-- 与容器摘要、执行轨迹摘要。
--
-- 设计纪律：
-- 1. 与 research_run_manifests 分离。Manifest 是**采集结果**（从事实推导，可
--    重算）；pins 是**执行期原始记录**（不可重算，只能观测）。混在一张表里会
--    让「推导不出来」和「没记录」变得无法区分。
-- 2. pins 一经写入不可 UPDATE。同一 run 要改钉定只能写新行并递增 pin_version，
--    否则「重放不能改变历史」这条就不成立。
-- 3. 所有摘要列强制 64 位小写 hex，空串不算「有值」——空串是「假装记录了」。
-- 4. 不存凭据。model_api_key / token 这类字段一律没有列。

CREATE TABLE IF NOT EXISTS research_run_pins (
    pin_id text PRIMARY KEY,
    run_id text NOT NULL,
    pin_version integer NOT NULL DEFAULT 1,
    -- 执行期任务输入面。
    task_input_sha256 text,
    normalized_input_sha256 text,
    -- 计划与提示面。
    research_plan_sha256 text,
    planner_version text,
    prompt_bundle_sha256 text,
    -- 模型面。
    model_provider text,
    model_id text,
    model_parameters_sha256 text,
    -- 工具与运行时面。
    tool_manifest_digest text,
    tool_binary_digests jsonb NOT NULL DEFAULT '{}'::jsonb,
    execution_mode text NOT NULL,
    runtime_digest text,
    container_digest text,
    -- 检索与语料面。
    retrieval_index_version text,
    knowledge_snapshot_digest text,
    -- 执行与工作流面。
    workflow_definition_version text,
    execution_trace_sha256 text,
    environment_metadata_sha256 text,
    nondeterministic_components jsonb NOT NULL DEFAULT '[]'::jsonb,
    -- 记录溯源（谁在什么时刻记的）。
    recorded_by text NOT NULL,
    recorded_at timestamp with time zone NOT NULL DEFAULT now(),
    CONSTRAINT research_run_pins_version_check CHECK (pin_version >= 1),
    CONSTRAINT research_run_pins_mode_check
        CHECK (execution_mode IN ('host', 'container', 'mixed')),
    CONSTRAINT research_run_pins_recorder_check CHECK (btrim(recorded_by) <> ''),
    CONSTRAINT research_run_pins_tool_digests_check
        CHECK (jsonb_typeof(tool_binary_digests) = 'object'),
    CONSTRAINT research_run_pins_nondeterminism_check
        CHECK (jsonb_typeof(nondeterministic_components) = 'array'),
    CONSTRAINT research_run_pins_task_input_shape CHECK (
        task_input_sha256 IS NULL OR task_input_sha256 ~ '^[0-9a-f]{64}$'),
    CONSTRAINT research_run_pins_normalized_input_shape CHECK (
        normalized_input_sha256 IS NULL OR normalized_input_sha256 ~ '^[0-9a-f]{64}$'),
    CONSTRAINT research_run_pins_plan_shape CHECK (
        research_plan_sha256 IS NULL OR research_plan_sha256 ~ '^[0-9a-f]{64}$'),
    CONSTRAINT research_run_pins_prompt_shape CHECK (
        prompt_bundle_sha256 IS NULL OR prompt_bundle_sha256 ~ '^[0-9a-f]{64}$'),
    CONSTRAINT research_run_pins_model_params_shape CHECK (
        model_parameters_sha256 IS NULL OR model_parameters_sha256 ~ '^[0-9a-f]{64}$'),
    CONSTRAINT research_run_pins_tool_manifest_shape CHECK (
        tool_manifest_digest IS NULL OR tool_manifest_digest ~ '^[0-9a-f]{64}$'),
    CONSTRAINT research_run_pins_snapshot_shape CHECK (
        knowledge_snapshot_digest IS NULL OR knowledge_snapshot_digest ~ '^[0-9a-f]{64}$'),
    CONSTRAINT research_run_pins_trace_shape CHECK (
        execution_trace_sha256 IS NULL OR execution_trace_sha256 ~ '^[0-9a-f]{64}$'),
    CONSTRAINT research_run_pins_env_shape CHECK (
        environment_metadata_sha256 IS NULL OR environment_metadata_sha256 ~ '^[0-9a-f]{64}$'),
    -- 容器执行必须有镜像摘要：这是「可重放」的最低要求，不留给上层补。
    CONSTRAINT research_run_pins_container_required CHECK (
        execution_mode = 'host' OR container_digest IS NOT NULL),
    -- 空串不是「有值」。
    CONSTRAINT research_run_pins_planner_check
        CHECK (planner_version IS NULL OR btrim(planner_version) <> ''),
    CONSTRAINT research_run_pins_retrieval_check
        CHECK (retrieval_index_version IS NULL OR btrim(retrieval_index_version) <> ''),
    CONSTRAINT research_run_pins_workflow_check
        CHECK (workflow_definition_version IS NULL
               OR btrim(workflow_definition_version) <> ''),
    CONSTRAINT research_run_pins_model_provider_check
        CHECK (model_provider IS NULL OR btrim(model_provider) <> ''),
    CONSTRAINT research_run_pins_model_id_check
        CHECK (model_id IS NULL OR btrim(model_id) <> '')
);

-- 同一 run 的同一版本只能有一条；改钉定必须递增版本。
CREATE UNIQUE INDEX IF NOT EXISTS ux_research_run_pins_run_version
    ON research_run_pins (run_id, pin_version);

-- 取最新版本是高频读（capture 每次都做）。
CREATE INDEX IF NOT EXISTS ix_research_run_pins_run
    ON research_run_pins (run_id, pin_version DESC);

-- 写入即冻结：不允许 UPDATE，只允许追加新版本。
CREATE OR REPLACE FUNCTION research_run_pins_reject_update() RETURNS trigger AS $$
BEGIN
    RAISE EXCEPTION
        'research_run_pins rows are immutable; insert a new pin_version instead of updating';
END;
$$ LANGUAGE plpgsql;

DROP TRIGGER IF EXISTS research_run_pins_no_update ON research_run_pins;
CREATE TRIGGER research_run_pins_no_update
    BEFORE UPDATE ON research_run_pins
    FOR EACH ROW EXECUTE FUNCTION research_run_pins_reject_update();

DROP TRIGGER IF EXISTS research_run_pins_no_delete ON research_run_pins;
CREATE TRIGGER research_run_pins_no_delete
    BEFORE DELETE ON research_run_pins
    FOR EACH ROW EXECUTE FUNCTION research_run_pins_reject_update();

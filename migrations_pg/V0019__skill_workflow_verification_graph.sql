-- Extend first-class graph identity to Workflow definitions and verification
-- rules so Skill associations remain typed, reviewable and evidence-backed.
-- Their authoritative definitions and execution remain in their owning engines.

ALTER TABLE knowledge_entity_refs
    DROP CONSTRAINT IF EXISTS knowledge_entity_refs_entity_type_check;

ALTER TABLE knowledge_entity_refs
    ADD CONSTRAINT knowledge_entity_refs_entity_type_check CHECK (entity_type IN (
        'knowledge_card', 'vulnerability', 'detection_template', 'poc',
        'security_tool', 'technical_document', 'evidence', 'skill',
        'workflow', 'verification_rule'
    ));

CREATE INDEX IF NOT EXISTS idx_knowledge_entity_refs_workflow_key
    ON knowledge_entity_refs(canonical_key)
    WHERE entity_type = 'workflow';

CREATE INDEX IF NOT EXISTS idx_knowledge_entity_refs_verification_rule_key
    ON knowledge_entity_refs(canonical_key)
    WHERE entity_type = 'verification_rule';

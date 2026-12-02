-- Preserve ATT&CK Campaign and Detection Strategy as distinct typed identities.
-- Their descriptions/body text are not copied; source metadata and hashes remain authoritative.

ALTER TABLE knowledge_entity_refs
    DROP CONSTRAINT IF EXISTS knowledge_entity_refs_entity_type_check;

ALTER TABLE knowledge_entity_refs
    ADD CONSTRAINT knowledge_entity_refs_entity_type_check CHECK (entity_type IN (
        'knowledge_card', 'vulnerability', 'detection_template', 'poc',
        'security_tool', 'technical_document', 'evidence', 'skill',
        'workflow', 'verification_rule', 'attack_pattern', 'malware',
        'threat_actor', 'indicator', 'course_of_action', 'campaign',
        'detection_strategy'
    ));

CREATE INDEX IF NOT EXISTS idx_knowledge_entity_refs_campaign_key
    ON knowledge_entity_refs(canonical_key) WHERE entity_type = 'campaign';
CREATE INDEX IF NOT EXISTS idx_knowledge_entity_refs_detection_strategy_key
    ON knowledge_entity_refs(canonical_key) WHERE entity_type = 'detection_strategy';

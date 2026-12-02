-- Add first-class identities for STIX object types used by ATT&CK graph projection.
-- Facts remain in their authoritative source; these rows are cross-source identities only.

ALTER TABLE knowledge_entity_refs
    DROP CONSTRAINT IF EXISTS knowledge_entity_refs_entity_type_check;

ALTER TABLE knowledge_entity_refs
    ADD CONSTRAINT knowledge_entity_refs_entity_type_check CHECK (entity_type IN (
        'knowledge_card', 'vulnerability', 'detection_template', 'poc',
        'security_tool', 'technical_document', 'evidence', 'skill',
        'workflow', 'verification_rule', 'attack_pattern', 'malware',
        'threat_actor', 'indicator', 'course_of_action'
    ));

CREATE INDEX IF NOT EXISTS idx_knowledge_entity_refs_attack_pattern_key
    ON knowledge_entity_refs(canonical_key) WHERE entity_type = 'attack_pattern';
CREATE INDEX IF NOT EXISTS idx_knowledge_entity_refs_threat_actor_key
    ON knowledge_entity_refs(canonical_key) WHERE entity_type = 'threat_actor';

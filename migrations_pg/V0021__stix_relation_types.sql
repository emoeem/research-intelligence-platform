-- Preserve ATT&CK/STIX relationship semantics instead of collapsing generic uses
-- and sub-technique hierarchy into RELATED_TO or USES_TOOL.

ALTER TABLE knowledge_relations
    DROP CONSTRAINT IF EXISTS knowledge_relations_relation_type_check;

ALTER TABLE knowledge_relations
    ADD CONSTRAINT knowledge_relations_relation_type_check CHECK (relation_type IN (
        'SAME_CONTENT', 'NEAR_DUPLICATE', 'RELATED_TO', 'SUPPORTS',
        'CONTRADICTS', 'SUPERSEDES', 'FIXES', 'DETECTS', 'DERIVED_FROM',
        'REFERENCES', 'EXPLOITS', 'AFFECTS', 'FIXED_BY', 'ANALYZES',
        'MITIGATED_BY', 'USES_TOOL', 'USES', 'SUBTECHNIQUE_OF', 'VALIDATES'
    ));

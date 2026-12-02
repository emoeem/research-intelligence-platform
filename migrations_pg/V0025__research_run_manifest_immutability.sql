-- V0023 described sealed manifests as immutable, but only V0024 pins had
-- database triggers enforcing append-only behavior. Protect existing installs.

CREATE OR REPLACE FUNCTION research_run_manifests_reject_mutation() RETURNS trigger AS $$
BEGIN
    RAISE EXCEPTION
        'research_run_manifests rows are immutable; seal changed content as a new manifest';
END;
$$ LANGUAGE plpgsql;

DROP TRIGGER IF EXISTS research_run_manifests_no_update ON research_run_manifests;
CREATE TRIGGER research_run_manifests_no_update
    BEFORE UPDATE ON research_run_manifests
    FOR EACH ROW EXECUTE FUNCTION research_run_manifests_reject_mutation();

DROP TRIGGER IF EXISTS research_run_manifests_no_delete ON research_run_manifests;
CREATE TRIGGER research_run_manifests_no_delete
    BEFORE DELETE ON research_run_manifests
    FOR EACH ROW EXECUTE FUNCTION research_run_manifests_reject_mutation();

WITH restored AS (
    DELETE FROM deleted_workers WHERE profile = $1 AND $3
)
INSERT INTO sessions (profile, revision, state)
SELECT $1, 0, $2
WHERE $3 OR NOT EXISTS (SELECT 1 FROM deleted_workers WHERE profile = $1)
ON CONFLICT (profile) DO NOTHING;

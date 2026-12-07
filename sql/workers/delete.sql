WITH removed AS (
    DELETE FROM sessions WHERE profile = $1 RETURNING profile
)
INSERT INTO deleted_workers (profile)
SELECT profile FROM removed
ON CONFLICT (profile) DO UPDATE SET profile = EXCLUDED.profile;

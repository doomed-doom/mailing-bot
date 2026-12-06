INSERT INTO sessions (profile, revision, state)
VALUES ($1, 0, $2)
ON CONFLICT (profile) DO NOTHING;

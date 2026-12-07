INSERT INTO worker_group_access (profile, state, error)
SELECT profile, $2, $3 FROM sessions WHERE profile = $1
ON CONFLICT (profile) DO UPDATE SET
    state = CASE
        WHEN worker_group_access.state = 'pending' AND EXCLUDED.state = 'approval_required' THEN 'pending'
        ELSE EXCLUDED.state
    END,
    error = EXCLUDED.error
RETURNING state, error;

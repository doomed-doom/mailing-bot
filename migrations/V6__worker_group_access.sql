CREATE TABLE worker_group_access (
    profile BYTEA PRIMARY KEY REFERENCES sessions(profile) ON DELETE CASCADE,
    state TEXT NOT NULL CHECK (state IN ('ok', 'not_member', 'approval_required', 'pending', 'error')),
    error TEXT
);

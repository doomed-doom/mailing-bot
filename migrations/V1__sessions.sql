CREATE TABLE IF NOT EXISTS sessions (
    profile BYTEA PRIMARY KEY,
    revision BIGINT NOT NULL,
    state TEXT NOT NULL
);

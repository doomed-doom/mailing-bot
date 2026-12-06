CREATE TABLE IF NOT EXISTS bot_account_settings (
    profile BYTEA PRIMARY KEY REFERENCES sessions(profile) ON DELETE CASCADE,
    group_id BIGINT,
    message_text TEXT NOT NULL
);

CREATE TABLE IF NOT EXISTS worker_profiles (
    profile BYTEA PRIMARY KEY REFERENCES sessions(profile) ON DELETE CASCADE,
    full_name TEXT NOT NULL,
    username TEXT,
    phone TEXT
);

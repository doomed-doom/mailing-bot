CREATE TABLE worker_delivery_logs (
    id BIGINT GENERATED ALWAYS AS IDENTITY PRIMARY KEY,
    profile BYTEA NOT NULL REFERENCES sessions(profile) ON DELETE CASCADE,
    chat_id BIGINT NOT NULL,
    scheduled BOOLEAN NOT NULL,
    started_at TIMESTAMPTZ NOT NULL DEFAULT clock_timestamp(),
    message_id INTEGER,
    error TEXT,
    CHECK (message_id IS NULL OR (message_id > 0 AND error IS NULL))
);

CREATE INDEX worker_delivery_logs_by_worker ON worker_delivery_logs (profile, id DESC);

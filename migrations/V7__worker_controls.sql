ALTER TABLE bot_account_settings
    ADD COLUMN send_immediately BOOLEAN NOT NULL DEFAULT FALSE;

CREATE TABLE deleted_workers (
    profile BYTEA PRIMARY KEY
);

ALTER TABLE bot_account_settings
    ADD COLUMN IF NOT EXISTS interval_minutes INTEGER CHECK (interval_minutes > 0),
    ADD COLUMN IF NOT EXISTS interval_unit INTEGER NOT NULL DEFAULT 1
        CHECK (interval_unit IN (1, 60, 1440));

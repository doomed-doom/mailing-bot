INSERT INTO bot_account_settings (profile, group_id, message_text, interval_minutes, interval_unit, send_immediately)
SELECT profile, $2, $3, $4, $5, COALESCE($7::BOOLEAN, FALSE)
FROM sessions
WHERE profile = $1
ON CONFLICT (profile) DO UPDATE SET
    group_id = EXCLUDED.group_id,
    message_text = EXCLUDED.message_text,
    interval_minutes = CASE WHEN $6 THEN EXCLUDED.interval_minutes ELSE bot_account_settings.interval_minutes END,
    interval_unit = CASE WHEN $6 THEN EXCLUDED.interval_unit ELSE bot_account_settings.interval_unit END,
    send_immediately = COALESCE($7, bot_account_settings.send_immediately)
RETURNING group_id, message_text, interval_minutes, send_immediately;

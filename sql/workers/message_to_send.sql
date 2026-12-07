SELECT b.group_id, COALESCE(b.message_text, ''), b.interval_minutes, COALESCE(b.send_immediately, FALSE)
FROM sessions s
LEFT JOIN bot_account_settings b USING (profile)
WHERE s.profile = $1;

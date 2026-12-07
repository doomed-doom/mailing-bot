SELECT b.group_id,
       COALESCE(b.message_text, ''),
       p.full_name,
       p.username,
       p.phone,
       p.first_name,
       p.last_name,
       b.interval_minutes,
       COALESCE(b.interval_unit, 1),
       g.state,
       g.error,
       COALESCE(b.send_immediately, FALSE)
FROM sessions s
LEFT JOIN bot_account_settings b USING (profile)
LEFT JOIN worker_profiles p USING (profile)
LEFT JOIN worker_group_access g USING (profile)
WHERE s.profile = $1;

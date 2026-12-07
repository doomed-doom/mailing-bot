SELECT id, chat_id, scheduled,
       (extract(epoch FROM started_at) * 1000)::BIGINT AS started_at_ms,
       message_id, error
FROM worker_delivery_logs
WHERE profile = $1 AND id < $2
ORDER BY id DESC
LIMIT 51;

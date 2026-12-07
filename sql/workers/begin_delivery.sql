INSERT INTO worker_delivery_logs (profile, chat_id, scheduled)
VALUES ($1, $2, $3)
RETURNING id;

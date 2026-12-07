UPDATE worker_delivery_logs
SET message_id = $2, error = $3
WHERE id = $1;

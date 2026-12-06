INSERT INTO worker_profiles (profile, full_name, username, phone, first_name, last_name)
VALUES ($1, $2, $3, $4, $5, $6)
ON CONFLICT (profile) DO UPDATE SET
    full_name = EXCLUDED.full_name,
    username = EXCLUDED.username,
    phone = EXCLUDED.phone,
    first_name = EXCLUDED.first_name,
    last_name = EXCLUDED.last_name;

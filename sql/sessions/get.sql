SELECT revision, state
FROM sessions
WHERE profile = $1;

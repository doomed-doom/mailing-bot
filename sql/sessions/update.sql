UPDATE sessions
SET revision = revision + 1, state = $1
WHERE profile = $2 AND revision = $3;

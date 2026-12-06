SELECT profile
FROM sessions
WHERE profile >= $1 AND profile < $2
ORDER BY profile;

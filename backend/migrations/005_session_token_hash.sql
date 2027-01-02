-- K06-11: store only the SHA-256 of session tokens, so a dump or backup holds no
-- usable credential. The cookie value does not change and the server hashes what
-- it receives, so existing sessions keep working.
-- One-way: raw tokens cannot be recovered. Rolling the code back after this
-- migration signs everyone out (acceptable).
-- sqlx runs each migration in a transaction.

ALTER TABLE sessions ADD COLUMN token_hash TEXT;

UPDATE sessions SET token_hash = encode(sha256(convert_to(token, 'UTF8')), 'hex');

ALTER TABLE sessions ALTER COLUMN token_hash SET NOT NULL;
CREATE UNIQUE INDEX idx_sessions_token_hash ON sessions(token_hash);

DROP INDEX idx_sessions_token;
ALTER TABLE sessions DROP COLUMN token;

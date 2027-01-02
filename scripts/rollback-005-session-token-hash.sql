-- Rollback of migration 005 (K06-11), only to run an image built before K06-11.
-- Raw tokens cannot be recovered: every session is deleted, everyone signs in again.
-- Stop the backend first, run this, then start the old image. Without it the old
-- image does not start (sqlx refuses an applied migration it does not know) and
-- would query the dropped `token` column.
-- On the VPS (compose), from /root/Zugzwang:
--   docker compose -f docker-compose.prod.yml exec -T db psql -U zugzwang -d zugzwang -v ON_ERROR_STOP=1 < scripts/rollback-005-session-token-hash.sql
BEGIN;
DELETE FROM sessions;
DROP INDEX idx_sessions_token_hash;
ALTER TABLE sessions DROP COLUMN token_hash;
ALTER TABLE sessions ADD COLUMN token TEXT UNIQUE NOT NULL;
CREATE INDEX idx_sessions_token ON sessions(token);
DELETE FROM _sqlx_migrations WHERE version = 5;
COMMIT;

-- Registration recovery metadata only. Tokens and authentication stay in SecretStore.
-- No account/server FK: an unresolved stale-write fence outlives explicit local forget.
CREATE TABLE push_registrations (
    id INTEGER PRIMARY KEY AUTOINCREMENT,
    server_id BLOB NOT NULL CHECK(length(server_id)=16),
    user_id BLOB NOT NULL CHECK(length(user_id)=16),
    credential_generation INTEGER NOT NULL,
    token_fingerprint BLOB NOT NULL CHECK(length(token_fingerprint)=32),
    phase INTEGER NOT NULL CHECK(phase BETWEEN 0 AND 8),
    fence INTEGER NOT NULL DEFAULT 0 CHECK(fence BETWEEN 0 AND 2),
    attempt INTEGER NOT NULL DEFAULT 0 CHECK(attempt>=0),
    UNIQUE(server_id,user_id,credential_generation,token_fingerprint)
);
CREATE INDEX push_registration_scope ON push_registrations(server_id,user_id);

ALTER TABLE removal_jobs RENAME TO removal_jobs_v8;
DROP INDEX one_server_removal;
CREATE TABLE removal_jobs (
    id INTEGER PRIMARY KEY AUTOINCREMENT,
    server_id BLOB NOT NULL REFERENCES servers(id),
    user_id BLOB CHECK(user_id IS NULL OR length(user_id)=16),
    step INTEGER NOT NULL DEFAULT 0 CHECK(step BETWEEN 0 AND 6),
    failure INTEGER,
    mode INTEGER NOT NULL DEFAULT 0 CHECK(mode IN (0,1)),
    push_state INTEGER NOT NULL DEFAULT 0 CHECK(push_state BETWEEN 0 AND 4),
    push_failure INTEGER,
    push_status INTEGER,
    logout_done INTEGER NOT NULL DEFAULT 1 CHECK(logout_done IN (0,1)),
    UNIQUE(server_id,user_id)
);
CREATE UNIQUE INDEX one_server_removal ON removal_jobs(server_id) WHERE user_id IS NULL;
INSERT INTO removal_jobs(id,server_id,user_id,step,failure)
    SELECT id,server_id,user_id,CASE step WHEN 1 THEN 2 ELSE step END,failure FROM removal_jobs_v8;
INSERT INTO sqlite_sequence(name,seq)
    SELECT 'removal_jobs',seq FROM sqlite_sequence WHERE name='removal_jobs_v8'
    AND NOT EXISTS(SELECT 1 FROM sqlite_sequence WHERE name='removal_jobs');
UPDATE sqlite_sequence SET seq=max(seq,(SELECT seq FROM sqlite_sequence WHERE name='removal_jobs_v8'))
    WHERE name='removal_jobs' AND EXISTS(SELECT 1 FROM sqlite_sequence WHERE name='removal_jobs_v8');
DROP TABLE removal_jobs_v8;

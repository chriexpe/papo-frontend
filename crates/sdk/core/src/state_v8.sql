-- A credential rotation in flight: the stored cookie may already be replaced on the
-- server, where presenting it anywhere but refresh after the grace minute is reuse.
ALTER TABLE accounts ADD COLUMN rotation_pending INTEGER NOT NULL DEFAULT 0
    CHECK(rotation_pending IN (0,1));

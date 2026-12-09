-- Owned expression media shares the existing CAS; only these FULL state references
-- make its bytes durable. The media index remains rebuildable.
CREATE TABLE expression_media (
 server_id BLOB NOT NULL,user_id BLOB NOT NULL,id BLOB NOT NULL CHECK(length(id)=16),
 digest BLOB NOT NULL CHECK(length(digest)=32),payload BLOB NOT NULL,
 PRIMARY KEY(server_id,user_id,id),
 FOREIGN KEY(server_id,user_id) REFERENCES accounts(server_id,user_id)
);
CREATE INDEX expression_media_digest ON expression_media(digest);
-- A captured old identity can be restored after a fresh acquisition of the same bytes.
-- Byte deduplication belongs to the CAS, not to a uniqueness rule that invalidates that capture.
CREATE INDEX expression_media_account_digest ON expression_media(server_id,user_id,digest);
CREATE TABLE expression_media_refs (
 server_id BLOB NOT NULL,user_id BLOB NOT NULL,gif_id BLOB NOT NULL,
 kind TEXT NOT NULL CHECK(kind IN ('favorite','recent','draft','operation')),
 owner BLOB NOT NULL CHECK(length(owner)=16),
 PRIMARY KEY(server_id,user_id,kind,owner,gif_id),
 FOREIGN KEY(server_id,user_id,gif_id) REFERENCES expression_media(server_id,user_id,id) ON DELETE CASCADE
);
CREATE INDEX expression_media_ref_gif ON expression_media_refs(server_id,user_id,gif_id);
ALTER TABLE expression_recent RENAME TO expression_recent_v3;
DROP INDEX expression_recent_order;
CREATE TABLE expression_recent (
 server_id BLOB NOT NULL,user_id BLOB NOT NULL,kind TEXT NOT NULL DEFAULT 'gif',
 id TEXT NOT NULL,payload BLOB NOT NULL,used_order INTEGER NOT NULL,
 PRIMARY KEY(server_id,user_id,kind,id),
 FOREIGN KEY(server_id,user_id) REFERENCES accounts(server_id,user_id)
);
INSERT INTO expression_recent(server_id,user_id,id,payload,used_order)
 SELECT server_id,user_id,id,payload,used_order FROM expression_recent_v3;
DROP TABLE expression_recent_v3;
CREATE INDEX expression_recent_order ON expression_recent(used_order);

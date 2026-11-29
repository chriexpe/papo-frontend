CREATE TABLE last_place (
    singleton INTEGER PRIMARY KEY CHECK(singleton=1),
    server_id BLOB REFERENCES servers(id) ON DELETE CASCADE
        CHECK(server_id IS NULL OR length(server_id)=16),
    direct_server_id BLOB,
    direct_user_id BLOB,
    direct_channel_id BLOB CHECK(direct_channel_id IS NULL OR length(direct_channel_id)=16),
    CHECK(server_id IS NULL OR direct_channel_id IS NULL),
    CHECK((direct_server_id IS NULL) = (direct_user_id IS NULL)
        AND (direct_user_id IS NULL) = (direct_channel_id IS NULL)),
    FOREIGN KEY(direct_server_id,direct_user_id)
        REFERENCES accounts(server_id,user_id) ON DELETE CASCADE
);
CREATE TABLE last_channels (
    server_id BLOB NOT NULL,
    user_id BLOB NOT NULL,
    channel_id BLOB NOT NULL CHECK(length(channel_id)=16),
    PRIMARY KEY(server_id,user_id),
    FOREIGN KEY(server_id,user_id) REFERENCES accounts(server_id,user_id) ON DELETE CASCADE
);

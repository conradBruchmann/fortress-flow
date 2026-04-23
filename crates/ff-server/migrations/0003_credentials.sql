-- Encrypted auth profiles for `http.request` & co.
--
-- Format of data_encrypted: 12-byte nonce || AES-256-GCM ciphertext || 16-byte tag
-- Plaintext (decrypted) is a JSON structure whose shape depends on `kind`:
--   bearer:  {"token": "..."}
--   api_key: {"header": "X-API-Key", "value": "..."}
--   basic:   {"username": "...", "password": "..."}

CREATE TABLE IF NOT EXISTS credentials (
    id             TEXT PRIMARY KEY,
    name           TEXT UNIQUE NOT NULL,
    kind           TEXT NOT NULL,
    data_encrypted BLOB NOT NULL,
    created_at     TEXT NOT NULL DEFAULT (datetime('now')),
    updated_at     TEXT NOT NULL DEFAULT (datetime('now'))
);

CREATE INDEX IF NOT EXISTS idx_credentials_name ON credentials(name);

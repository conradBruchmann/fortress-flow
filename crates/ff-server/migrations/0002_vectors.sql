-- Fortress Flow — vector store for RAG workflows.
-- Embeddings are stored as f32 blobs (little-endian); queries run as
-- brute-force cosine similarity in the Rust layer. Plenty for local RAG
-- scenarios up to ~10⁵ vectors, and avoids external extensions.

CREATE TABLE IF NOT EXISTS vectors (
    id              TEXT PRIMARY KEY,
    collection      TEXT NOT NULL,
    embedding       BLOB NOT NULL,
    dim             INTEGER NOT NULL,
    source_text     TEXT,
    metadata_json   TEXT,
    created_at      TEXT NOT NULL DEFAULT (datetime('now'))
);

CREATE INDEX IF NOT EXISTS idx_vectors_collection ON vectors(collection);

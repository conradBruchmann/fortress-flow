-- Tracks the highest IMAP UID each `trigger.mail` node has already processed.
-- One row per (workflow_id, node_id). Updated after every successful fetch+start_run.
-- Decoupled from `workflows.dag_json` so toggling a workflow off/on doesn't re-trigger
-- already-handled messages.
CREATE TABLE IF NOT EXISTS mail_trigger_state (
    workflow_id TEXT NOT NULL,
    node_id     TEXT NOT NULL,
    folder      TEXT NOT NULL,
    last_uid    INTEGER NOT NULL DEFAULT 0,
    uidvalidity INTEGER NOT NULL DEFAULT 0,
    updated_at  TEXT NOT NULL,
    PRIMARY KEY (workflow_id, node_id, folder)
);

//! `trigger.filewatch` — metadata trigger. The server watches the path; on
//! event a run is started whose input contains `{event, path, filename,
//! fired_at}`. The node itself just passes the input through.

use async_trait::async_trait;
use ff_core::{Node, NodeError, RunCtx};
use serde_json::{json, Value};

// Config parsing lives in the server (`ff-server/src/file_watcher.rs`).

pub struct FilewatchTriggerNode;

#[async_trait]
impl Node for FilewatchTriggerNode {
    fn kind(&self) -> &'static str {
        "trigger.filewatch"
    }

    fn schema(&self) -> Value {
        json!({
            "type": "object",
            "title": "Filewatch Trigger",
            "description": "Starts the workflow when a file is created, modified or deleted in the watched path. Input per fire: {event, path, filename, fired_at}. Paths starting with `~/` are expanded to the home directory.",
            "properties": {
                "path": {
                    "type": "string",
                    "description": "Path being watched (file or directory). Example: '~/Inbox' or '/var/log/nginx/access.log'."
                },
                "recursive": {
                    "type": "boolean",
                    "default": false,
                    "description": "For a directory: watch subdirectories as well."
                },
                "debounce_ms": {
                    "type": "integer",
                    "minimum": 50,
                    "maximum": 60000,
                    "default": 500,
                    "description": "Events within this window are coalesced (guards against double-fires from atomic saves)."
                },
                "glob": {
                    "type": "string",
                    "description": "Optional glob pattern for filenames, e.g. '*.pdf'. If set, only matching files fire."
                }
            },
            "required": ["path"],
            "additionalProperties": false
        })
    }

    async fn execute(
        &self,
        _config: &Value,
        input: Value,
        _ctx: &RunCtx,
    ) -> Result<Value, NodeError> {
        // Passthrough — on fire, the server already supplies a populated
        // input. On a manual run the input is empty, which is also fine.
        Ok(input)
    }
}

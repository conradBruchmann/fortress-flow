//! `shell.exec` — Docker-sandboxed shell execution with user approval.
//!
//! Flow:
//!   1. `ctx.await_approval(command, description)` — UI shows a modal.
//!   2. Decision:
//!        - `run`   → `docker run --rm --network=none --memory=Xm … sh -c "$cmd"`
//!        - `skip`  → output `{skipped: true}`, workflow continues
//!        - `abort` → node error, run ends as failed
//!   3. stdout/stderr/exit_code are returned as the node output.

use async_trait::async_trait;
use ff_core::{templating, ApprovalDecision, Node, NodeError, RunCtx};
use serde::Deserialize;
use serde_json::{json, Value};
use std::time::Duration;
use tokio::process::Command;

pub struct ShellExecNode;

#[derive(Deserialize)]
struct ShellCfg {
    command: String,
    description: String,
    #[serde(default = "default_image")]
    image: String,
    #[serde(default = "default_timeout")]
    timeout_secs: u64,
    #[serde(default = "default_memory")]
    memory_mb: u64,
    #[serde(default)]
    network: bool,
    /// Container runtime. Default: `docker`. On Podman-based systems set to
    /// `podman`; the CLI flags (`run --rm --network --memory --pids-limit`)
    /// are compatible between the two.
    #[serde(default = "default_container_cmd")]
    container_cmd: String,
}

fn default_image() -> String {
    "alpine:latest".into()
}
fn default_timeout() -> u64 {
    60
}
fn default_memory() -> u64 {
    512
}
fn default_container_cmd() -> String {
    "docker".into()
}

#[async_trait]
impl Node for ShellExecNode {
    fn kind(&self) -> &'static str {
        "shell.exec"
    }

    fn requires_approval(&self, _config: &Value) -> bool {
        true
    }

    fn schema(&self) -> Value {
        json!({
            "type": "object",
            "title": "Shell Exec (Docker-sandboxed)",
            "description": "Runs a shell command inside a Docker container. The user must approve each call individually (Run/Skip/Abort). Default: alpine:latest, --network=none, 512MB RAM, 60s timeout. `command` and `description` support MiniJinja over upstream data.",
            "properties": {
                "command":       {
                    "type": "string",
                    "description": "Shell command (executed with sh -c). MiniJinja supported, e.g. `pdftotext {{ inputs.watch.path }} -`.",
                    "x-ff-widget": "jinja"
                },
                "description":   {
                    "type": "string",
                    "description": "Short human-readable description shown in the approval modal. MiniJinja supported.",
                    "x-ff-widget": "jinja"
                },
                "image":         { "type": "string",  "default": "alpine:latest" },
                "timeout_secs":  { "type": "integer", "minimum": 1, "maximum": 3600, "default": 60 },
                "memory_mb":     { "type": "integer", "minimum": 32, "maximum": 16384, "default": 512 },
                "network":       { "type": "boolean", "default": false,
                                   "description": "Default --network=none. Only enable if the command truly needs network." },
                "container_cmd": { "type": "string",  "default": "docker",
                                   "description": "Container runtime binary. Default `docker`; set to `podman` on Podman-based systems, or any OCI-compatible runtime with matching CLI flags." }
            },
            "required": ["command", "description"],
            "additionalProperties": false
        })
    }

    async fn execute(
        &self,
        config: &Value,
        input: Value,
        ctx: &RunCtx,
    ) -> Result<Value, NodeError> {
        let cfg: ShellCfg = serde_json::from_value(config.clone())
            .map_err(|e| NodeError::InvalidConfig(e.to_string()))?;

        let command = templating::render_string(&cfg.command, &input)
            .map_err(|e| NodeError::ExecutionFailed(format!("command: {e}")))?;
        let description = templating::render_string(&cfg.description, &input)
            .map_err(|e| NodeError::ExecutionFailed(format!("description: {e}")))?;

        let decision = ctx.await_approval(&command, &description).await?;
        match decision {
            ApprovalDecision::Abort => {
                return Err(NodeError::ExecutionFailed("user aborted run".into()));
            }
            ApprovalDecision::Skip => {
                ctx.log("info", "user skipped this shell step");
                return Ok(json!({ "skipped": true, "command": command }));
            }
            ApprovalDecision::Run => {}
        }

        ctx.log(
            "info",
            format!("running in {} ({} sandbox)", cfg.image, cfg.container_cmd),
        );

        let mut cmd = Command::new(&cfg.container_cmd);
        cmd.arg("run")
            .arg("--rm")
            .arg("--network")
            .arg(if cfg.network { "bridge" } else { "none" })
            .arg(format!("--memory={}m", cfg.memory_mb))
            .arg("--pids-limit=512")
            .arg(&cfg.image)
            .arg("sh")
            .arg("-c")
            .arg(&command);

        let output_fut = cmd.output();
        let output = tokio::select! {
            _ = ctx.cancel.cancelled() => return Err(NodeError::Cancelled),
            r = tokio::time::timeout(Duration::from_secs(cfg.timeout_secs), output_fut) => {
                r.map_err(|_| NodeError::ExecutionFailed(format!("shell timeout after {}s", cfg.timeout_secs)))?
                    .map_err(|e| NodeError::ExecutionFailed(format!("{} spawn failed: {e}. Is the container runtime installed and running?", cfg.container_cmd)))?
            }
        };

        let stdout = String::from_utf8_lossy(&output.stdout).to_string();
        let stderr = String::from_utf8_lossy(&output.stderr).to_string();
        let exit_code = output.status.code();
        let ok = output.status.success();

        if !stderr.is_empty() {
            ctx.log(
                "warn",
                format!(
                    "stderr: {}",
                    stderr.trim_end().chars().take(200).collect::<String>()
                ),
            );
        }

        let result = json!({
            "ok": ok,
            "exit_code": exit_code,
            "stdout": stdout,
            "stderr": stderr,
        });

        if ok {
            Ok(result)
        } else {
            Err(NodeError::ExecutionFailed(format!(
                "shell exit {}: {}",
                exit_code
                    .map(|c| c.to_string())
                    .unwrap_or_else(|| "?".into()),
                stderr.trim_end().chars().take(200).collect::<String>()
            )))
        }
    }
}

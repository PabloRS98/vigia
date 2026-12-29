//! Read-only local MCP server over stdio (JSON-RPC 2.0).
//! Launch with `vigia.exe --mcp-stdio` to expose read-only system tools to MCP clients.

use crate::core::cli::run_cli_json;
use serde_json::{Value, json};
use std::io::{BufRead, Write};

/// Handles a single JSON-RPC 2.0 request line and returns an optional response JSON value.
pub fn handle_request(raw: &str) -> Option<Value> {
    let req: Value = serde_json::from_str(raw.trim()).ok()?;
    let id = req.get("id").cloned();
    let method = req.get("method").and_then(|v| v.as_str()).unwrap_or("");

    let result = match method {
        "initialize" => json!({
            "protocolVersion": "2024-11-05",
            "capabilities": { "tools": {} },
            "serverInfo": {
                "name": "vigia",
                "version": env!("CARGO_PKG_VERSION")
            }
        }),
        "notifications/initialized" | "initialized" => return None,
        "tools/list" => json!({
            "tools": [
                {
                    "name": "vigia_status",
                    "description": "Read-only system status snapshot (CPU, RAM, disks, process count, uptime).",
                    "inputSchema": { "type": "object", "properties": {} }
                },
                {
                    "name": "vigia_scan",
                    "description": "Read-only disk cleaner scan estimating reclaimable bytes per category.",
                    "inputSchema": { "type": "object", "properties": {} }
                },
                {
                    "name": "vigia_privacy",
                    "description": "Read-only Windows privacy tweak status report.",
                    "inputSchema": { "type": "object", "properties": {} }
                },
                {
                    "name": "vigia_clean_dry_run",
                    "description": "Dry-run preview of recommended cleaner categories without deleting any files.",
                    "inputSchema": { "type": "object", "properties": {} }
                },
                {
                    "name": "vigia_smart",
                    "description": "Read-only physical disk SMART health, temperature, wear and power-on hours.",
                    "inputSchema": { "type": "object", "properties": {} }
                }
            ]
        }),
        "tools/call" => {
            let name = req
                .pointer("/params/name")
                .and_then(|v| v.as_str())
                .unwrap_or("");
            let subcmd = match name {
                "vigia_status" => Ok(("status", true)),
                "vigia_scan" => Ok(("scan", true)),
                "vigia_privacy" => Ok(("privacy", true)),
                "vigia_clean_dry_run" => Ok(("clean", true)),
                "vigia_smart" => Ok(("smart", true)),
                other => Err(format!("Herramienta desconocida: {other}")),
            };
            match subcmd.and_then(|(cmd, dry)| run_cli_json(cmd, dry)) {
                Ok(text) => json!({
                    "content": [{ "type": "text", "text": text }]
                }),
                Err(err) => json!({
                    "isError": true,
                    "content": [{ "type": "text", "text": err }]
                }),
            }
        }
        _ => {
            return id.map(|id_val| {
                json!({
                    "jsonrpc": "2.0",
                    "id": id_val,
                    "error": { "code": -32601, "message": format!("Method not found: {method}") }
                })
            });
        }
    };

    id.map(|id_val| {
        json!({
            "jsonrpc": "2.0",
            "id": id_val,
            "result": result
        })
    })
}

/// Runs the blocking MCP stdio loop until EOF.
pub fn serve_stdio() {
    let stdin = std::io::stdin();
    let mut stdout = std::io::stdout();
    for line in stdin.lock().lines().map_while(Result::ok) {
        if let Some(resp) = handle_request(&line)
            && writeln!(stdout, "{resp}").is_ok()
        {
            let _ = stdout.flush();
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn mcp_initialize_and_tools_list() {
        let init = handle_request(r#"{"jsonrpc":"2.0","id":1,"method":"initialize","params":{}}"#)
            .unwrap();
        assert_eq!(init["result"]["serverInfo"]["name"], "vigia");

        let list =
            handle_request(r#"{"jsonrpc":"2.0","id":2,"method":"tools/list","params":{}}"#).unwrap();
        assert_eq!(list["result"]["tools"].as_array().unwrap().len(), 5);
    }

    #[test]
    fn mcp_notification_returns_none() {
        assert!(handle_request(r#"{"jsonrpc":"2.0","method":"notifications/initialized"}"#).is_none());
    }
}

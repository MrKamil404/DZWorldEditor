//! Stdio MCP proxy binary (`dzwe-mcp.exe`) that connects AI clients (Claude Desktop, Cursor,
//! Antigravity, VS Code, etc.) to a running DZ World Editor instance over localhost HTTP.
use dz_mcp::http::{default_discovery_path, read_discovery, LiveEndpoint};
use dz_mcp::protocol::{
    initialize_result, CallToolResult, RpcRequest, RpcResponse, ERR_INTERNAL, ERR_INVALID_PARAMS,
    ERR_METHOD_NOT_FOUND, ERR_PARSE,
};
use dz_mcp::tools;
use std::io::{self, BufRead, Write};
use std::path::PathBuf;
use std::time::Duration;

struct CliArgs {
    discovery: PathBuf,
    port: Option<u16>,
    token: Option<String>,
}

fn parse_args() -> CliArgs {
    let mut discovery = default_discovery_path();
    let mut port = None;
    let mut token = None;
    let mut args = std::env::args().skip(1);
    while let Some(arg) = args.next() {
        match arg.as_str() {
            "--discovery" => {
                if let Some(p) = args.next() {
                    discovery = PathBuf::from(p);
                }
            }
            "--port" => {
                if let Some(p) = args.next() {
                    port = p.parse().ok();
                }
            }
            "--token" => {
                token = args.next();
            }
            _ => {}
        }
    }
    CliArgs { discovery, port, token }
}

fn resolve_endpoint(cli: &CliArgs) -> Result<LiveEndpoint, String> {
    if let (Some(port), Some(token)) = (cli.port, cli.token.clone()) {
        return Ok(LiveEndpoint {
            pid: 0,
            port,
            token,
            version: env!("CARGO_PKG_VERSION").into(),
        });
    }
    read_discovery(&cli.discovery).map_err(|_| {
        format!(
            "DZ World Editor is not running with MCP enabled (could not read {}). Open DZ World Editor and enable MCP in Edit > Settings > AI / MCP.",
            cli.discovery.display()
        )
    })
}

fn forward_to_editor(ep: &LiveEndpoint, req: &RpcRequest) -> Result<Option<RpcResponse>, String> {
    let url = format!("http://127.0.0.1:{}/mcp", ep.port);
    let body = serde_json::to_string(req).map_err(|e| e.to_string())?;
    let agent = ureq::AgentBuilder::new()
        .timeout_connect(Duration::from_secs(3))
        .timeout(Duration::from_secs(120))
        .build();
    let resp = agent
        .post(&url)
        .set("Content-Type", "application/json")
        .set("Authorization", &format!("Bearer {}", ep.token))
        .send_string(&body);
    match resp {
        Ok(r) => {
            if r.status() == 202 {
                return Ok(None);
            }
            let text = r.into_string().map_err(|e| format!("Failed reading editor response: {e}"))?;
            if text.trim().is_empty() {
                return Ok(None);
            }
            let parsed: RpcResponse =
                serde_json::from_str(&text).map_err(|e| format!("Invalid JSON from editor: {e}"))?;
            Ok(Some(parsed))
        }
        Err(ureq::Error::Status(401, _)) => Err(
            "MCP session token was rejected by DZ World Editor. Restart the MCP client or re-enable MCP in Settings."
                .into(),
        ),
        Err(ureq::Error::Status(code, r)) => {
            let msg = r.into_string().unwrap_or_default();
            Err(format!("DZ World Editor returned HTTP {code}: {msg}"))
        }
        Err(ureq::Error::Transport(t)) => Err(format!(
            "Cannot reach DZ World Editor on 127.0.0.1:{} ({t}). Make sure DZ World Editor is open and MCP is enabled in Edit > Settings > AI / MCP.",
            ep.port
        )),
    }
}

fn handle_local_fallback(req: &RpcRequest, err_msg: String) -> Option<RpcResponse> {
    let id = req.id.clone()?;
    match req.method.as_str() {
        "initialize" => Some(RpcResponse::ok(id, initialize_result(env!("CARGO_PKG_VERSION")))),
        "ping" => Some(RpcResponse::ok(id, serde_json::json!({}))),
        "tools/list" => Some(RpcResponse::ok(id, serde_json::json!({ "tools": tools::tool_definitions() }))),
        "resources/list" => Some(RpcResponse::ok(
            id,
            serde_json::json!({ "resources": tools::resource_definitions() }),
        )),
        "tools/call" => {
            let result = CallToolResult::error(err_msg);
            Some(RpcResponse::ok(id, serde_json::to_value(result).unwrap_or_default()))
        }
        "resources/read" => Some(RpcResponse::err(id, ERR_INTERNAL, err_msg)),
        _ => Some(RpcResponse::err(id, ERR_METHOD_NOT_FOUND, format!("Unknown method: {}", req.method))),
    }
}

fn main() {
    let cli = parse_args();
    let stdin = io::stdin();
    let mut stdout = io::stdout();

    for line in stdin.lock().lines() {
        let Ok(line) = line else { break };
        let trimmed = line.trim();
        if trimmed.is_empty() {
            continue;
        }
        let req: RpcRequest = match serde_json::from_str(trimmed) {
            Ok(r) => r,
            Err(e) => {
                let resp = RpcResponse::err(serde_json::Value::Null, ERR_PARSE, format!("Invalid JSON: {e}"));
                let _ = writeln!(stdout, "{}", serde_json::to_string(&resp).unwrap_or_default());
                let _ = stdout.flush();
                continue;
            }
        };

        // Notifications (no id) require no response.
        if req.id.is_none() {
            if let Ok(ep) = resolve_endpoint(&cli) {
                let _ = forward_to_editor(&ep, &req);
            }
            continue;
        }

        // Always allow initialize / ping / tools/list / resources/list even if the editor starts later.
        let resp = match resolve_endpoint(&cli).and_then(|ep| forward_to_editor(&ep, &req)) {
            Ok(Some(r)) => Some(r),
            Ok(None) => None,
            Err(e) => handle_local_fallback(&req, e),
        };

        if let Some(r) = resp {
            if let Ok(out) = serde_json::to_string(&r) {
                let _ = writeln!(stdout, "{out}");
                let _ = stdout.flush();
            }
        }
    }
    let _ = ERR_INVALID_PARAMS;
}

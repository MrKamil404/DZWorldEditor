//! Localhost-only HTTP/1.1 server for live MCP requests and discovery file management.
use crate::protocol::{RpcRequest, RpcResponse, ERR_INTERNAL, ERR_INVALID_REQUEST, ERR_PARSE};
use anyhow::{Context, Result};
use serde::{Deserialize, Serialize};
use std::collections::HashMap;
use std::io::{BufRead, BufReader, Read, Write};
use std::net::{SocketAddr, TcpListener, TcpStream};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;
use std::thread::JoinHandle;
use std::time::Duration;

pub const DEFAULT_PORT: u16 = 37920;
pub const DISCOVERY_FILE: &str = "mcp-live.json";
const MAX_BODY_BYTES: usize = 8 * 1024 * 1024;

/// Written to `%LOCALAPPDATA%\DZWorldEditor\mcp-live.json` while the live MCP server is running.
#[derive(Clone, Debug, Serialize, Deserialize, PartialEq, Eq)]
pub struct LiveEndpoint {
    pub pid: u32,
    pub port: u16,
    pub token: String,
    pub version: String,
}

/// Generates a random 128-bit hex bearer token for the current editor session.
pub fn generate_token() -> String {
    let a: u64 = rand::random();
    let b: u64 = rand::random();
    format!("{a:016x}{b:016x}")
}

/// Default discovery file path in `%LOCALAPPDATA%\DZWorldEditor\mcp-live.json`.
pub fn default_discovery_path() -> PathBuf {
    let base = std::env::var_os("LOCALAPPDATA")
        .or_else(|| std::env::var_os("XDG_CONFIG_HOME"))
        .map(PathBuf::from)
        .unwrap_or_else(std::env::temp_dir);
    base.join("DZWorldEditor").join(DISCOVERY_FILE)
}

pub fn write_discovery(path: &Path, endpoint: &LiveEndpoint) -> Result<()> {
    if let Some(parent) = path.parent() {
        std::fs::create_dir_all(parent)?;
    }
    let json = serde_json::to_string_pretty(endpoint)?;
    let tmp = path.with_extension("json.tmp");
    std::fs::write(&tmp, json.as_bytes())?;
    let _ = std::fs::rename(&tmp, path).or_else(|_| std::fs::write(path, json.as_bytes()));
    let _ = std::fs::remove_file(&tmp);
    Ok(())
}

pub fn read_discovery(path: &Path) -> Result<LiveEndpoint> {
    let text = std::fs::read_to_string(path).with_context(|| format!("read {}", path.display()))?;
    serde_json::from_str(&text).with_context(|| format!("parse {}", path.display()))
}

pub fn remove_discovery(path: &Path, expected_pid: u32) {
    if let Ok(ep) = read_discovery(path) {
        if ep.pid == expected_pid {
            let _ = std::fs::remove_file(path);
        }
    }
}

/// Running local HTTP MCP server bound to `127.0.0.1`.
pub struct HttpServer {
    pub addr: SocketAddr,
    pub token: String,
    stop: Arc<AtomicBool>,
    discovery_path: Option<PathBuf>,
    thread: Option<JoinHandle<()>>,
}

pub type RpcHandler = Arc<dyn Fn(RpcRequest) -> Option<RpcResponse> + Send + Sync + 'static>;

impl HttpServer {
    /// Starts the server on `127.0.0.1:<port>` (pass `0` for an OS-chosen port).
    pub fn start(
        port: u16,
        version: String,
        discovery_path: Option<PathBuf>,
        handler: RpcHandler,
    ) -> Result<Self> {
        let listener = TcpListener::bind(("127.0.0.1", port))
            .with_context(|| format!("Cannot bind MCP server to 127.0.0.1:{port}"))?;
        let addr = listener.local_addr()?;
        let token = generate_token();
        let pid = std::process::id();

        if let Some(p) = &discovery_path {
            let ep = LiveEndpoint { pid, port: addr.port(), token: token.clone(), version: version.clone() };
            write_discovery(p, &ep)?;
        }

        let stop = Arc::new(AtomicBool::new(false));
        let stop_bg = stop.clone();
        let token_bg = token.clone();
        let version_bg = version;

        let thread = std::thread::Builder::new()
            .name("dz-mcp-http".into())
            .spawn(move || {
                for stream in listener.incoming() {
                    if stop_bg.load(Ordering::Acquire) {
                        break;
                    }
                    let Ok(stream) = stream else { continue };
                    let h = handler.clone();
                    let tok = token_bg.clone();
                    let ver = version_bg.clone();
                    let _ = std::thread::Builder::new()
                        .name("dz-mcp-conn".into())
                        .spawn(move || handle_connection(stream, &tok, &ver, &*h));
                }
            })?;

        Ok(Self { addr, token, stop, discovery_path, thread: Some(thread) })
    }

    pub fn port(&self) -> u16 {
        self.addr.port()
    }

    pub fn stop(mut self) {
        self.shutdown_inner();
    }

    fn shutdown_inner(&mut self) {
        if self.stop.swap(true, Ordering::AcqRel) {
            return;
        }
        // Unblock `listener.incoming()` cleanly.
        let _ = TcpStream::connect_timeout(&self.addr, Duration::from_millis(150));
        if let Some(t) = self.thread.take() {
            let _ = t.join();
        }
        if let Some(p) = self.discovery_path.take() {
            remove_discovery(&p, std::process::id());
        }
    }
}

impl Drop for HttpServer {
    fn drop(&mut self) {
        self.shutdown_inner();
    }
}

fn is_localhost_host(host: &str) -> bool {
    let h = host.trim().to_ascii_lowercase();
    let name = h.split(':').next().unwrap_or("");
    matches!(name, "127.0.0.1" | "localhost" | "[::1]")
}

fn is_allowed_origin(origin: &str) -> bool {
    let o = origin.trim().to_ascii_lowercase();
    o.starts_with("http://127.0.0.1")
        || o.starts_with("http://localhost")
        || o.starts_with("https://127.0.0.1")
        || o.starts_with("https://localhost")
}

fn write_http(stream: &mut TcpStream, status: &str, content_type: &str, body: &[u8]) {
    let header = format!(
        "HTTP/1.1 {status}\r\nContent-Type: {content_type}\r\nContent-Length: {}\r\nConnection: close\r\nCache-Control: no-store\r\n\r\n",
        body.len()
    );
    let _ = stream.write_all(header.as_bytes());
    let _ = stream.write_all(body);
    let _ = stream.flush();
}

fn handle_connection(
    mut stream: TcpStream,
    expected_token: &str,
    version: &str,
    handler: &(dyn Fn(RpcRequest) -> Option<RpcResponse> + Send + Sync),
) {
    let _ = stream.set_read_timeout(Some(Duration::from_secs(30)));
    let _ = stream.set_write_timeout(Some(Duration::from_secs(30)));

    let Ok(cloned) = stream.try_clone() else { return };
    let mut reader = BufReader::new(cloned);

    let mut request_line = String::new();
    if reader.read_line(&mut request_line).unwrap_or(0) == 0 {
        return;
    }
    let mut parts = request_line.split_whitespace();
    let method = parts.next().unwrap_or("");
    let path = parts.next().unwrap_or("");

    let mut headers: HashMap<String, String> = HashMap::new();
    loop {
        let mut line = String::new();
        match reader.read_line(&mut line) {
            Ok(0) | Err(_) => return,
            Ok(_) => {
                let trimmed = line.trim_end_matches(['\r', '\n']);
                if trimmed.is_empty() {
                    break;
                }
                if let Some((k, v)) = trimmed.split_once(':') {
                    headers.insert(k.trim().to_ascii_lowercase(), v.trim().to_string());
                }
            }
        }
    }

    // Reject DNS-rebinding or cross-origin browser requests.
    if let Some(host) = headers.get("host") {
        if !is_localhost_host(host) {
            write_http(&mut stream, "403 Forbidden", "application/json", br#"{"error":"Forbidden host"}"#);
            return;
        }
    }
    if let Some(origin) = headers.get("origin") {
        if !is_allowed_origin(origin) {
            write_http(&mut stream, "403 Forbidden", "application/json", br#"{"error":"Forbidden origin"}"#);
            return;
        }
    }

    if method == "GET" && path == "/health" {
        let body = serde_json::json!({
            "ok": true,
            "pid": std::process::id(),
            "version": version,
        })
        .to_string();
        write_http(&mut stream, "200 OK", "application/json", body.as_bytes());
        return;
    }

    // All MCP endpoints require the per-session bearer token.
    let auth_ok = headers
        .get("authorization")
        .and_then(|v| v.strip_prefix("Bearer "))
        .is_some_and(|tok| tok == expected_token);
    if !auth_ok {
        write_http(&mut stream, "401 Unauthorized", "application/json", br#"{"error":"Unauthorized"}"#);
        return;
    }

    if method != "POST" || (path != "/mcp" && path != "/") {
        write_http(&mut stream, "404 Not Found", "application/json", br#"{"error":"Not found"}"#);
        return;
    }

    let content_len: usize = headers
        .get("content-length")
        .and_then(|v| v.parse().ok())
        .unwrap_or(0);
    if content_len == 0 || content_len > MAX_BODY_BYTES {
        write_http(&mut stream, "400 Bad Request", "application/json", br#"{"error":"Invalid Content-Length"}"#);
        return;
    }

    let mut body = vec![0u8; content_len];
    if reader.read_exact(&mut body).is_err() {
        write_http(&mut stream, "400 Bad Request", "application/json", br#"{"error":"Incomplete body"}"#);
        return;
    }

    let req: RpcRequest = match serde_json::from_slice(&body) {
        Ok(r) => r,
        Err(e) => {
            let resp = RpcResponse::err(serde_json::Value::Null, ERR_PARSE, format!("Invalid JSON: {e}"));
            let out = serde_json::to_vec(&resp).unwrap_or_default();
            write_http(&mut stream, "200 OK", "application/json", &out);
            return;
        }
    };

    if req.method.is_empty() {
        let resp = RpcResponse::err(req.id.unwrap_or(serde_json::Value::Null), ERR_INVALID_REQUEST, "Missing method");
        let out = serde_json::to_vec(&resp).unwrap_or_default();
        write_http(&mut stream, "200 OK", "application/json", &out);
        return;
    }

    match std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| handler(req))) {
        Ok(Some(resp)) => {
            let out = serde_json::to_vec(&resp).unwrap_or_default();
            write_http(&mut stream, "200 OK", "application/json", &out);
        }
        Ok(None) => {
            write_http(&mut stream, "202 Accepted", "application/json", b"");
        }
        Err(_) => {
            let resp = RpcResponse::err(serde_json::Value::Null, ERR_INTERNAL, "Internal handler panic");
            let out = serde_json::to_vec(&resp).unwrap_or_default();
            write_http(&mut stream, "500 Internal Server Error", "application/json", &out);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::protocol::RpcResponse;

    #[test]
    fn http_server_enforces_bearer_token_and_handles_rpc() {
        let handler: RpcHandler = Arc::new(|req| {
            let id = req.id?;
            Some(RpcResponse::ok(id, serde_json::json!({ "echo": req.method })))
        });
        let srv = HttpServer::start(0, "0.9.3".into(), None, handler).unwrap();
        let url_health = format!("http://127.0.0.1:{}/health", srv.port());
        let url_mcp = format!("http://127.0.0.1:{}/mcp", srv.port());

        // Health works without auth.
        let r = ureq::get(&url_health).call().unwrap();
        assert_eq!(r.status(), 200);

        // Missing token is rejected with 401.
        let err = ureq::post(&url_mcp)
            .set("Content-Type", "application/json")
            .send_string(r#"{"jsonrpc":"2.0","id":1,"method":"ping"}"#)
            .unwrap_err();
        assert!(matches!(err, ureq::Error::Status(401, _)));

        // Cross-origin request is rejected with 403.
        let err = ureq::post(&url_mcp)
            .set("Content-Type", "application/json")
            .set("Authorization", &format!("Bearer {}", srv.token))
            .set("Origin", "https://evil.example")
            .send_string(r#"{"jsonrpc":"2.0","id":1,"method":"ping"}"#)
            .unwrap_err();
        assert!(matches!(err, ureq::Error::Status(403, _)));

        // Valid token succeeds.
        let resp: RpcResponse = ureq::post(&url_mcp)
            .set("Content-Type", "application/json")
            .set("Authorization", &format!("Bearer {}", srv.token))
            .send_string(r#"{"jsonrpc":"2.0","id":42,"method":"ping"}"#)
            .unwrap()
            .into_json()
            .unwrap();
        assert_eq!(resp.id, serde_json::json!(42));
        assert_eq!(resp.result.unwrap()["echo"], "ping");

        srv.stop();
    }
}

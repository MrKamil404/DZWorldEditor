//! Model Context Protocol (MCP) server, tools, and live bridge for DZ World Editor.
pub mod base64;
pub mod http;
pub mod library_tools;
pub mod mission_tools;
pub mod protocol;
pub mod tools;
pub mod world_gen_tools;

pub use http::{default_discovery_path, HttpServer, LiveEndpoint, DEFAULT_PORT};
pub use protocol::{CallToolResult, ContentBlock, McpPermission, ResourceDef, RpcRequest, RpcResponse, ToolDef};

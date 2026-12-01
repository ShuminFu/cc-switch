//! MCP registry search (MCP-F3).
//!
//! Searches a registry that speaks the official MCP Registry API
//! (`GET /v0/servers?search=…&limit=…&cursor=…&version=latest`) and turns each
//! entry into ready-to-review install options: an MCP server spec in the same
//! shape the MCP form edits, plus the environment variables / headers the
//! server declares (required, secret, default).
//!
//! The source is a trait so tests (and future mirrors) can plug in fixtures.
//! Registry content is untrusted: commands are only generated for known
//! package registries (`npx`, `uvx`, `docker`), nothing is installed here, and
//! the result always goes through the MCP form, where the user reviews it.

use futures::future::BoxFuture;
use serde::Serialize;
use serde_json::{json, Value};

use crate::error::AppError;

pub const OFFICIAL_REGISTRY_URL: &str = "https://registry.modelcontextprotocol.io";
const MAX_LIMIT: u32 = 50;
const REQUEST_TIMEOUT: std::time::Duration = std::time::Duration::from_secs(15);
const META_KEY: &str = "io.modelcontextprotocol.registry/official";

/// Where registry pages come from.
pub trait McpRegistrySource: Send + Sync {
    /// Raw `/v0/servers` response.
    fn fetch_page<'a>(
        &'a self,
        query: &'a str,
        cursor: Option<&'a str>,
        limit: u32,
    ) -> BoxFuture<'a, Result<Value, String>>;
}

/// A registry implementing the official REST API.
pub struct HttpRegistry {
    pub base_url: String,
    pub client: reqwest::Client,
}

impl McpRegistrySource for HttpRegistry {
    fn fetch_page<'a>(
        &'a self,
        query: &'a str,
        cursor: Option<&'a str>,
        limit: u32,
    ) -> BoxFuture<'a, Result<Value, String>> {
        Box::pin(async move {
            let mut url = url::Url::parse(&format!(
                "{}/v0/servers",
                self.base_url.trim_end_matches('/')
            ))
            .map_err(|e| e.to_string())?;
            {
                let mut q = url.query_pairs_mut();
                q.append_pair("limit", &limit.to_string());
                q.append_pair("version", "latest");
                if !query.trim().is_empty() {
                    q.append_pair("search", query.trim());
                }
                if let Some(c) = cursor.filter(|c| !c.is_empty()) {
                    q.append_pair("cursor", c);
                }
            }
            let resp = self
                .client
                .get(url)
                .header(reqwest::header::ACCEPT, "application/json")
                .timeout(REQUEST_TIMEOUT)
                .send()
                .await
                .map_err(|e| e.without_url().to_string())?;
            if !resp.status().is_success() {
                return Err(format!("registry returned HTTP {}", resp.status()));
            }
            resp.json::<Value>()
                .await
                .map_err(|e| format!("invalid registry response: {}", e.without_url()))
        })
    }
}

#[derive(Debug, Clone, PartialEq, Serialize, specta::Type)]
#[serde(rename_all = "camelCase")]
pub struct McpRegistryVariable {
    pub name: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub description: Option<String>,
    pub required: bool,
    pub secret: bool,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub default: Option<String>,
}

#[derive(Debug, Clone, Serialize, specta::Type)]
#[serde(rename_all = "camelCase")]
pub struct McpRegistryInstallOption {
    /// `npm` | `pypi` | `oci` | … for packages, `remote` for hosted servers.
    pub source: String,
    /// `stdio` | `http` | `sse`
    pub transport: String,
    /// Human-readable target (package identifier or URL).
    pub label: String,
    /// Spec to prefill the MCP form with; `None` when this package type cannot
    /// be installed automatically.
    #[specta(type = Option<crate::app_config::McpServerSpecShape>)]
    pub spec: Option<Value>,
    pub env: Vec<McpRegistryVariable>,
    pub headers: Vec<McpRegistryVariable>,
}

#[derive(Debug, Clone, Serialize, specta::Type)]
#[serde(rename_all = "camelCase")]
pub struct McpRegistryEntry {
    /// Registry name, e.g. `io.github.owner/server`.
    pub name: String,
    /// Suggested CC Switch id (last name segment, sanitised).
    pub suggested_id: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub title: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub description: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub version: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub website_url: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub repository_url: Option<String>,
    pub options: Vec<McpRegistryInstallOption>,
}

#[derive(Debug, Clone, Serialize, specta::Type)]
#[serde(rename_all = "camelCase")]
pub struct McpRegistryPage {
    pub entries: Vec<McpRegistryEntry>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub next_cursor: Option<String>,
}

/// Search the registry. Errors (offline, HTTP failure) come back as
/// `AppError::Message` so the UI can show them next to the built-in presets.
pub async fn search(
    source: &dyn McpRegistrySource,
    query: &str,
    cursor: Option<&str>,
    limit: Option<u32>,
) -> Result<McpRegistryPage, AppError> {
    let limit = limit.unwrap_or(30).clamp(1, MAX_LIMIT);
    let query: String = query.chars().take(200).collect();
    let raw = source
        .fetch_page(&query, cursor, limit)
        .await
        .map_err(|e| AppError::Message(format!("MCP registry unavailable: {e}")))?;
    Ok(parse_page(&raw))
}

fn str_field<'a>(v: &'a Value, names: &[&str]) -> Option<&'a str> {
    names
        .iter()
        .find_map(|n| v.get(*n).and_then(|x| x.as_str()))
        .map(str::trim)
        .filter(|s| !s.is_empty())
}

fn bool_field(v: &Value, names: &[&str]) -> bool {
    names
        .iter()
        .find_map(|n| v.get(*n).and_then(|x| x.as_bool()))
        .unwrap_or(false)
}

fn owned(s: Option<&str>) -> Option<String> {
    s.map(str::to_string)
}

/// Parses a `/v0/servers` page (2025-09+ `{server, _meta}` items, or flat
/// server objects from older registries; camelCase or snake_case).
pub fn parse_page(raw: &Value) -> McpRegistryPage {
    let items = raw
        .get("servers")
        .and_then(|s| s.as_array())
        .cloned()
        .unwrap_or_default();
    let mut entries: Vec<McpRegistryEntry> = Vec::new();
    for item in &items {
        let server = item.get("server").unwrap_or(item);
        let meta = item
            .get("_meta")
            .or_else(|| server.get("_meta"))
            .and_then(|m| m.get(META_KEY));
        if let Some(status) = meta.and_then(|m| str_field(m, &["status"])) {
            if status != "active" {
                continue;
            }
        }
        let Some(entry) = parse_server(server) else {
            continue;
        };
        // Keep one entry per name (the registry may list several versions).
        let is_latest = meta.is_some_and(|m| bool_field(m, &["isLatest", "is_latest"]));
        match entries.iter().position(|e| e.name == entry.name) {
            Some(i) if is_latest => entries[i] = entry,
            Some(_) => {}
            None => entries.push(entry),
        }
    }
    let next_cursor = raw
        .get("metadata")
        .and_then(|m| str_field(m, &["nextCursor", "next_cursor"]))
        .map(str::to_string);
    McpRegistryPage {
        entries,
        next_cursor,
    }
}

fn parse_server(server: &Value) -> Option<McpRegistryEntry> {
    let name = str_field(server, &["name"])?.to_string();
    let mut options = Vec::new();
    for pkg in server
        .get("packages")
        .and_then(|p| p.as_array())
        .into_iter()
        .flatten()
    {
        if let Some(opt) = package_option(pkg) {
            options.push(opt);
        }
    }
    for remote in server
        .get("remotes")
        .and_then(|p| p.as_array())
        .into_iter()
        .flatten()
    {
        if let Some(opt) = remote_option(remote) {
            options.push(opt);
        }
    }
    let repository_url = server
        .get("repository")
        .and_then(|r| str_field(r, &["url"]))
        .filter(|u| u.starts_with("https://"))
        .map(str::to_string);
    let website_url = str_field(server, &["websiteUrl", "website_url"])
        .filter(|u| u.starts_with("https://") || u.starts_with("http://"))
        .map(str::to_string);
    Some(McpRegistryEntry {
        suggested_id: suggested_id(&name),
        title: owned(str_field(server, &["title"])),
        description: owned(str_field(server, &["description"])),
        version: owned(str_field(server, &["version"]).or_else(|| {
            server
                .get("version_detail")
                .and_then(|v| str_field(v, &["version"]))
        })),
        website_url,
        repository_url,
        options,
        name,
    })
}

/// `io.github.owner/my-server` → `my-server`; only `[A-Za-z0-9_-]` kept.
fn suggested_id(name: &str) -> String {
    let last = name.rsplit('/').next().unwrap_or(name);
    let id: String = last
        .chars()
        .map(|c| {
            if c.is_ascii_alphanumeric() || c == '-' || c == '_' {
                c
            } else {
                '-'
            }
        })
        .collect();
    let id = id.trim_matches('-').to_string();
    if id.is_empty() {
        "mcp-server".into()
    } else {
        id
    }
}

fn variables(list: Option<&Value>) -> Vec<McpRegistryVariable> {
    list.and_then(|l| l.as_array())
        .into_iter()
        .flatten()
        .filter_map(|v| {
            let name = str_field(v, &["name"])?.to_string();
            Some(McpRegistryVariable {
                name,
                description: owned(str_field(v, &["description"])),
                required: bool_field(v, &["isRequired", "is_required"]),
                secret: bool_field(v, &["isSecret", "is_secret"]),
                default: owned(str_field(v, &["default", "value"])),
            })
        })
        .collect()
}

/// Value for a variable in the generated spec: its default / fixed value, or
/// empty for the user to fill in.
fn var_map(vars: &[McpRegistryVariable]) -> serde_json::Map<String, Value> {
    vars.iter()
        .map(|v| {
            (
                v.name.clone(),
                Value::String(v.default.clone().unwrap_or_default()),
            )
        })
        .collect()
}

/// Expands `runtimeArguments` / `packageArguments` into argv entries.
fn arguments(list: Option<&Value>) -> Vec<String> {
    let mut out = Vec::new();
    for arg in list.and_then(|l| l.as_array()).into_iter().flatten() {
        let kind = str_field(arg, &["type"]).unwrap_or("positional");
        let value = str_field(arg, &["value", "default"]);
        let required = bool_field(arg, &["isRequired", "is_required"]);
        match kind {
            "named" => {
                let Some(flag) = str_field(arg, &["name"]) else {
                    continue;
                };
                match value {
                    Some(v) => {
                        out.push(flag.to_string());
                        out.push(v.to_string());
                    }
                    None if required => {
                        out.push(flag.to_string());
                        out.push(format!(
                            "<{}>",
                            str_field(arg, &["valueHint", "value_hint"])
                                .unwrap_or(flag.trim_start_matches('-'))
                        ));
                    }
                    None => {}
                }
            }
            _ => match value {
                Some(v) => out.push(v.to_string()),
                None if required => out.push(format!(
                    "<{}>",
                    str_field(arg, &["valueHint", "value_hint"]).unwrap_or("value")
                )),
                None => {}
            },
        }
    }
    out
}

fn package_option(pkg: &Value) -> Option<McpRegistryInstallOption> {
    let registry =
        str_field(pkg, &["registryType", "registry_type", "registry_name"])?.to_ascii_lowercase();
    let identifier = str_field(pkg, &["identifier", "name"])?;
    let version = str_field(pkg, &["version"]).filter(|v| *v != "latest");
    let transport = pkg
        .get("transport")
        .and_then(|t| str_field(t, &["type"]))
        .unwrap_or("stdio");
    let env = variables(
        pkg.get("environmentVariables")
            .or_else(|| pkg.get("environment_variables")),
    );
    let runtime_args = arguments(
        pkg.get("runtimeArguments")
            .or_else(|| pkg.get("runtime_arguments")),
    );
    let package_args = arguments(
        pkg.get("packageArguments")
            .or_else(|| pkg.get("package_arguments")),
    );

    let label = match version {
        Some(v) => format!("{identifier}@{v}"),
        None => identifier.to_string(),
    };
    let command_and_args: Option<(String, Vec<String>)> = if transport != "stdio" {
        // A package serving HTTP has to be started separately first.
        None
    } else {
        match registry.as_str() {
            "npm" => {
                let target = match version {
                    Some(v) => format!("{identifier}@{v}"),
                    None => identifier.to_string(),
                };
                let mut args = runtime_args.clone();
                if !args.iter().any(|a| a == "-y" || a == "--yes") {
                    args.insert(0, "-y".into());
                }
                args.push(target);
                Some(("npx".into(), args))
            }
            "pypi" => {
                let target = match version {
                    Some(v) => format!("{identifier}=={v}"),
                    None => identifier.to_string(),
                };
                let mut args = runtime_args.clone();
                args.push(target);
                Some(("uvx".into(), args))
            }
            "oci" | "docker" => {
                let image = match version {
                    Some(v) if !identifier.contains(':') && !identifier.contains('@') => {
                        format!("{identifier}:{v}")
                    }
                    _ => identifier.to_string(),
                };
                let mut args: Vec<String> = vec!["run".into(), "-i".into(), "--rm".into()];
                for v in &env {
                    args.push("-e".into());
                    args.push(v.name.clone());
                }
                args.extend(runtime_args.iter().cloned());
                args.push(image);
                Some(("docker".into(), args))
            }
            _ => None,
        }
    };

    let spec = command_and_args.map(|(command, mut args)| {
        args.extend(package_args);
        let mut spec = json!({ "type": "stdio", "command": command, "args": args });
        if !env.is_empty() {
            spec["env"] = Value::Object(var_map(&env));
        }
        spec
    });

    Some(McpRegistryInstallOption {
        source: registry,
        transport: match transport {
            "streamable-http" | "streamable_http" | "http" => "http".into(),
            other => other.to_string(),
        },
        label,
        spec,
        env,
        headers: Vec::new(),
    })
}

fn remote_option(remote: &Value) -> Option<McpRegistryInstallOption> {
    let url = str_field(remote, &["url"])?;
    if !(url.starts_with("https://") || url.starts_with("http://")) {
        return None;
    }
    let transport = match str_field(remote, &["type", "transport_type"]).unwrap_or("") {
        "sse" => "sse",
        "streamable-http" | "streamable_http" | "http" => "http",
        _ => crate::mcp::infer_remote_type(url),
    };
    let headers = variables(remote.get("headers"));
    let mut spec = json!({ "type": transport, "url": url });
    if !headers.is_empty() {
        spec["headers"] = Value::Object(var_map(&headers));
    }
    Some(McpRegistryInstallOption {
        source: "remote".into(),
        transport: transport.into(),
        label: url.to_string(),
        spec: Some(spec),
        env: Vec::new(),
        headers,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    const FIXTURE: &str = r#"{
      "servers": [
        {
          "server": {
            "name": "io.example/files",
            "title": "Files",
            "description": "File access",
            "version": "1.2.0",
            "websiteUrl": "https://example.io",
            "repository": { "url": "https://git.example/files", "source": "github" },
            "packages": [
              {
                "registryType": "npm",
                "identifier": "@example/files-mcp",
                "version": "1.2.0",
                "runtimeHint": "npx",
                "transport": { "type": "stdio" },
                "runtimeArguments": [{ "type": "positional", "value": "-y" }],
                "packageArguments": [
                  { "type": "named", "name": "--root", "isRequired": true, "valueHint": "dir" },
                  { "type": "named", "name": "--mode", "value": "ro" }
                ],
                "environmentVariables": [
                  { "name": "FILES_TOKEN", "isRequired": true, "isSecret": true, "description": "Token" },
                  { "name": "FILES_LOG", "default": "info" }
                ]
              },
              { "registryType": "pypi", "identifier": "files-mcp", "version": "1.2.0", "transport": { "type": "stdio" } },
              { "registryType": "oci", "identifier": "docker.io/example/files", "version": "1.2.0",
                "environmentVariables": [{ "name": "FILES_TOKEN", "isSecret": true }] },
              { "registryType": "mcpb", "identifier": "https://example.io/files.mcpb" }
            ]
          },
          "_meta": { "io.modelcontextprotocol.registry/official": { "status": "active", "isLatest": true } }
        },
        {
          "server": {
            "name": "io.example/hosted",
            "version": "0.1.0",
            "remotes": [
              { "type": "streamable-http", "url": "https://mcp.example.io/mcp",
                "headers": [{ "name": "Authorization", "value": "Bearer {api_key}", "isRequired": true, "isSecret": true }] },
              { "type": "sse", "url": "https://mcp.example.io/sse" },
              { "type": "streamable-http", "url": "file:///etc/passwd" }
            ]
          },
          "_meta": { "io.modelcontextprotocol.registry/official": { "status": "active", "isLatest": false } }
        },
        {
          "server": { "name": "io.example/hosted", "version": "0.2.0", "remotes": [{ "type": "sse", "url": "https://new.example.io/sse" }] },
          "_meta": { "io.modelcontextprotocol.registry/official": { "status": "active", "isLatest": true } }
        },
        {
          "server": { "name": "io.example/old", "packages": [] },
          "_meta": { "io.modelcontextprotocol.registry/official": { "status": "deprecated" } }
        }
      ],
      "metadata": { "nextCursor": "io.example/hosted:0.2.0", "count": 4 }
    }"#;

    struct Fixture(Value, std::sync::Mutex<Vec<(String, Option<String>, u32)>>);

    impl McpRegistrySource for Fixture {
        fn fetch_page<'a>(
            &'a self,
            query: &'a str,
            cursor: Option<&'a str>,
            limit: u32,
        ) -> BoxFuture<'a, Result<Value, String>> {
            self.1
                .lock()
                .unwrap()
                .push((query.to_string(), cursor.map(str::to_string), limit));
            let v = self.0.clone();
            Box::pin(async move { Ok(v) })
        }
    }

    struct Offline;

    impl McpRegistrySource for Offline {
        fn fetch_page<'a>(
            &'a self,
            _: &'a str,
            _: Option<&'a str>,
            _: u32,
        ) -> BoxFuture<'a, Result<Value, String>> {
            Box::pin(async { Err("error sending request".to_string()) })
        }
    }

    #[tokio::test]
    async fn parses_packages_remotes_and_variables() {
        let src = Fixture(serde_json::from_str(FIXTURE).unwrap(), Default::default());
        let page = search(&src, "files", Some("c1"), Some(500)).await.unwrap();
        assert_eq!(
            src.1.lock().unwrap()[0],
            ("files".to_string(), Some("c1".to_string()), MAX_LIMIT)
        );
        assert_eq!(page.next_cursor.as_deref(), Some("io.example/hosted:0.2.0"));
        // deprecated dropped, duplicate name collapsed to the latest version
        assert_eq!(page.entries.len(), 2);

        let files = &page.entries[0];
        assert_eq!(files.suggested_id, "files");
        assert_eq!(files.title.as_deref(), Some("Files"));
        assert_eq!(
            files.repository_url.as_deref(),
            Some("https://git.example/files")
        );
        assert_eq!(files.options.len(), 4);

        let npm = &files.options[0];
        assert_eq!(npm.transport, "stdio");
        assert_eq!(
            npm.spec.as_ref().unwrap(),
            &json!({
                "type": "stdio",
                "command": "npx",
                "args": ["-y", "@example/files-mcp@1.2.0", "--root", "<dir>", "--mode", "ro"],
                "env": { "FILES_TOKEN": "", "FILES_LOG": "info" }
            })
        );
        assert!(npm.env[0].required && npm.env[0].secret);
        crate::mcp::validate_server_spec(npm.spec.as_ref().unwrap()).unwrap();

        assert_eq!(
            files.options[1].spec.as_ref().unwrap()["args"],
            json!(["files-mcp==1.2.0"])
        );
        assert_eq!(files.options[1].spec.as_ref().unwrap()["command"], "uvx");
        assert_eq!(
            files.options[2].spec.as_ref().unwrap()["args"],
            json!([
                "run",
                "-i",
                "--rm",
                "-e",
                "FILES_TOKEN",
                "docker.io/example/files:1.2.0"
            ])
        );
        // unsupported package type is listed but not installable
        assert_eq!(files.options[3].source, "mcpb");
        assert!(files.options[3].spec.is_none());

        let hosted = &page.entries[1];
        assert_eq!(hosted.version.as_deref(), Some("0.2.0"));
        assert_eq!(hosted.options.len(), 1);
        assert_eq!(
            hosted.options[0].spec.as_ref().unwrap(),
            &json!({ "type": "sse", "url": "https://new.example.io/sse" })
        );
    }

    #[test]
    fn remote_headers_and_non_http_urls() {
        let raw: Value = serde_json::from_str(FIXTURE).unwrap();
        let server = &raw["servers"][1]["server"];
        let entry = parse_server(server).unwrap();
        // file:// remote dropped
        assert_eq!(entry.options.len(), 2);
        assert_eq!(
            entry.options[0].spec.as_ref().unwrap(),
            &json!({
                "type": "http",
                "url": "https://mcp.example.io/mcp",
                "headers": { "Authorization": "Bearer {api_key}" }
            })
        );
        assert!(entry.options[0].headers[0].secret);
    }

    #[test]
    fn parses_legacy_flat_snake_case_entries() {
        let raw = json!({
            "servers": [{
                "name": "io.example/legacy",
                "version_detail": { "version": "0.0.1" },
                "packages": [{
                    "registry_name": "npm", "name": "legacy-mcp", "version": "0.0.1",
                    "environment_variables": [{ "name": "LEGACY_API_KEY", "is_required": true }]
                }]
            }],
            "metadata": { "next_cursor": "x" }
        });
        let page = parse_page(&raw);
        assert_eq!(page.entries[0].version.as_deref(), Some("0.0.1"));
        let opt = &page.entries[0].options[0];
        assert_eq!(
            opt.spec.as_ref().unwrap()["args"],
            json!(["-y", "legacy-mcp@0.0.1"])
        );
        assert!(opt.env[0].required);
        assert_eq!(page.next_cursor.as_deref(), Some("x"));
    }

    #[tokio::test]
    async fn offline_source_is_a_readable_error() {
        let err = search(&Offline, "x", None, None).await.unwrap_err();
        assert!(err.to_string().contains("MCP registry unavailable"));
    }

    #[test]
    fn suggested_ids_are_sanitised() {
        assert_eq!(suggested_id("io.github.me/My Server!"), "My-Server");
        assert_eq!(suggested_id("///"), "mcp-server");
    }

    #[tokio::test]
    async fn http_source_sends_query_parameters() {
        use axum::{extract::Query, routing::get, Json, Router};
        use std::collections::HashMap;
        let router = Router::new().route(
            "/v0/servers",
            get(|Query(q): Query<HashMap<String, String>>| async move {
                assert_eq!(q.get("search").map(String::as_str), Some("fetch"));
                assert_eq!(q.get("version").map(String::as_str), Some("latest"));
                assert_eq!(q.get("limit").map(String::as_str), Some("5"));
                Json(json!({ "servers": [{ "server": { "name": "a/fetch" } }], "metadata": {} }))
            }),
        );
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let addr = listener.local_addr().unwrap();
        tokio::spawn(async move { axum::serve(listener, router).await.unwrap() });
        let src = HttpRegistry {
            base_url: format!("http://{addr}/"),
            client: reqwest::Client::builder().no_proxy().build().unwrap(),
        };
        let page = search(&src, "fetch", None, Some(5)).await.unwrap();
        assert_eq!(page.entries[0].suggested_id, "fetch");
    }
}

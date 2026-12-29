use serde_json::{json, Value};
use std::io::{Read, Write};
use std::net::TcpStream;
use std::path::Path;
use base64::{engine::general_purpose::STANDARD, Engine as _};
use scribe_core::storage_fs::{self, ListOpts};

fn read_http_request(stream: &mut TcpStream) -> Option<(String, String, Vec<u8>)> {
    let _ = stream.set_read_timeout(Some(std::time::Duration::from_secs(8)));
    let mut buf = Vec::with_capacity(4096);
    let mut chunk = [0u8; 2048];
    loop {
        match stream.read(&mut chunk) {
            Ok(0) => break,
            Ok(n) => {
                buf.extend_from_slice(&chunk[..n]);
                if let Some(idx) = find_header_end(&buf) {
                    let header_bytes = &buf[..idx];
                    let headers = String::from_utf8_lossy(header_bytes).to_string();
                    let first_line = headers.lines().next()?.to_string();
                    let content_length = match crate::security::http_content_length(
                        &headers,
                        110 * 1024 * 1024,
                    ) {
                        Ok(len) => len,
                        Err(_) => return None,
                    };
                    let mut body = buf[idx..].to_vec();
                    while body.len() < content_length {
                        match stream.read(&mut chunk) {
                            Ok(0) => break,
                            Ok(n) => body.extend_from_slice(&chunk[..n]),
                            Err(_) => break,
                        }
                    }
                    if body.len() > content_length {
                        body.truncate(content_length);
                    }
                    return Some((first_line, headers, body));
                }
                if buf.len() > 64_000 {
                    break;
                }
            }
            Err(_) => break,
        }
    }
    None
}

fn find_header_end(buf: &[u8]) -> Option<usize> {
    buf.windows(4).position(|w| w == b"\r\n\r\n").map(|i| i + 4)
}

fn query_param(path: &str, key: &str) -> Option<String> {
    let q = path.split_once('?')?.1;
    for pair in q.split('&') {
        let mut parts = pair.splitn(2, '=');
        let k = parts.next()?;
        let v = parts.next().unwrap_or("");
        if k == key {
            return Some(urlencoding_decode(v));
        }
    }
    None
}

fn urlencoding_decode(value: &str) -> String {
    let bytes = value.as_bytes();
    let mut out = Vec::with_capacity(bytes.len());
    let mut i = 0;
    while i < bytes.len() {
        match bytes[i] {
            b'+' => {
                out.push(b' ');
                i += 1;
            }
            b'%' if i + 2 < bytes.len() => {
                let hex = &value[i + 1..i + 3];
                if let Ok(b) = u8::from_str_radix(hex, 16) {
                    out.push(b);
                    i += 3;
                } else {
                    out.push(bytes[i]);
                    i += 1;
                }
            }
            b => {
                out.push(b);
                i += 1;
            }
        }
    }
    String::from_utf8_lossy(&out).into_owned()
}

fn path_only(full: &str) -> &str {
    full.split_once('?').map(|(p, _)| p).unwrap_or(full)
}

fn write_response(stream: &mut TcpStream, status: &str, content_type: &str, body: &[u8]) {
    let header = format!(
        "HTTP/1.1 {status}\r\nContent-Type: {content_type}\r\nContent-Length: {}\r\nConnection: close\r\nCache-Control: no-store\r\nX-Content-Type-Options: nosniff\r\n\r\n",
        body.len()
    );
    let _ = stream.write_all(header.as_bytes());
    let _ = stream.write_all(body);
    let _ = stream.flush();
}

pub(crate) fn bearer_token_from_headers(headers: &str) -> Option<String> {
    for line in headers.lines() {
        let lower = line.to_ascii_lowercase();
        if let Some(rest) = lower.strip_prefix("authorization:") {
            let original = line.get(line.len() - rest.len()..).unwrap_or(rest).trim();
            if original.len() >= 7 && original[..7].eq_ignore_ascii_case("bearer ") {
                return Some(original[7..].trim().to_string());
            }
        }
    }
    None
}

/// Presented Files API token: Bearer header, or `access_token` query on GET docs/GraphQL shells only.
pub(crate) fn presented_access_token(headers: &str, method: &str, full_path: &str) -> Option<String> {
    if let Some(token) = bearer_token_from_headers(headers) {
        return Some(token);
    }
    // Browser-opened docs / OpenAPI may pass the token once via query (not for data APIs).
    if method != "GET" {
        return None;
    }
    let path = path_only(full_path);
    if matches!(path, "/docs" | "/swagger" | "/swagger-ui" | "/openapi.json" | "/graphql") {
        return query_param(full_path, "access_token");
    }
    None
}

/// Equality check for unit tests; production validates via the token session.
#[cfg(test)]
pub(crate) fn token_authorized(headers: &str, full_path: &str, expected: &str) -> bool {
    token_authorized_method(headers, "GET", full_path, expected)
}

#[cfg(test)]
pub(crate) fn token_authorized_method(
    headers: &str,
    method: &str,
    full_path: &str,
    expected: &str,
) -> bool {
    presented_access_token(headers, method, full_path).as_deref() == Some(expected)
}

/// Conservative path-escape detector for unit tests / HTTP preflight.
pub(crate) fn path_escapes_files_root(relative: &str) -> bool {
    if relative.is_empty() {
        return false;
    }
    let mut depth = 0i32;
    for part in relative.replace('\\', "/").split('/') {
        if part.is_empty() || part == "." {
            continue;
        }
        if part == ".." {
            depth -= 1;
            if depth < 0 {
                return true;
            }
        } else {
            depth += 1;
        }
    }
    false
}

fn require_safe_rel(relative: &str) -> Result<(), String> {
    if path_escapes_files_root(relative) {
        return Err("InvalidPath: path escapes files root".into());
    }
    Ok(())
}

fn query_rel(full_path: &str) -> Result<String, String> {
    let rel = query_param(full_path, "path").unwrap_or_default();
    require_safe_rel(&rel)?;
    Ok(rel)
}

fn optional_query_rel(full_path: &str) -> Result<Option<String>, String> {
    match query_param(full_path, "path") {
        Some(rel) => {
            require_safe_rel(&rel)?;
            Ok(Some(rel))
        }
        None => Ok(None),
    }
}

fn payload_rel<'a>(payload: &'a Value, key: &str) -> Result<&'a str, String> {
    let rel = payload.get(key).and_then(|v| v.as_str()).unwrap_or("");
    require_safe_rel(rel)?;
    Ok(rel)
}

fn write_json(stream: &mut TcpStream, status: &str, value: &Value) {
    let body = serde_json::to_vec(value).unwrap_or_else(|_| b"{}".to_vec());
    write_response(stream, status, "application/json; charset=utf-8", &body);
}

fn write_err(stream: &mut TcpStream, message: &str) {
    let status = if message.starts_with("NotFound:") {
        "404 Not Found"
    } else if message.starts_with("InvalidPath:")
        || message.starts_with("NotADirectory:")
        || message.starts_with("NotAFile:")
        || message.starts_with("NotEmpty:")
        || message.starts_with("AlreadyExists:")
        || message.starts_with("RootProtected:")
        || message.starts_with("TooLarge:")
    {
        "400 Bad Request"
    } else {
        "500 Internal Server Error"
    };
    write_json(stream, status, &json!({ "error": message }));
}

fn strip_data_url_base64(data: &str) -> &str {
    data.split_once(',').map(|(_, d)| d).unwrap_or(data)
}

fn graphiql_html(port: u16) -> String {
    format!(
        r#"<!DOCTYPE html>
<html lang="en">
<head>
  <meta charset="utf-8"/>
  <title>Scribe Files API · GraphiQL</title>
  <style>
    :root {{ color-scheme: dark; }}
    body {{ margin: 0; font-family: ui-monospace, SFMono-Regular, Menlo, monospace;
      background: #12110f; color: #e8e4dc; }}
    header {{ padding: 14px 18px; border-bottom: 1px solid #2a2824;
      display: flex; gap: 12px; align-items: baseline; flex-wrap: wrap; }}
    header strong {{ letter-spacing: 0.06em; text-transform: uppercase; font-size: 11px;
      color: #c4a574; }}
    header span {{ opacity: 0.7; font-size: 12px; }}
    main {{ padding: 18px; display: grid; gap: 14px; max-width: 920px; }}
    textarea {{ width: 100%; min-height: 160px; background: #1a1916; color: #e8e4dc;
      border: 1px solid #333029; border-radius: 8px; padding: 12px; font: inherit; }}
    button {{ background: #c4a574; color: #12110f; border: 0; border-radius: 6px;
      padding: 8px 14px; font-weight: 700; cursor: pointer; }}
    pre {{ background: #1a1916; border: 1px solid #333029; border-radius: 8px;
      padding: 12px; overflow: auto; white-space: pre-wrap; }}
    code {{ color: #9ecbff; }}
  </style>
</head>
<body>
  <header>
    <strong>Scribe Files API</strong>
    <span>http://127.0.0.1:{port}/graphql · loopback only</span>
  </header>
  <main>
    <p>Try a query against the local Files sandbox.</p>
    <textarea id="q">query {{
  storageFsList(path: "inbox") {{
    path
    count
    entries {{ path name kind sizeBytes }}
  }}
}}</textarea>
    <button id="run" type="button">Run</button>
    <pre id="out">Ready.</pre>
  </main>
  <script>
    const out = document.getElementById('out');
    document.getElementById('run').onclick = async () => {{
      out.textContent = 'Running…';
      try {{
        const token = new URLSearchParams(location.search).get('access_token');
        const headers = {{ 'content-type': 'application/json' }};
        if (token) headers.authorization = 'Bearer ' + token;
        const res = await fetch('/graphql', {{
          method: 'POST',
          headers,
          body: JSON.stringify({{ query: document.getElementById('q').value }}),
        }});
        const json = await res.json();
        out.textContent = JSON.stringify(json, null, 2);
      }} catch (e) {{
        out.textContent = String(e);
      }}
    }};
  </script>
</body>
</html>"#
    )
}

const GRAPHQL_MAX_QUERY: usize = 8_000;
const GRAPHQL_MAX_FIELDS: usize = 8;

fn graphql_payload(body: &[u8]) -> Result<(Value, String), String> {
    let payload: Value =
        serde_json::from_slice(body).map_err(|e| format!("InvalidPath: bad JSON ({e})"))?;
    let query = payload
        .get("query")
        .and_then(|v| v.as_str())
        .unwrap_or("")
        .to_string();
    if query.len() > GRAPHQL_MAX_QUERY {
        return Err("InvalidPath: GraphQL query is too large".into());
    }
    Ok((payload, query))
}

fn graphql_has_alias(query: &str) -> bool {
    let bytes = query.as_bytes();
    let mut i = 0;
    let mut depth = 0i32;
    let mut paren = 0i32;
    while i < bytes.len() {
        match bytes[i] {
            b'{' => depth += 1,
            b'}' => depth -= 1,
            b'(' => paren += 1,
            b')' => paren -= 1,
            b'"' => {
                i += 1;
                while i < bytes.len() && bytes[i] != b'"' {
                    if bytes[i] == b'\\' {
                        i += 1;
                    }
                    i += 1;
                }
            }
            _ if depth >= 1
                && paren == 0
                && (bytes[i].is_ascii_alphabetic() || bytes[i] == b'_') =>
            {
                i += 1;
                while i < bytes.len() && (bytes[i].is_ascii_alphanumeric() || bytes[i] == b'_') {
                    i += 1;
                }
                let mut j = i;
                while j < bytes.len() && bytes[j].is_ascii_whitespace() {
                    j += 1;
                }
                if j < bytes.len() && bytes[j] == b':' {
                    return true;
                }
                continue;
            }
            _ => {}
        }
        i += 1;
    }
    false
}

fn graphql_root_fields(query: &str) -> Vec<String> {
    let bytes = query.as_bytes();
    let mut fields = Vec::new();
    let mut i = 0;
    let mut depth = 0i32;
    let mut paren = 0i32;
    while i < bytes.len() {
        match bytes[i] {
            b'{' => depth += 1,
            b'}' => depth -= 1,
            b'(' => paren += 1,
            b')' => paren = paren.saturating_sub(1),
            b'"' => {
                i += 1;
                while i < bytes.len() && bytes[i] != b'"' {
                    if bytes[i] == b'\\' {
                        i += 1;
                    }
                    i += 1;
                }
            }
            _ if depth == 1
                && paren == 0
                && (bytes[i].is_ascii_alphabetic() || bytes[i] == b'_') =>
            {
                let start = i;
                i += 1;
                while i < bytes.len() && (bytes[i].is_ascii_alphanumeric() || bytes[i] == b'_') {
                    i += 1;
                }
                fields.push(query[start..i].to_string());
                continue;
            }
            _ => {}
        }
        i += 1;
    }
    fields
}

pub(crate) fn graphql_operation_count(body: &[u8]) -> Result<u32, String> {
    let (_, query) = graphql_payload(body)?;
    if graphql_has_alias(&query) {
        return Err("InvalidPath: GraphQL aliases are not allowed".into());
    }
    let fields = graphql_root_fields(&query);
    if fields.len() > GRAPHQL_MAX_FIELDS {
        return Err("InvalidPath: too many GraphQL operations in one request".into());
    }
    Ok(fields.len().max(1) as u32)
}

fn inline_graphql_path(query: &str) -> &str {
    query
        .split("path:")
        .nth(1)
        .and_then(|rest| {
            let rest = rest.trim_start();
            if let Some(s) = rest.strip_prefix('"') {
                s.split('"').next()
            } else {
                Some("")
            }
        })
        .unwrap_or("")
}

fn graphql_path<'a>(payload: &'a Value, query: &'a str) -> &'a str {
    payload
        .pointer("/variables/path")
        .and_then(|v| v.as_str())
        .unwrap_or_else(|| inline_graphql_path(query))
}

fn execute_graphql_field(
    documents_dir: &Path,
    payload: &Value,
    query: &str,
    field: &str,
) -> Result<Value, String> {
    match field {
        "storageFsList" => {
            let path = graphql_path(payload, query);
            require_safe_rel(path)?;
            let entries = storage_fs::list(
                documents_dir,
                ListOpts {
                    path: Some(path.to_string()),
                    recursive: false,
                    depth: None,
                },
            )?;
            Ok(json!({
                "path": path,
                "count": entries.len(),
                "entries": entries,
            }))
        }
        "storageFsStat" => {
            let path = graphql_path(payload, query);
            require_safe_rel(path)?;
            Ok(json!(storage_fs::stat(documents_dir, path)?))
        }
        "storageFsExists" => {
            let path = graphql_path(payload, query);
            require_safe_rel(path)?;
            Ok(json!(storage_fs::exists(documents_dir, path)?))
        }
        "storageFsSearch" => {
            let q = payload
                .pointer("/variables/query")
                .and_then(|v| v.as_str())
                .unwrap_or("");
            let path = payload.pointer("/variables/path").and_then(|v| v.as_str());
            if let Some(path) = path {
                require_safe_rel(path)?;
            }
            let glob = payload.pointer("/variables/glob").and_then(|v| v.as_str());
            Ok(json!(storage_fs::search(
                documents_dir,
                q,
                path,
                glob,
                Some(50)
            )?))
        }
        "storageFsDiskUsage" => {
            let path = payload
                .pointer("/variables/path")
                .and_then(|v| v.as_str())
                .unwrap_or("");
            require_safe_rel(path)?;
            Ok(json!(storage_fs::disk_usage(documents_dir, path)?))
        }
        "storageFsTree" => {
            let path = payload
                .pointer("/variables/path")
                .and_then(|v| v.as_str())
                .unwrap_or("");
            require_safe_rel(path)?;
            Ok(json!(storage_fs::tree(documents_dir, path, Some(3))?))
        }
        "storageFsRecent" => {
            let path = payload.pointer("/variables/path").and_then(|v| v.as_str());
            if let Some(path) = path {
                require_safe_rel(path)?;
            }
            Ok(json!(storage_fs::recent(
                documents_dir,
                path,
                Some(20),
                true
            )?))
        }
        "storageFsPreview" => {
            let path = graphql_path(payload, query);
            require_safe_rel(path)?;
            Ok(json!(storage_fs::preview(documents_dir, path, Some(500))?))
        }
        "storageFsChecksum" => {
            let path = graphql_path(payload, query);
            require_safe_rel(path)?;
            Ok(json!(storage_fs::checksum_sha256(documents_dir, path)?))
        }
        "__schema" | "storageFsHealth" => Ok(json!({ "ok": true, "root": "files/" })),
        _ => Err(format!(
            "Supported fields: storageFsList, storageFsStat, storageFsExists, storageFsSearch, storageFsDiskUsage, storageFsTree, storageFsRecent, storageFsPreview, storageFsChecksum, storageFsHealth. Unknown field {field}."
        )),
    }
}

fn handle_graphql(documents_dir: &Path, body: &[u8]) -> Result<Value, String> {
    let (payload, query) = graphql_payload(body)?;
    if graphql_has_alias(&query) {
        return Err("InvalidPath: GraphQL aliases are not allowed".into());
    }
    let mut fields = graphql_root_fields(&query);
    if fields.is_empty() {
        if query.contains("__schema") || query.contains("storageFsHealth") {
            fields.push("storageFsHealth".into());
        } else {
            return Ok(json!({
                "errors": [{
                    "message": "Supported fields: storageFsList, storageFsStat, storageFsExists, storageFsSearch, storageFsDiskUsage, storageFsTree, storageFsRecent, storageFsPreview, storageFsChecksum, storageFsHealth."
                }]
            }));
        }
    }
    if fields.len() > GRAPHQL_MAX_FIELDS {
        return Err("InvalidPath: too many GraphQL operations in one request".into());
    }

    let mut data = serde_json::Map::new();
    for field in fields {
        let value = execute_graphql_field(documents_dir, &payload, &query, &field)?;
        data.insert(field, value);
    }
    Ok(json!({ "data": data }))
}

pub fn handle_connection(
    mut stream: TcpStream,
    peer: Option<std::net::SocketAddr>,
    documents_dir: &Path,
    port: u16,
    session: &crate::security::TokenSession,
    limiter: &crate::security::RateLimiter,
) {
    let Some((first_line, headers, body_bytes)) = read_http_request(&mut stream) else {
        write_response(&mut stream, "400 Bad Request", "text/plain", b"bad request");
        return;
    };

    let mut parts = first_line.split_whitespace();
    let method = parts.next().unwrap_or("");
    let full_path = parts.next().unwrap_or("/");
    let path = path_only(full_path);

    if method == "OPTIONS" {
        write_response(&mut stream, "204 No Content", "text/plain", b"");
        return;
    }

    let key = crate::security::client_key(peer);
    if !limiter.check(&key) {
        write_json(
            &mut stream,
            "429 Too Many Requests",
            &json!({ "error": "rate limit exceeded" }),
        );
        return;
    }

    let auth_ok = presented_access_token(&headers, method, full_path)
        .as_deref()
        .map(|t| session.is_valid(t))
        .unwrap_or(false);

    // Minimal unauthenticated probe — no directory paths or catalog.
    if method == "GET" && path == "/v1/fs/health" && !auth_ok {
        write_json(
            &mut stream,
            "200 OK",
            &json!({
                "ok": true,
                "auth": "required",
                "tokenTtlHintSec": crate::security::FILES_TOKEN_TTL.as_secs(),
            }),
        );
        return;
    }

    if !auth_ok {
        let expired = session.is_expired();
        write_json(
            &mut stream,
            "401 Unauthorized",
            &json!({
                "error": if expired {
                    "token expired — restart Files API from Settings"
                } else {
                    "missing or invalid bearer token"
                }
            }),
        );
        return;
    }

    if method == "GET" && path == "/openapi.json" {
        write_json(
            &mut stream,
            "200 OK",
            &super::openapi::openapi_document(port),
        );
        return;
    }

    if method == "GET" && (path == "/docs" || path == "/swagger" || path == "/swagger-ui") {
        let html = super::openapi::swagger_demo_html(port);
        write_response(
            &mut stream,
            "200 OK",
            "text/html; charset=utf-8",
            html.as_bytes(),
        );
        return;
    }

    if method == "GET" && path == "/graphql" {
        let html = graphiql_html(port);
        write_response(
            &mut stream,
            "200 OK",
            "text/html; charset=utf-8",
            html.as_bytes(),
        );
        return;
    }

    if method == "POST" && path == "/graphql" {
        match graphql_operation_count(&body_bytes) {
            Ok(ops) => {
                for _ in 1..ops {
                    if !limiter.check(&key) {
                        write_json(
                            &mut stream,
                            "429 Too Many Requests",
                            &json!({ "error": "rate limit exceeded" }),
                        );
                        return;
                    }
                }
            }
            Err(e) => {
                write_err(&mut stream, &e);
                return;
            }
        }
        match handle_graphql(documents_dir, &body_bytes) {
            Ok(v) => write_json(&mut stream, "200 OK", &v),
            Err(e) => write_err(&mut stream, &e),
        }
        return;
    }

    if method == "GET" && path == "/v1/fs/health" {
        write_json(
            &mut stream,
            "200 OK",
            &json!({
                "ok": true,
                "port": port,
                "filesRoot": documents_dir.join("files").to_string_lossy(),
                "endpoints": super::endpoint_catalog(),
            }),
        );
        return;
    }

    if method == "GET" && path == "/v1/fs/list" {
        let rel = match query_rel(full_path) {
            Ok(r) => r,
            Err(e) => {
                write_err(&mut stream, &e);
                return;
            }
        };
        let recursive = query_param(full_path, "recursive")
            .map(|v| v == "1" || v.eq_ignore_ascii_case("true"))
            .unwrap_or(false);
        let depth = query_param(full_path, "depth").and_then(|v| v.parse().ok());
        match storage_fs::list(
            documents_dir,
            ListOpts {
                path: Some(rel.clone()),
                recursive,
                depth,
            },
        ) {
            Ok(entries) => write_json(
                &mut stream,
                "200 OK",
                &json!({ "path": rel, "count": entries.len(), "entries": entries }),
            ),
            Err(e) => write_err(&mut stream, &e),
        }
        return;
    }

    if method == "GET" && path == "/v1/fs/tree" {
        let rel = match query_rel(full_path) {
            Ok(r) => r,
            Err(e) => {
                write_err(&mut stream, &e);
                return;
            }
        };
        let depth = query_param(full_path, "depth").and_then(|v| v.parse().ok());
        match storage_fs::tree(documents_dir, &rel, depth) {
            Ok(node) => write_json(&mut stream, "200 OK", &json!(node)),
            Err(e) => write_err(&mut stream, &e),
        }
        return;
    }

    if method == "GET" && path == "/v1/fs/stat" {
        let rel = match query_rel(full_path) {
            Ok(r) => r,
            Err(e) => {
                write_err(&mut stream, &e);
                return;
            }
        };
        match storage_fs::stat(documents_dir, &rel) {
            Ok(entry) => write_json(&mut stream, "200 OK", &json!(entry)),
            Err(e) => write_err(&mut stream, &e),
        }
        return;
    }

    if method == "GET" && path == "/v1/fs/exists" {
        let rel = match query_rel(full_path) {
            Ok(r) => r,
            Err(e) => {
                write_err(&mut stream, &e);
                return;
            }
        };
        match storage_fs::exists(documents_dir, &rel) {
            Ok(result) => write_json(&mut stream, "200 OK", &json!(result)),
            Err(e) => write_err(&mut stream, &e),
        }
        return;
    }

    if method == "GET" && path == "/v1/fs/read" {
        let rel = match query_rel(full_path) {
            Ok(r) => r,
            Err(e) => {
                write_err(&mut stream, &e);
                return;
            }
        };
        match storage_fs::read_file(documents_dir, &rel) {
            Ok(bytes) => write_json(
                &mut stream,
                "200 OK",
                &json!({
                    "path": rel,
                    "sizeBytes": bytes.len(),
                    "dataBase64": STANDARD.encode(&bytes),
                }),
            ),
            Err(e) => write_err(&mut stream, &e),
        }
        return;
    }

    if method == "GET" && path == "/v1/fs/read-text" {
        let rel = match query_rel(full_path) {
            Ok(r) => r,
            Err(e) => {
                write_err(&mut stream, &e);
                return;
            }
        };
        match storage_fs::read_text(documents_dir, &rel, None) {
            Ok(text) => write_json(
                &mut stream,
                "200 OK",
                &json!({ "path": rel, "text": text, "sizeBytes": text.len() }),
            ),
            Err(e) => write_err(&mut stream, &e),
        }
        return;
    }

    if method == "GET" && path == "/v1/fs/read-json" {
        let rel = match query_rel(full_path) {
            Ok(r) => r,
            Err(e) => {
                write_err(&mut stream, &e);
                return;
            }
        };
        match storage_fs::read_json(documents_dir, &rel) {
            Ok(value) => write_json(
                &mut stream,
                "200 OK",
                &json!({ "path": rel, "value": value }),
            ),
            Err(e) => write_err(&mut stream, &e),
        }
        return;
    }

    if method == "GET" && path == "/v1/fs/preview" {
        let rel = match query_rel(full_path) {
            Ok(r) => r,
            Err(e) => {
                write_err(&mut stream, &e);
                return;
            }
        };
        let max_chars = query_param(full_path, "maxChars").and_then(|v| v.parse().ok());
        match storage_fs::preview(documents_dir, &rel, max_chars) {
            Ok(prev) => write_json(&mut stream, "200 OK", &json!(prev)),
            Err(e) => write_err(&mut stream, &e),
        }
        return;
    }

    if method == "GET" && path == "/v1/fs/checksum" {
        let rel = match query_rel(full_path) {
            Ok(r) => r,
            Err(e) => {
                write_err(&mut stream, &e);
                return;
            }
        };
        match storage_fs::checksum_sha256(documents_dir, &rel) {
            Ok(sum) => write_json(&mut stream, "200 OK", &json!(sum)),
            Err(e) => write_err(&mut stream, &e),
        }
        return;
    }

    if method == "GET" && path == "/v1/fs/search" {
        let query = query_param(full_path, "query").unwrap_or_default();
        let under = match optional_query_rel(full_path) {
            Ok(u) => u,
            Err(e) => {
                write_err(&mut stream, &e);
                return;
            }
        };
        let glob = query_param(full_path, "glob");
        let limit = query_param(full_path, "limit").and_then(|v| v.parse().ok());
        match storage_fs::search(
            documents_dir,
            &query,
            under.as_deref(),
            glob.as_deref(),
            limit,
        ) {
            Ok(entries) => write_json(&mut stream, "200 OK", &json!(entries)),
            Err(e) => write_err(&mut stream, &e),
        }
        return;
    }

    if method == "GET" && path == "/v1/fs/recent" {
        let under = match optional_query_rel(full_path) {
            Ok(u) => u,
            Err(e) => {
                write_err(&mut stream, &e);
                return;
            }
        };
        let limit = query_param(full_path, "limit").and_then(|v| v.parse().ok());
        let files_only = query_param(full_path, "filesOnly")
            .map(|v| v == "1" || v.eq_ignore_ascii_case("true"))
            .unwrap_or(true);
        match storage_fs::recent(documents_dir, under.as_deref(), limit, files_only) {
            Ok(entries) => write_json(&mut stream, "200 OK", &json!(entries)),
            Err(e) => write_err(&mut stream, &e),
        }
        return;
    }

    if method == "GET" && path == "/v1/fs/disk-usage" {
        let rel = match query_rel(full_path) {
            Ok(r) => r,
            Err(e) => {
                write_err(&mut stream, &e);
                return;
            }
        };
        match storage_fs::disk_usage(documents_dir, &rel) {
            Ok(usage) => write_json(&mut stream, "200 OK", &json!(usage)),
            Err(e) => write_err(&mut stream, &e),
        }
        return;
    }

    if method == "POST" {
        let payload: Value = serde_json::from_slice(&body_bytes).unwrap_or(json!({}));
        let result = match path {
            "/v1/fs/mkdir" => payload_rel(&payload, "path")
                .and_then(|p| storage_fs::mkdir(documents_dir, p).map(|e| json!(e))),
            "/v1/fs/write-text" => payload_rel(&payload, "path").and_then(|p| {
                let text = payload.get("text").and_then(|v| v.as_str()).unwrap_or("");
                let overwrite = payload
                    .get("overwrite")
                    .and_then(|v| v.as_bool())
                    .unwrap_or(false);
                storage_fs::write_text(documents_dir, p, text, overwrite).map(|e| json!(e))
            }),
            "/v1/fs/write-json" => payload_rel(&payload, "path").and_then(|p| {
                let value = payload.get("value").cloned().unwrap_or(json!({}));
                let overwrite = payload
                    .get("overwrite")
                    .and_then(|v| v.as_bool())
                    .unwrap_or(false);
                let pretty = payload
                    .get("pretty")
                    .and_then(|v| v.as_bool())
                    .unwrap_or(true);
                storage_fs::write_json(documents_dir, p, &value, overwrite, pretty).map(|e| json!(e))
            }),
            "/v1/fs/write" => payload_rel(&payload, "path").and_then(|p| {
                let data = payload
                    .get("dataBase64")
                    .and_then(|v| v.as_str())
                    .unwrap_or("");
                let overwrite = payload
                    .get("overwrite")
                    .and_then(|v| v.as_bool())
                    .unwrap_or(false);
                match STANDARD.decode(strip_data_url_base64(data)) {
                    Ok(bytes) => {
                        storage_fs::write_file(documents_dir, p, &bytes, overwrite).map(|e| json!(e))
                    }
                    Err(e) => Err(format!("InvalidPath: bad base64 ({e})")),
                }
            }),
            "/v1/fs/append-text" => payload_rel(&payload, "path").and_then(|p| {
                let text = payload.get("text").and_then(|v| v.as_str()).unwrap_or("");
                storage_fs::append_text(documents_dir, p, text).map(|e| json!(e))
            }),
            "/v1/fs/append" => payload_rel(&payload, "path").and_then(|p| {
                let data = payload
                    .get("dataBase64")
                    .and_then(|v| v.as_str())
                    .unwrap_or("");
                match STANDARD.decode(strip_data_url_base64(data)) {
                    Ok(bytes) => storage_fs::append_bytes(documents_dir, p, &bytes).map(|e| json!(e)),
                    Err(e) => Err(format!("InvalidPath: bad base64 ({e})")),
                }
            }),
            "/v1/fs/touch" => payload_rel(&payload, "path")
                .and_then(|p| storage_fs::touch(documents_dir, p).map(|e| json!(e))),
            "/v1/fs/delete" => payload_rel(&payload, "path").and_then(|p| {
                let recursive = payload
                    .get("recursive")
                    .and_then(|v| v.as_bool())
                    .unwrap_or(false);
                storage_fs::delete(documents_dir, p, recursive)
                    .map(|_| json!({ "ok": true, "path": p }))
            }),
            "/v1/fs/clear-dir" => payload_rel(&payload, "path")
                .and_then(|p| storage_fs::clear_dir(documents_dir, p).map(|e| json!(e))),
            "/v1/fs/rename" => payload_rel(&payload, "from").and_then(|from| {
                payload_rel(&payload, "to")
                    .and_then(|to| storage_fs::rename(documents_dir, from, to).map(|e| json!(e)))
            }),
            "/v1/fs/move-into" => payload_rel(&payload, "from").and_then(|from| {
                payload_rel(&payload, "dir").and_then(|dir| {
                    storage_fs::move_into(documents_dir, from, dir).map(|e| json!(e))
                })
            }),
            "/v1/fs/copy" => payload_rel(&payload, "from").and_then(|from| {
                payload_rel(&payload, "to").and_then(|to| {
                    let overwrite = payload
                        .get("overwrite")
                        .and_then(|v| v.as_bool())
                        .unwrap_or(false);
                    storage_fs::copy(documents_dir, from, to, overwrite).map(|e| json!(e))
                })
            }),
            "/v1/fs/ensure-defaults" => storage_fs::ensure_defaults(documents_dir)
                .map(|created| json!({ "created": created })),
            _ => Err(format!("NotFound: unknown route {path}")),
        };
        match result {
            Ok(v) => write_json(&mut stream, "200 OK", &v),
            Err(e) => write_err(&mut stream, &e),
        }
        return;
    }

    write_err(&mut stream, &format!("NotFound: {method} {path}"));
}

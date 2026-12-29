use std::io::{Read, Write};
use std::net::TcpStream;
use std::sync::Mutex;
use std::time::Instant;

use crate::html::capture_page;
use crate::traits::{client_key, CaptureInbox, CaptureRateLimit, CaptureTokenAuth};
use crate::types::CaptureImage;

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
                    let content_length = match http_content_length(&headers, 16_777_216) {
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
                if buf.len() > 65_536 {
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

fn http_content_length(headers: &str, max_body: usize) -> Result<usize, &'static str> {
    let mut found: Option<usize> = None;
    for line in headers.lines() {
        let lower = line.to_ascii_lowercase();
        if lower.starts_with("transfer-encoding:") {
            return Err("transfer-encoding is not allowed");
        }
        if let Some(rest) = lower.strip_prefix("content-length:") {
            let value = rest
                .trim()
                .parse::<usize>()
                .map_err(|_| "invalid content-length")?;
            if found.is_some() {
                return Err("duplicate content-length");
            }
            found = Some(value);
        }
    }
    let len = found.unwrap_or(0);
    if len > max_body {
        return Err("body too large");
    }
    Ok(len)
}

fn constant_time_eq(a: &[u8], b: &[u8]) -> bool {
    let mut diff = a.len() ^ b.len();
    let max = a.len().max(b.len());
    for i in 0..max {
        let x = a.get(i).copied().unwrap_or(0);
        let y = b.get(i).copied().unwrap_or(0);
        diff |= (x ^ y) as usize;
    }
    diff == 0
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

fn write_response(stream: &mut TcpStream, status: &str, content_type: &str, body: &[u8]) {
    let header = format!(
        "HTTP/1.1 {status}\r\nContent-Type: {content_type}\r\nContent-Length: {}\r\nConnection: close\r\nCache-Control: no-store\r\nX-Content-Type-Options: nosniff\r\n\r\n",
        body.len()
    );
    let _ = stream.write_all(header.as_bytes());
    let _ = stream.write_all(body);
    let _ = stream.flush();
}

/// Capture auth: Bearer / X-Scribe-Capture-Token only (query `?token=` is never read).
pub fn presented_capture_token(headers: &str) -> Option<String> {
    for line in headers.lines() {
        let lower = line.to_ascii_lowercase();
        if lower.starts_with("authorization:") {
            let original = line.split_once(':').map(|(_, v)| v.trim()).unwrap_or("");
            if original.len() >= 7 && original[..7].eq_ignore_ascii_case("bearer ") {
                return Some(original[7..].trim().to_string());
            }
        }
        if lower.starts_with("x-scribe-capture-token:") {
            return Some(line.split_once(':').map(|(_, v)| v.trim().to_string()).unwrap_or_default());
        }
    }
    None
}

/// Equality check for unit tests; production validates via the token session.
#[cfg(test)]
pub(crate) fn token_ok(headers: &str, path: &str, expected: &str) -> bool {
    let _ = path;
    presented_capture_token(headers).as_deref() == Some(expected)
}

#[derive(serde::Deserialize)]
struct CaptureBody {
    #[serde(default)]
    title: String,
    #[serde(default)]
    body: String,
    #[serde(default)]
    text: String,
    #[serde(default, rename = "imageBase64")]
    image_base64: String,
    #[serde(default, rename = "imageMime")]
    image_mime: String,
}

fn decode_capture_image(raw: &str, mime: &str) -> Result<Option<CaptureImage>, String> {
    let trimmed = raw.trim();
    if trimmed.is_empty() {
        return Ok(None);
    }
    let payload = trimmed
        .split_once(',')
        .map(|(_, data)| data)
        .unwrap_or(trimmed);
    let bytes = base64::Engine::decode(&base64::engine::general_purpose::STANDARD, payload)
        .map_err(|error| format!("invalid image: {error}"))?;
    if bytes.is_empty() {
        return Err("empty image".into());
    }
    if bytes.len() > 12 * 1024 * 1024 {
        return Err("image too large".into());
    }
    Ok(Some(CaptureImage {
        bytes,
        mime: if mime.trim().is_empty() {
            "image/jpeg".into()
        } else {
            mime.trim().to_string()
        },
    }))
}

fn mint_form_nonce() -> String {
    uuid::Uuid::new_v4().to_string().replace('-', "")
}

/// Consume a one-time form nonce. Returns false if missing/mismatched.
fn consume_form_nonce(store: &Mutex<Option<String>>, presented: &str) -> bool {
    let Ok(mut guard) = store.lock() else {
        return false;
    };
    match guard.take() {
        Some(expected) if !presented.is_empty() && constant_time_eq(expected.as_bytes(), presented.as_bytes()) => true,
        Some(expected) => {
            *guard = Some(expected);
            false
        }
        None => false,
    }
}

pub fn handle_connection(
    mut stream: TcpStream,
    peer: Option<std::net::SocketAddr>,
    inbox: &dyn CaptureInbox,
    session: &dyn CaptureTokenAuth,
    limiter: &dyn CaptureRateLimit,
    form_nonce: &Mutex<Option<String>>,
    last_activity: &Mutex<Instant>,
) {
    let Some((first_line, headers, body_bytes)) = read_http_request(&mut stream) else {
        write_response(&mut stream, "400 Bad Request", "text/plain", b"bad request");
        return;
    };

    let mut parts = first_line.split_whitespace();
    let method = parts.next().unwrap_or("");
    let path = parts.next().unwrap_or("/");

    if method == "OPTIONS" {
        write_response(&mut stream, "204 No Content", "text/plain", b"");
        return;
    }

    let key = client_key(peer);
    if !limiter.check(&key) {
        write_response(
            &mut stream,
            "429 Too Many Requests",
            "application/json",
            br#"{"error":"rate limit exceeded"}"#,
        );
        return;
    }

    // Public form shell — session token is in the URL hash; POST needs Bearer + one-time nonce.
    if method == "GET" && (path == "/" || path.starts_with("/?")) {
        if let Ok(mut last) = last_activity.lock() {
            *last = Instant::now();
        }
        let nonce = mint_form_nonce();
        if let Ok(mut guard) = form_nonce.lock() {
            *guard = Some(nonce.clone());
        }
        let page = capture_page("", &nonce);
        write_response(&mut stream, "200 OK", "text/html; charset=utf-8", page.as_bytes());
        return;
    }

    if method == "GET" && path.starts_with("/health") {
        write_response(&mut stream, "200 OK", "application/json", br#"{"ok":true}"#);
        return;
    }

    if method == "POST" && path.starts_with("/api/capture") {
        let auth_ok = presented_capture_token(&headers)
            .as_deref()
            .map(|t| session.is_valid(t))
            .unwrap_or(false);
        if !auth_ok {
            write_response(
                &mut stream,
                "401 Unauthorized",
                "application/json",
                br#"{"error":"invalid or expired token"}"#,
            );
            return;
        }

        let presented_nonce = headers.lines().find_map(|line| {
            let lower = line.to_ascii_lowercase();
            lower
                .strip_prefix("x-scribe-capture-nonce:")
                .map(|t| t.trim().to_string())
        });
        let nonce_ok = presented_nonce
            .as_deref()
            .map(|n| consume_form_nonce(form_nonce, n))
            .unwrap_or(false);
        if !nonce_ok {
            let fresh = mint_form_nonce();
            if let Ok(mut guard) = form_nonce.lock() {
                *guard = Some(fresh.clone());
            }
            let payload = serde_json::json!({
                "error": "invalid or reused form nonce",
                "nonce": fresh,
            });
            write_response(
                &mut stream,
                "403 Forbidden",
                "application/json",
                payload.to_string().as_bytes(),
            );
            return;
        }

        let parsed: CaptureBody = if body_bytes.is_empty() {
            CaptureBody {
                title: String::new(),
                body: String::new(),
                text: String::new(),
                image_base64: String::new(),
                image_mime: String::new(),
            }
        } else if let Ok(json) = serde_json::from_slice(&body_bytes) {
            json
        } else {
            let raw = String::from_utf8_lossy(&body_bytes);
            let mut title = String::new();
            let mut body = String::new();
            for pair in raw.split('&') {
                let mut kv = pair.splitn(2, '=');
                let k = kv.next().unwrap_or("");
                let v = urlencoding_decode(kv.next().unwrap_or(""));
                if k == "title" {
                    title = v;
                } else if k == "body" || k == "text" {
                    body = v;
                }
            }
            CaptureBody {
                title,
                body,
                text: String::new(),
                image_base64: String::new(),
                image_mime: String::new(),
            }
        };

        let text = if !parsed.body.trim().is_empty() {
            parsed.body
        } else {
            parsed.text
        };
        let next_nonce = mint_form_nonce();
        if let Ok(mut guard) = form_nonce.lock() {
            *guard = Some(next_nonce.clone());
        }
        let image = match decode_capture_image(&parsed.image_base64, &parsed.image_mime) {
            Ok(image) => image,
            Err(error) => {
                let payload = serde_json::json!({
                    "error": error,
                    "nonce": next_nonce,
                });
                write_response(
                    &mut stream,
                    "400 Bad Request",
                    "application/json",
                    payload.to_string().as_bytes(),
                );
                return;
            }
        };
        if text.trim().is_empty() && image.is_none() {
            let payload = serde_json::json!({
                "error": "body is required",
                "nonce": next_nonce,
            });
            write_response(
                &mut stream,
                "400 Bad Request",
                "application/json",
                payload.to_string().as_bytes(),
            );
            return;
        }

        match inbox.create_capture(&parsed.title, &text, image.as_ref()) {
            Ok(created) => {
                if let Ok(mut last) = last_activity.lock() {
                    *last = Instant::now();
                }
                let payload = serde_json::json!({
                    "ok": true,
                    "documentId": created.document_id,
                    "title": created.title,
                    "nonce": next_nonce,
                });
                write_response(
                    &mut stream,
                    "200 OK",
                    "application/json",
                    payload.to_string().as_bytes(),
                );
            }
            Err(error) => {
                let payload = serde_json::json!({ "error": error, "nonce": next_nonce });
                write_response(
                    &mut stream,
                    "500 Internal Server Error",
                    "application/json",
                    payload.to_string().as_bytes(),
                );
            }
        }
        return;
    }

    write_response(&mut stream, "404 Not Found", "text/plain", b"not found");
}

#[cfg(test)]
mod tests {
    use super::token_ok;

    #[test]
    fn accepts_bearer_header() {
        let headers = "Host: 127.0.0.1\r\nAuthorization: Bearer secret\r\n\r\n";
        assert!(token_ok(headers, "/api/capture", "secret"));
    }

    #[test]
    fn accepts_custom_capture_header() {
        let headers = "X-Scribe-Capture-Token: secret\r\n";
        assert!(token_ok(headers, "/api/capture", "secret"));
    }

    #[test]
    fn rejects_query_token() {
        assert!(!token_ok(
            "Host: x\r\n\r\n",
            "/api/capture?token=secret",
            "secret"
        ));
    }

    #[test]
    fn rejects_wrong_bearer() {
        let headers = "Authorization: Bearer nope\r\n";
        assert!(!token_ok(headers, "/api/capture", "secret"));
    }
}

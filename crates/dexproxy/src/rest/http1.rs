//! The HTTP/1.1 the client speaks to the proxy: reading its requests and
//! writing the answers.

use crate::intercept::{RestRequest, RestResponse};
use dexcore::{DexError, DexResult};
use http::{HeaderMap, HeaderName, HeaderValue};
use std::str::FromStr;
use tokio::io::{AsyncRead, AsyncReadExt, AsyncWrite, AsyncWriteExt};

const MAX_HTTP_HEAD_BYTES: usize = 64 * 1024;
const MAX_HTTP_BODY_BYTES: usize = 32 * 1024 * 1024;

pub(super) async fn read_http_request<S: AsyncRead + Unpin>(
    stream: &mut S,
    buf: &mut Vec<u8>,
    default_host: &str,
) -> DexResult<Option<(RestRequest, bool)>> {
    let header_end = loop {
        if let Some(pos) = find_double_crlf(buf) {
            break pos;
        }
        if buf.len() >= MAX_HTTP_HEAD_BYTES {
            return Err(DexError::proxy("HTTP request header exceeds maximum size"));
        }
        let mut tmp = [0u8; 2048];
        let n = stream.read(&mut tmp).await.map_err(DexError::Io)?;
        if n == 0 {
            if buf.is_empty() {
                return Ok(None);
            }
            return Err(DexError::proxy("Unexpected EOF while reading HTTP headers"));
        }
        buf.extend_from_slice(&tmp[..n]);
    };

    let head_bytes = buf[..header_end].to_vec();
    buf.drain(..header_end + 4);

    let head_str = std::str::from_utf8(&head_bytes)
        .map_err(|e| DexError::proxy(format!("Invalid UTF-8 in HTTP headers: {e}")))?;
    let mut lines = head_str.split("\r\n");

    let request_line = lines
        .next()
        .ok_or_else(|| DexError::proxy("Missing HTTP request line"))?;
    let mut parts = request_line.split_whitespace();
    let method = parts
        .next()
        .ok_or_else(|| DexError::proxy("Missing HTTP method"))?
        .to_string();
    let raw_target = parts
        .next()
        .ok_or_else(|| DexError::proxy("Missing HTTP request target"))?;
    let version = parts.next().unwrap_or("HTTP/1.1");

    let mut headers = HeaderMap::new();
    let mut host = default_host.to_string();
    let mut content_length: Option<usize> = None;
    let mut is_chunked = false;
    let mut connection_header: Option<String> = None;

    for line in lines {
        if line.is_empty() {
            continue;
        }
        let Some((name_raw, val_raw)) = line.split_once(':') else {
            return Err(DexError::proxy("Malformed HTTP header line"));
        };
        let name_str = name_raw.trim();
        let val_str = val_raw.trim();
        let header_name = HeaderName::from_str(name_str)
            .map_err(|e| DexError::proxy(format!("Invalid HTTP header name '{name_str}': {e}")))?;
        let header_val = HeaderValue::from_str(val_str)
            .map_err(|e| DexError::proxy(format!("Invalid HTTP header value: {e}")))?;

        let lower = name_str.to_ascii_lowercase();
        if lower == "host" {
            host = val_str.to_string();
        } else if lower == "content-length" {
            content_length = val_str.parse::<usize>().ok();
        } else if lower == "transfer-encoding" && val_str.to_ascii_lowercase().contains("chunked") {
            is_chunked = true;
        } else if lower == "connection" {
            connection_header = Some(val_str.to_ascii_lowercase());
        }

        headers.append(header_name, header_val);
    }

    let body = if is_chunked {
        read_chunked_body(stream, buf).await?
    } else if let Some(len) = content_length {
        read_exact_body(stream, buf, len).await?
    } else {
        Vec::new()
    };

    let uri = normalize_request_target(raw_target);
    let close_after = match connection_header.as_deref() {
        Some(v) if v.contains("close") => true,
        Some(v) if v.contains("keep-alive") => false,
        _ => version == "HTTP/1.0",
    };

    Ok(Some((
        RestRequest {
            method,
            uri,
            host,
            headers,
            body,
        },
        close_after,
    )))
}

async fn read_exact_body<S: AsyncRead + Unpin>(
    stream: &mut S,
    buf: &mut Vec<u8>,
    len: usize,
) -> DexResult<Vec<u8>> {
    if len > MAX_HTTP_BODY_BYTES {
        return Err(DexError::proxy("HTTP request body exceeds maximum size"));
    }
    while buf.len() < len {
        let mut tmp = [0u8; 4096];
        let n = stream.read(&mut tmp).await.map_err(DexError::Io)?;
        if n == 0 {
            return Err(DexError::proxy("Unexpected EOF while reading HTTP body"));
        }
        buf.extend_from_slice(&tmp[..n]);
    }
    let body = buf[..len].to_vec();
    buf.drain(..len);
    Ok(body)
}

async fn read_chunked_body<S: AsyncRead + Unpin>(
    stream: &mut S,
    buf: &mut Vec<u8>,
) -> DexResult<Vec<u8>> {
    let mut body = Vec::new();
    loop {
        let line_end = loop {
            if let Some(pos) = find_crlf(buf) {
                break pos;
            }
            let mut tmp = [0u8; 2048];
            let n = stream.read(&mut tmp).await.map_err(DexError::Io)?;
            if n == 0 {
                return Err(DexError::proxy("Unexpected EOF in chunked body"));
            }
            buf.extend_from_slice(&tmp[..n]);
        };

        let size_line = std::str::from_utf8(&buf[..line_end])
            .map_err(|e| DexError::proxy(format!("Invalid chunk size line: {e}")))?
            .split(';')
            .next()
            .unwrap_or("")
            .trim();
        let chunk_size = usize::from_str_radix(size_line, 16)
            .map_err(|e| DexError::proxy(format!("Invalid chunk size '{size_line}': {e}")))?;
        buf.drain(..line_end + 2);

        if chunk_size == 0 {
            // Drain trailer headers up to empty CRLF line
            loop {
                if buf.starts_with(b"\r\n") {
                    buf.drain(..2);
                    break;
                }
                if let Some(pos) = find_double_crlf(buf) {
                    buf.drain(..pos + 4);
                    break;
                }
                let mut tmp = [0u8; 1024];
                let n = stream.read(&mut tmp).await.map_err(DexError::Io)?;
                if n == 0 {
                    break;
                }
                buf.extend_from_slice(&tmp[..n]);
            }
            return Ok(body);
        }

        if body.len().saturating_add(chunk_size) > MAX_HTTP_BODY_BYTES {
            return Err(DexError::proxy("Chunked HTTP body exceeds maximum size"));
        }

        let chunk = read_exact_body(stream, buf, chunk_size).await?;
        body.extend_from_slice(&chunk);

        // Consume trailing CRLF after chunk data
        let _ = read_exact_body(stream, buf, 2).await?;
    }
}

pub(super) async fn write_http_response<S: AsyncWrite + Unpin>(
    stream: &mut S,
    resp: &RestResponse,
    close_after: bool,
) -> DexResult<()> {
    let mut head = format!(
        "HTTP/1.1 {} {}\r\nContent-Length: {}\r\nConnection: {}\r\n",
        resp.status,
        resp.reason,
        resp.body.len(),
        if close_after { "close" } else { "keep-alive" }
    );

    for (name, value) in &resp.headers {
        let lower = name.as_str().to_ascii_lowercase();
        if is_hop_by_hop_or_framing(&lower) || lower == "content-encoding" {
            continue;
        }
        if let Ok(val_str) = value.to_str() {
            head.push_str(&format!("{}: {}\r\n", name.as_str(), val_str));
        }
    }
    head.push_str("\r\n");

    stream
        .write_all(head.as_bytes())
        .await
        .map_err(DexError::Io)?;
    if !resp.body.is_empty() {
        stream.write_all(&resp.body).await.map_err(DexError::Io)?;
    }
    stream.flush().await.map_err(DexError::Io)?;
    Ok(())
}

fn find_double_crlf(buf: &[u8]) -> Option<usize> {
    buf.windows(4).position(|w| w == b"\r\n\r\n")
}

fn find_crlf(buf: &[u8]) -> Option<usize> {
    buf.windows(2).position(|w| w == b"\r\n")
}

fn normalize_request_target(target: &str) -> String {
    if target.starts_with('/') {
        return target.to_string();
    }
    if let Ok(parsed) = url::Url::parse(target) {
        let mut path = parsed.path().to_string();
        if let Some(q) = parsed.query() {
            path.push('?');
            path.push_str(q);
        }
        return path;
    }
    format!("/{target}")
}

pub(super) fn is_hop_by_hop_or_framing(lower_name: &str) -> bool {
    matches!(
        lower_name,
        "connection"
            | "keep-alive"
            | "proxy-authenticate"
            | "proxy-authorization"
            | "proxy-connection"
            | "te"
            | "trailer"
            | "transfer-encoding"
            | "upgrade"
            | "content-length"
    )
}

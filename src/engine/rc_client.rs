//! Loopback-only HTTP/1.1 client for `engine rc` (127.0.0.1 only, 3s timeout, 1 MiB response cap).

use serde::Deserialize;
use std::net::{Ipv4Addr, SocketAddr};
use std::time::Duration;
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::TcpStream;

const RC_TIMEOUT: Duration = Duration::from_secs(3);
const MAX_RC_BODY_BYTES: usize = 1_048_576;

/// Live VFS and core transfer telemetry returned by loopback `engine rc`.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct VfsTelemetry {
    pub uploads_in_progress: u64,
    pub uploads_queued: u64,
    pub bytes_in_cache: u64,
    pub active_transfers: u64,
    pub speed_bytes_per_sec: f64,
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
struct RcVfsStatsResp {
    #[serde(default)]
    disk_cache: Option<RcDiskCache>,
    #[serde(default)]
    in_use: Option<u64>,
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
struct RcDiskCache {
    #[serde(default)]
    bytes_used: u64,
    #[serde(default)]
    uploads_in_progress: u64,
    #[serde(default)]
    uploads_queued: u64,
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
struct RcCoreStatsResp {
    #[serde(default)]
    speed: f64,
    #[serde(default)]
    transferring: Vec<serde_json::Value>,
}

/// Minimal RFC-4648 Base64 encoder for HTTP Basic auth headers.
pub fn base64_encode(input: &[u8]) -> String {
    const TABLE: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
    let mut out = String::with_capacity(input.len().div_ceil(3) * 4);
    for chunk in input.chunks(3) {
        let b0 = chunk[0] as u32;
        let b1 = chunk.get(1).copied().unwrap_or(0) as u32;
        let b2 = chunk.get(2).copied().unwrap_or(0) as u32;
        let triple = (b0 << 16) | (b1 << 8) | b2;
        out.push(TABLE[((triple >> 18) & 0x3F) as usize] as char);
        out.push(TABLE[((triple >> 12) & 0x3F) as usize] as char);
        if chunk.len() > 1 {
            out.push(TABLE[((triple >> 6) & 0x3F) as usize] as char);
        } else {
            out.push('=');
        }
        if chunk.len() > 2 {
            out.push(TABLE[(triple & 0x3F) as usize] as char);
        } else {
            out.push('=');
        }
    }
    out
}

/// Sends a POST request strictly to `127.0.0.1:<port>/<endpoint>` with Basic authentication.
pub async fn rc_post(
    port: u16,
    user: &str,
    pass: &str,
    endpoint: &str,
    json_body: &serde_json::Value,
) -> Result<serde_json::Value, String> {
    if port == 0 {
        return Err("RC port is not initialized.".to_string());
    }
    let clean_path = endpoint.trim_start_matches('/');
    if clean_path.is_empty() || clean_path.contains(['\r', '\n', ' ']) {
        return Err("Invalid RC endpoint.".to_string());
    }
    let body_str =
        serde_json::to_string(json_body).map_err(|e| format!("Failed to serialize RC body: {e}"))?;
    let auth_token = base64_encode(format!("{user}:{pass}").as_bytes());
    let req = format!(
        "POST /{clean_path} HTTP/1.1\r\n\
         Host: 127.0.0.1:{port}\r\n\
         Authorization: Basic {auth_token}\r\n\
         Content-Type: application/json\r\n\
         Content-Length: {}\r\n\
         Connection: close\r\n\r\n{}",
        body_str.len(),
        body_str
    );

    let addr = SocketAddr::from((Ipv4Addr::LOCALHOST, port));
    let mut stream = tokio::time::timeout(RC_TIMEOUT, TcpStream::connect(addr))
        .await
        .map_err(|_| "Loopback RC connection timed out.".to_string())?
        .map_err(|e| format!("Loopback RC connection failed: {e}"))?;

    tokio::time::timeout(RC_TIMEOUT, stream.write_all(req.as_bytes()))
        .await
        .map_err(|_| "Loopback RC write timed out.".to_string())?
        .map_err(|e| format!("Loopback RC write failed: {e}"))?;

    let mut raw = Vec::new();
    let mut buf = [0u8; 4096];
    let read_res = tokio::time::timeout(RC_TIMEOUT, async {
        loop {
            let n = stream.read(&mut buf).await?;
            if n == 0 {
                break;
            }
            if raw.len() + n > MAX_RC_BODY_BYTES {
                return Err(std::io::Error::new(
                    std::io::ErrorKind::InvalidData,
                    "RC response exceeded 1 MiB safety limit",
                ));
            }
            raw.extend_from_slice(&buf[..n]);
        }
        Ok::<(), std::io::Error>(())
    })
    .await
    .map_err(|_| "Loopback RC read timed out.".to_string())?;
    read_res.map_err(|e| format!("Loopback RC read failed: {e}"))?;

    parse_http_json_response(&raw)
}

fn parse_http_json_response(raw: &[u8]) -> Result<serde_json::Value, String> {
    let header_end = raw
        .windows(4)
        .position(|w| w == b"\r\n\r\n")
        .ok_or_else(|| "Malformed HTTP response from engine rc.".to_string())?;
    let header_text = String::from_utf8_lossy(&raw[..header_end]);
    let mut lines = header_text.lines();
    let status_line = lines.next().unwrap_or("");
    let status_code: u16 = status_line
        .split_whitespace()
        .nth(1)
        .and_then(|s| s.parse().ok())
        .ok_or_else(|| "Invalid HTTP status line from engine rc.".to_string())?;

    let is_chunked = lines.any(|l| {
        l.to_ascii_lowercase().starts_with("transfer-encoding:")
            && l.to_ascii_lowercase().contains("chunked")
    });

    let body_raw = &raw[header_end + 4..];
    let decoded_body: Vec<u8> = if is_chunked {
        decode_chunked_body(body_raw)?
    } else {
        body_raw.to_vec()
    };

    if !(200..300).contains(&status_code) {
        let preview = String::from_utf8_lossy(&decoded_body);
        return Err(format!("engine rc HTTP {status_code}: {}", preview.trim()));
    }

    if decoded_body.is_empty() {
        return Ok(serde_json::Value::Object(Default::default()));
    }
    serde_json::from_slice(&decoded_body)
        .map_err(|e| format!("Failed to parse engine rc JSON: {e}"))
}

fn decode_chunked_body(mut data: &[u8]) -> Result<Vec<u8>, String> {
    let mut out = Vec::new();
    while let Some(crlf) = data.windows(2).position(|w| w == b"\r\n") {
        let len_line = std::str::from_utf8(&data[..crlf])
            .map_err(|_| "Invalid chunk header".to_string())?
            .split(';')
            .next()
            .unwrap_or("")
            .trim();
        let chunk_len = usize::from_str_radix(len_line, 16)
            .map_err(|_| "Invalid chunk hex length".to_string())?;
        data = &data[crlf + 2..];
        if chunk_len == 0 {
            break;
        }
        if data.len() < chunk_len {
            return Err("Truncated HTTP chunked body".to_string());
        }
        out.extend_from_slice(&data[..chunk_len]);
        data = &data[chunk_len..];
        if data.starts_with(b"\r\n") {
            data = &data[2..];
        }
    }
    Ok(out)
}

/// Fetches combined VFS cache & active transfer telemetry from a running `engine mount --rc`.
pub async fn fetch_vfs_stats(port: u16, user: &str, pass: &str) -> Result<VfsTelemetry, String> {
    let empty = serde_json::json!({});
    let vfs_val = rc_post(port, user, pass, "vfs/stats", &empty).await?;
    let core_val = rc_post(port, user, pass, "core/stats", &empty).await?;

    let vfs: RcVfsStatsResp =
        serde_json::from_value(vfs_val).map_err(|e| format!("Invalid vfs/stats JSON: {e}"))?;
    let core: RcCoreStatsResp =
        serde_json::from_value(core_val).map_err(|e| format!("Invalid core/stats JSON: {e}"))?;

    let (bytes_in_cache, uploads_in_progress, uploads_queued) = match vfs.disk_cache {
        Some(dc) => (dc.bytes_used, dc.uploads_in_progress, dc.uploads_queued),
        None => (0, vfs.in_use.unwrap_or(0), 0),
    };

    Ok(VfsTelemetry {
        uploads_in_progress,
        uploads_queued,
        bytes_in_cache,
        active_transfers: core.transferring.len() as u64,
        speed_bytes_per_sec: core.speed,
    })
}

/// Triggers an immediate remote directory cache refresh for a mounted cloud drive.
pub async fn vfs_refresh(port: u16, user: &str, pass: &str) -> Result<(), String> {
    let _ = rc_post(
        port,
        user,
        pass,
        "vfs/refresh",
        &serde_json::json!({ "recursive": "true" }),
    )
    .await?;
    Ok(())
}

/// Requests `engine` to flush pending VFS state and exit cleanly.
pub async fn graceful_quit(port: u16, user: &str, pass: &str) -> Result<(), String> {
    let _ = rc_post(port, user, pass, "core/quit", &serde_json::json!({})).await?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use tokio::io::{AsyncReadExt, AsyncWriteExt};
    use tokio::net::TcpListener;

    #[test]
    fn encodes_base64_correctly() {
        assert_eq!(base64_encode(b"user:pass"), "dXNlcjpwYXNz");
        assert_eq!(base64_encode(b""), "");
    }

    #[tokio::test]
    async fn queries_loopback_rc_and_parses_telemetry() {
        let listener = TcpListener::bind("127.0.0.1:0").await.expect("bind");
        let port = listener.local_addr().expect("addr").port();

        let server = tokio::spawn(async move {
            for _ in 0..2 {
                let (mut sock, _) = listener.accept().await.expect("accept");
                let mut req_buf = vec![0u8; 2048];
                let n = sock.read(&mut req_buf).await.expect("read");
                let req_str = String::from_utf8_lossy(&req_buf[..n]);
                assert!(req_str.contains("Authorization: Basic dXNlcjpwYXNz"));
                let body = if req_str.contains("/vfs/stats") {
                    r#"{"diskCache":{"bytesUsed":4096,"uploadsInProgress":2,"uploadsQueued":3}}"#
                } else {
                    r#"{"speed":512.5,"transferring":[{"name":"a.pdf"}]}"#
                };
                let resp = format!(
                    "HTTP/1.1 200 OK\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{}",
                    body.len(),
                    body
                );
                sock.write_all(resp.as_bytes()).await.expect("write");
            }
        });

        let stats = fetch_vfs_stats(port, "user", "pass").await.expect("stats");
        assert_eq!(stats.bytes_in_cache, 4096);
        assert_eq!(stats.uploads_in_progress, 2);
        assert_eq!(stats.uploads_queued, 3);
        assert_eq!(stats.active_transfers, 1);
        assert!((stats.speed_bytes_per_sec - 512.5).abs() < f64::EPSILON);

        server.await.expect("server done");
    }
}

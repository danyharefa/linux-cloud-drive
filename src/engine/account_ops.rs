//! High-level engine account lifecycle, quota inspection, OAuth & credential setup, and file transfer ops.

use crate::accounts::GoogleOAuthConfig;
use crate::platform;
use crate::engine::rc_client;
use crate::security;
use iced::futures::SinkExt;
use serde::Deserialize;
use std::net::{Ipv4Addr, TcpListener};
use std::path::{Path, PathBuf};
use std::process::Stdio;
use std::time::Duration;
use tokio::io::{AsyncBufReadExt, BufReader};
use tokio::process::Command;
use tokio::sync::watch;
use uuid::Uuid;

const SHORT_CMD_TIMEOUT: Duration = Duration::from_secs(12);
const OAUTH_TIMEOUT: Duration = Duration::from_secs(900);

/// Cloud quota returned by `engine about <remote>: --json`.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct QuotaInfo {
    pub supported: bool,
    pub total_bytes: Option<u64>,
    pub used_bytes: Option<u64>,
    pub free_bytes: Option<u64>,
}

impl QuotaInfo {
    pub fn unavailable() -> Self {
        Self::default()
    }
}

#[derive(Debug, Deserialize)]
struct EngineAboutJson {
    total: Option<u64>,
    used: Option<u64>,
    free: Option<u64>,
}

/// Progress events emitted during an interactive OAuth `engine config create` flow.
#[derive(Debug, Clone)]
pub enum OAuthEvent {
    AuthUrl(String),
    Log(String),
    Succeeded { remote_name: String },
    Failed(String),
    Cancelled,
}

/// Resolves the `engine` binary from optional user setting or `$PATH`.
pub fn resolve_engine_binary(custom_path: Option<&str>) -> Result<PathBuf, String> {
    if let Some(raw) = custom_path.map(str::trim).filter(|s| !s.is_empty()) {
        if raw.contains('\0') {
            return Err("Custom engine path contains invalid null character.".to_string());
        }
        let p = Path::new(raw);
        let meta = std::fs::metadata(p)
            .map_err(|e| format!("Custom engine binary '{raw}' not accessible: {e}"))?;
        if !meta.is_file() {
            return Err(format!("Custom engine path '{raw}' is not a file."));
        }
        return Ok(p.to_path_buf());
    }
    which::which(crate::engine::binary::ENGINE_BIN)
        .map_err(|_| "Engine is not installed or could not be found in PATH.".to_string())
}

/// Fetches the first version line from `engine version`.
pub async fn fetch_engine_version(bin: PathBuf) -> Result<String, String> {
    let mut cmd = Command::new(bin);
    cmd.arg("version")
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .kill_on_drop(true);
    platform::configure_child_process(&mut cmd);

    let output = tokio::time::timeout(SHORT_CMD_TIMEOUT, cmd.output())
        .await
        .map_err(|_| "Timed out querying engine version.".to_string())?
        .map_err(|e| format!("Failed to run engine version: {e}"))?;

    if !output.status.success() {
        return Err(String::from_utf8_lossy(&output.stderr).trim().to_string());
    }
    let first = String::from_utf8_lossy(&output.stdout)
        .lines()
        .next()
        .unwrap_or(crate::engine::binary::ENGINE_BIN)
        .trim()
        .to_string();
    Ok(first)
}

/// Parses `engine listremotes --long` output into `(remote_name, backend_type)` pairs.
pub fn parse_listremotes_long(stdout: &str) -> Vec<(String, String)> {
    stdout
        .lines()
        .filter_map(|line| {
            let trimmed = line.trim();
            if trimmed.is_empty() {
                return None;
            }
            let (name_part, type_part) = trimmed.split_once(':')?;
            let remote_name = name_part.trim().to_string();
            let backend_type = type_part.trim().to_string();
            if remote_name.is_empty() || backend_type.is_empty() {
                None
            } else {
                Some((remote_name, backend_type))
            }
        })
        .collect()
}

/// Lists all configured engine remotes along with their backend type.
pub async fn list_remotes_with_types(bin: PathBuf) -> Result<Vec<(String, String)>, String> {
    let mut cmd = Command::new(bin);
    cmd.args(["listremotes", "--long"])
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .kill_on_drop(true);
    platform::configure_child_process(&mut cmd);

    let output = tokio::time::timeout(SHORT_CMD_TIMEOUT, cmd.output())
        .await
        .map_err(|_| "Timed out listing engine remotes.".to_string())?
        .map_err(|e| format!("Failed to run engine listremotes: {e}"))?;

    if !output.status.success() {
        return Err(String::from_utf8_lossy(&output.stderr).trim().to_string());
    }
    Ok(parse_listremotes_long(&String::from_utf8_lossy(&output.stdout)))
}

/// Queries storage quota for a remote (`engine about <remote>: --json`).
pub async fn fetch_quota(bin: PathBuf, remote_name: String) -> Result<QuotaInfo, String> {
    security::validate_remote_name(&remote_name)?;
    let target = format!("{remote_name}:");
    let mut cmd = Command::new(bin);
    cmd.args(["about", "--json", "--", &target])
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .kill_on_drop(true);
    platform::configure_child_process(&mut cmd);

    let output = tokio::time::timeout(SHORT_CMD_TIMEOUT, cmd.output())
        .await
        .map_err(|_| "Timed out fetching cloud quota.".to_string())?
        .map_err(|e| format!("Failed to fetch cloud quota: {e}"))?;

    if !output.status.success() {
        let stderr = String::from_utf8_lossy(&output.stderr);
        let lower = stderr.to_ascii_lowercase();
        if lower.contains("doesn't support about") || lower.contains("not implemented") {
            return Ok(QuotaInfo::unavailable());
        }
        return Err(concise_engine_error(&stderr));
    }

    let parsed: EngineAboutJson = serde_json::from_slice(&output.stdout)
        .map_err(|e| format!("Invalid engine about JSON: {e}"))?;
    Ok(QuotaInfo {
        supported: parsed.total.is_some() || parsed.free.is_some() || parsed.used.is_some(),
        total_bytes: parsed.total,
        used_bytes: parsed.used,
        free_bytes: parsed.free,
    })
}

/// Creates a WebDAV (or TeraBox WebDAV Bridge) remote via ephemeral loopback `engine rcd`
/// so credentials are never placed into CLI argv.
pub async fn create_webdav_account(
    bin: PathBuf,
    remote_name: String,
    url: String,
    user: String,
    password: String,
) -> Result<(), String> {
    security::validate_remote_name(&remote_name)?;
    security::validate_http_url(&url)?;
    let trimmed_user = user.trim();
    if trimmed_user.is_empty() {
        return Err("WebDAV username cannot be empty.".to_string());
    }
    if password.is_empty() {
        return Err("WebDAV password cannot be empty.".to_string());
    }

    let payload = serde_json::json!({
        "name": remote_name.trim(),
        "type": "webdav",
        "parameters": {
            "url": url.trim(),
            "vendor": "other",
            "user": trimmed_user,
            "pass": password,
        },
        "opt": {
            "obscure": true
        }
    });
    create_remote_via_ephemeral_rcd(bin, payload).await
}

/// Creates an S3-compatible remote via ephemeral loopback `engine rcd` so keys never appear in argv.
pub async fn create_s3_account(
    bin: PathBuf,
    remote_name: String,
    provider: String,
    endpoint: String,
    access_key_id: String,
    secret_access_key: String,
    region: String,
) -> Result<(), String> {
    security::validate_remote_name(&remote_name)?;
    if !endpoint.trim().is_empty() {
        security::validate_http_url(&endpoint)?;
    }
    if access_key_id.trim().is_empty() || secret_access_key.is_empty() {
        return Err("S3 Access Key ID and Secret Access Key are required.".to_string());
    }

    let mut params = serde_json::Map::new();
    let prov = if provider.trim().is_empty() {
        "Other"
    } else {
        provider.trim()
    };
    params.insert("provider".into(), serde_json::Value::String(prov.to_string()));
    params.insert("env_auth".into(), serde_json::Value::String("false".to_string()));
    params.insert(
        "access_key_id".into(),
        serde_json::Value::String(access_key_id.trim().to_string()),
    );
    params.insert(
        "secret_access_key".into(),
        serde_json::Value::String(secret_access_key),
    );
    if !endpoint.trim().is_empty() {
        params.insert(
            "endpoint".into(),
            serde_json::Value::String(endpoint.trim().to_string()),
        );
    }
    if !region.trim().is_empty() {
        params.insert(
            "region".into(),
            serde_json::Value::String(region.trim().to_string()),
        );
    }

    let payload = serde_json::json!({
        "name": remote_name.trim(),
        "type": "s3",
        "parameters": params,
    });
    create_remote_via_ephemeral_rcd(bin, payload).await
}

async fn create_remote_via_ephemeral_rcd(
    bin: PathBuf,
    payload: serde_json::Value,
) -> Result<(), String> {
    call_ephemeral_rcd(bin, "config/create", payload).await
}

/// Validates and extracts a compact JSON OAuth token from raw JSON or `engine authorize` output.
pub fn extract_oauth_token_json(raw: &str) -> Result<String, String> {
    let trimmed = raw.trim();
    if trimmed.is_empty() {
        return Err("Paste the JSON token printed by `engine authorize`.".to_string());
    }
    let start = trimmed
        .find('{')
        .ok_or_else(|| "Token must contain a JSON object starting with '{'.".to_string())?;
    let end = trimmed
        .rfind('}')
        .ok_or_else(|| "Token JSON must end with '}'.".to_string())?;
    if end < start {
        return Err("Invalid JSON token boundaries.".to_string());
    }
    let slice = &trimmed[start..=end];
    let val: serde_json::Value =
        serde_json::from_str(slice).map_err(|e| format!("Invalid token JSON: {e}"))?;
    let obj = val
        .as_object()
        .ok_or_else(|| "OAuth token must be a JSON object.".to_string())?;
    let has_token = obj
        .get("access_token")
        .and_then(|v| v.as_str())
        .is_some_and(|s| !s.trim().is_empty());
    if !has_token {
        return Err("Token JSON is missing a non-empty \"access_token\" field.".to_string());
    }
    serde_json::to_string(&val).map_err(|e| format!("Failed to serialize token JSON: {e}"))
}

fn insert_drive_oauth_params(
    params: &mut serde_json::Map<String, serde_json::Value>,
    backend_type: &str,
    google_oauth: Option<&GoogleOAuthConfig>,
) -> Result<(), String> {
    if backend_type.trim() == "drive" {
        if let Some(cfg) = google_oauth.filter(|c| c.is_configured()) {
            cfg.validate()?;
            params.insert(
                "client_id".into(),
                serde_json::Value::String(cfg.client_id.trim().to_string()),
            );
            params.insert(
                "client_secret".into(),
                serde_json::Value::String(cfg.client_secret.trim().to_string()),
            );
        }
    }
    Ok(())
}

/// Creates an OAuth cloud remote (`drive`, `onedrive`, `dropbox`) directly from a pasted token JSON
/// via ephemeral loopback `engine rcd` (`POST /config/create`), keeping tokens and secrets out of CLI argv.
pub async fn create_oauth_token_account(
    bin: PathBuf,
    remote_name: String,
    backend_type: String,
    raw_token: String,
    google_oauth: Option<GoogleOAuthConfig>,
) -> Result<(), String> {
    security::validate_remote_name(&remote_name)?;
    let token_json = extract_oauth_token_json(&raw_token)?;
    let mut params = serde_json::Map::new();
    if backend_type.trim() == "drive" {
        params.insert("scope".into(), serde_json::Value::String("drive".to_string()));
    }
    insert_drive_oauth_params(&mut params, &backend_type, google_oauth.as_ref())?;
    params.insert("token".into(), serde_json::Value::String(token_json));

    let payload = serde_json::json!({
        "name": remote_name.trim(),
        "type": backend_type.trim(),
        "parameters": params,
        "opt": {
            "nonInteractive": true
        }
    });
    call_ephemeral_rcd(bin, "config/create", payload).await
}

/// Updates an existing OAuth cloud remote's token (and optional custom OAuth client) via loopback `engine rcd`.
pub async fn update_oauth_token_account(
    bin: PathBuf,
    remote_name: String,
    backend_type: String,
    raw_token: String,
    google_oauth: Option<GoogleOAuthConfig>,
) -> Result<(), String> {
    security::validate_remote_name(&remote_name)?;
    let token_json = extract_oauth_token_json(&raw_token)?;
    let mut params = serde_json::Map::new();
    insert_drive_oauth_params(&mut params, &backend_type, google_oauth.as_ref())?;
    params.insert("token".into(), serde_json::Value::String(token_json));
    let payload = serde_json::json!({
        "name": remote_name.trim(),
        "parameters": params,
        "opt": {
            "nonInteractive": true
        }
    });
    call_ephemeral_rcd(bin, "config/update", payload).await
}

/// Applies or clears custom Google OAuth Console credentials across existing Google Drive remotes
/// via authenticated loopback `engine rcd` (`POST /config/update`).
pub async fn apply_google_oauth_to_remotes(
    bin: PathBuf,
    remote_names: Vec<String>,
    cfg: GoogleOAuthConfig,
) -> Result<usize, String> {
    cfg.validate()?;
    let mut updated = 0usize;
    for remote in remote_names {
        security::validate_remote_name(&remote)?;
        let (cid, csec) = if cfg.is_configured() {
            (cfg.client_id.trim(), cfg.client_secret.trim())
        } else {
            ("", "")
        };
        let payload = serde_json::json!({
            "name": remote.trim(),
            "parameters": {
                "client_id": cid,
                "client_secret": csec
            },
            "opt": {
                "nonInteractive": true
            }
        });
        call_ephemeral_rcd(bin.clone(), "config/update", payload).await?;
        updated += 1;
    }
    Ok(updated)
}

async fn call_ephemeral_rcd(
    bin: PathBuf,
    endpoint: &str,
    payload: serde_json::Value,
) -> Result<(), String> {
    let listener = TcpListener::bind((Ipv4Addr::LOCALHOST, 0))
        .map_err(|e| format!("Failed to bind local setup port: {e}"))?;
    let port = listener
        .local_addr()
        .map_err(|e| format!("Failed to read local setup port: {e}"))?
        .port();
    drop(listener);

    let rc_user = format!("setup_{}", &Uuid::new_v4().simple().to_string()[..8]);
    let rc_pass = Uuid::new_v4().simple().to_string();

    let mut cmd = Command::new(bin);
    cmd.args(["rcd", "--rc-addr", &format!("127.0.0.1:{port}")])
        .env(crate::engine::binary::ENV_RC_USER, &rc_user)
        .env(crate::engine::binary::ENV_RC_PASS, &rc_pass)
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::piped())
        .kill_on_drop(true);
    platform::configure_child_process(&mut cmd);

    let mut child = cmd
        .spawn()
        .map_err(|e| format!("Failed to start engine setup daemon: {e}"))?;
    let _guard = platform::attach_child_guard(&child);

    let mut ready = false;
    for _ in 0..40 {
        if rc_client::rc_post(port, &rc_user, &rc_pass, "core/version", &serde_json::json!({}))
            .await
            .is_ok()
        {
            ready = true;
            break;
        }
        if let Ok(Some(status)) = child.try_wait() {
            return Err(format!("engine setup daemon exited early ({status})."));
        }
        tokio::time::sleep(Duration::from_millis(75)).await;
    }

    if !ready {
        let _ = child.kill().await;
        return Err("Timed out waiting for engine setup daemon.".to_string());
    }

    let call_res = rc_client::rc_post(port, &rc_user, &rc_pass, endpoint, &payload).await;
    let _ = rc_client::graceful_quit(port, &rc_user, &rc_pass).await;
    match tokio::time::timeout(Duration::from_secs(2), child.wait()).await {
        Ok(_) => {}
        Err(_) => {
            let _ = child.kill().await;
            let _ = child.wait().await;
        }
    }

    call_res.map(|_| ()).map_err(|e| security::redact_secrets(&e))
}

/// Runs browser OAuth setup. When custom Google OAuth Console credentials are supplied for
/// `drive`, seeds `client_id` and `client_secret` via authenticated loopback `engine rcd` first so no
/// secret appears in CLI argv, then runs `engine config reconnect <name>: --auto-confirm`.
pub async fn create_oauth_account(
    bin: PathBuf,
    remote_name: String,
    backend_type: String,
    google_oauth: Option<GoogleOAuthConfig>,
    cancel_rx: watch::Receiver<bool>,
    sender: iced::futures::channel::mpsc::Sender<OAuthEvent>,
) {
    if let Err(err) = security::validate_remote_name(&remote_name) {
        let mut s = sender;
        let _ = s.send(OAuthEvent::Failed(err)).await;
        return;
    }

    if backend_type.trim() == "drive" && google_oauth.as_ref().is_some_and(GoogleOAuthConfig::is_configured) {
        let mut params = serde_json::Map::new();
        params.insert("scope".into(), serde_json::Value::String("drive".to_string()));
        if let Err(err) = insert_drive_oauth_params(&mut params, &backend_type, google_oauth.as_ref()) {
            let mut s = sender;
            let _ = s.send(OAuthEvent::Failed(err)).await;
            return;
        }
        let payload = serde_json::json!({
            "name": remote_name.trim(),
            "type": "drive",
            "parameters": params,
            "opt": {
                "nonInteractive": true
            }
        });
        if let Err(err) = call_ephemeral_rcd(bin.clone(), "config/create", payload).await {
            let mut s = sender;
            let _ = s.send(OAuthEvent::Failed(err)).await;
            return;
        }
        let target = format!("{}:", remote_name.trim());
        let args = vec![
            "config".to_string(),
            "reconnect".to_string(),
            target,
            "--auto-confirm".to_string(),
        ];
        run_oauth_subprocess(bin, args, remote_name, true, cancel_rx, sender).await;
        return;
    }

    let mut args = vec![
        "config".to_string(),
        "create".to_string(),
        remote_name.trim().to_string(),
        backend_type.trim().to_string(),
        "config_is_local=true".to_string(),
    ];
    if backend_type.trim() == "drive" {
        args.push("scope=drive".to_string());
    }
    run_oauth_subprocess(bin, args, remote_name, true, cancel_rx, sender).await;
}

/// Runs browser OAuth re-authorization via `engine config reconnect <name>: --auto-confirm`,
/// updating `client_id` / `client_secret` via loopback `engine rcd` first when configured for `drive`.
pub async fn reconnect_oauth_account(
    bin: PathBuf,
    remote_name: String,
    backend_type: String,
    google_oauth: Option<GoogleOAuthConfig>,
    cancel_rx: watch::Receiver<bool>,
    sender: iced::futures::channel::mpsc::Sender<OAuthEvent>,
) {
    if let Err(err) = security::validate_remote_name(&remote_name) {
        let mut s = sender;
        let _ = s.send(OAuthEvent::Failed(err)).await;
        return;
    }
    if backend_type.trim() == "drive" && google_oauth.as_ref().is_some_and(GoogleOAuthConfig::is_configured) {
        let mut params = serde_json::Map::new();
        if let Err(err) = insert_drive_oauth_params(&mut params, &backend_type, google_oauth.as_ref()) {
            let mut s = sender;
            let _ = s.send(OAuthEvent::Failed(err)).await;
            return;
        }
        let payload = serde_json::json!({
            "name": remote_name.trim(),
            "parameters": params,
            "opt": {
                "nonInteractive": true
            }
        });
        if let Err(err) = call_ephemeral_rcd(bin.clone(), "config/update", payload).await {
            let mut s = sender;
            let _ = s.send(OAuthEvent::Failed(err)).await;
            return;
        }
    }
    let target = format!("{}:", remote_name.trim());
    let args = vec![
        "config".to_string(),
        "reconnect".to_string(),
        target,
        "--auto-confirm".to_string(),
    ];
    run_oauth_subprocess(bin, args, remote_name, false, cancel_rx, sender).await;
}

async fn run_oauth_subprocess(
    bin: PathBuf,
    args: Vec<String>,
    remote_name: String,
    delete_on_abort: bool,
    mut cancel_rx: watch::Receiver<bool>,
    mut sender: iced::futures::channel::mpsc::Sender<OAuthEvent>,
) {
    let mut cmd = Command::new(&bin);
    cmd.args(&args)
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .kill_on_drop(true);
    if std::env::var_os("BROWSER").is_none() {
        if let Some(browser) = platform::resolve_browser_binary() {
            cmd.env("BROWSER", browser);
        }
    }
    platform::configure_child_process(&mut cmd);

    let mut child = match cmd.spawn() {
        Ok(c) => c,
        Err(err) => {
            let _ = sender
                .send(OAuthEvent::Failed(format!("Failed to start OAuth setup: {err}")))
                .await;
            return;
        }
    };
    let _guard = platform::attach_child_guard(&child);
    let pid = child.id().unwrap_or(0);

    let (tx, mut rx) = tokio::sync::mpsc::channel::<String>(128);
    if let Some(stderr) = child.stderr.take() {
        tokio::spawn(drain_oauth_lines(stderr, tx.clone()));
    }
    if let Some(stdout) = child.stdout.take() {
        tokio::spawn(drain_oauth_lines(stdout, tx.clone()));
    }
    drop(tx);

    let mut sender_lines = sender.clone();
    let forwarder = tokio::spawn(async move {
        let mut last_lines = Vec::new();
        while let Some(line) = rx.recv().await {
            if let Some(url) = extract_local_auth_url(&line) {
                let _ = sender_lines.send(OAuthEvent::AuthUrl(url)).await;
            }
            let safe = security::redact_secrets(&line);
            last_lines.push(safe.clone());
            if last_lines.len() > 8 {
                last_lines.remove(0);
            }
            let _ = sender_lines.send(OAuthEvent::Log(safe)).await;
        }
        last_lines
    });

    let mut cancelled = false;
    let mut timed_out = false;
    let status = tokio::select! {
        res = tokio::time::timeout(OAUTH_TIMEOUT, child.wait()) => {
            match res {
                Ok(wait_res) => wait_res.ok(),
                Err(_) => {
                    timed_out = true;
                    platform::send_graceful_terminate(pid);
                    let _ = child.kill().await;
                    child.wait().await.ok()
                }
            }
        }
        _ = async {
            while !*cancel_rx.borrow() {
                if cancel_rx.changed().await.is_err() {
                    std::future::pending::<()>().await;
                }
            }
        } => {
            cancelled = true;
            platform::send_graceful_terminate(pid);
            let _ = child.kill().await;
            child.wait().await.ok()
        }
    };

    let tail_logs = forwarder.await.unwrap_or_default();
    let succeeded = !cancelled && !timed_out && status.is_some_and(|s| s.success());
    if !succeeded && delete_on_abort {
        let _ = delete_remote(bin, remote_name.clone()).await;
    }

    if cancelled {
        let _ = sender.send(OAuthEvent::Cancelled).await;
    } else if timed_out {
        let _ = sender
            .send(OAuthEvent::Failed(
                "Browser authorization timed out after 15 minutes.".to_string(),
            ))
            .await;
    } else if succeeded {
        let _ = sender.send(OAuthEvent::Succeeded { remote_name }).await;
    } else {
        let detail = tail_logs.join(" | ");
        let msg = if detail.is_empty() {
            "OAuth setup did not complete.".to_string()
        } else {
            format!("OAuth setup failed: {detail}")
        };
        let _ = sender.send(OAuthEvent::Failed(msg)).await;
    }
}

async fn drain_oauth_lines<R>(reader: R, tx: tokio::sync::mpsc::Sender<String>)
where
    R: tokio::io::AsyncRead + Unpin,
{
    let mut br = BufReader::new(reader);
    let mut buf = Vec::new();
    while let Ok(n) = br.read_until(b'\n', &mut buf).await {
        if n == 0 {
            break;
        }
        let line = String::from_utf8_lossy(&buf).trim().to_string();
        if !line.is_empty() && tx.send(line).await.is_err() {
            break;
        }
        buf.clear();
    }
}

/// Extracts actual `http://127.0.0.1:.../auth...` or `http://localhost:.../auth...` OAuth URLs.
pub fn extract_local_auth_url(line: &str) -> Option<String> {
    for prefix in ["http://127.0.0.1:", "http://localhost:"] {
        if let Some(pos) = line.find(prefix) {
            let candidate: String = line[pos..]
                .chars()
                .take_while(|c| !c.is_whitespace() && *c != '"' && *c != '\'' && *c != '>')
                .collect();
            if candidate.len() > prefix.len() && candidate.contains("/auth") {
                return Some(candidate);
            }
        }
    }
    None
}

/// Returns true when an engine error indicates the remote needs browser OAuth sign-in or token refresh.
pub fn is_auth_error_message(err: &str) -> bool {
    let lower = err.to_ascii_lowercase();
    lower.contains("empty token found")
        || lower.contains("couldn't fetch token")
        || lower.contains("invalid_grant")
        || lower.contains("config reconnect")
        || (lower.contains("oauth") && lower.contains("failed"))
}

/// Strips verbose engine boilerplate (`NOTICE: ... shared Google Drive client_id ...`) into a clean summary.
pub fn concise_engine_error(raw: &str) -> String {
    let safe = security::redact_secrets(raw.trim()).replace(crate::engine::binary::ENGINE_BIN, "engine");
    let mut primary: Option<String> = None;
    let mut fallback: Option<String> = None;
    for line in safe.lines() {
        let t = line.trim();
        if t.is_empty() || t.contains("shared Google Drive client_id") || t.contains("making-your-own-client-id") {
            continue;
        }
        if t.contains("CRITICAL:") || t.contains("ERROR :") || t.contains("Failed to") {
            let cleaned = t
                .split("CRITICAL:")
                .nth(1)
                .map(str::trim)
                .unwrap_or(t)
                .to_string();
            primary = Some(cleaned);
        } else if fallback.is_none() {
            fallback = Some(t.to_string());
        }
    }
    primary.or(fallback).unwrap_or(safe)
}

/// Removes a configured remote from the engine config file.
pub async fn delete_remote(bin: PathBuf, remote_name: String) -> Result<(), String> {
    security::validate_remote_name(&remote_name)?;
    let mut cmd = Command::new(bin);
    cmd.args(["config", "delete", remote_name.trim()])
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .kill_on_drop(true);
    platform::configure_child_process(&mut cmd);

    let output = tokio::time::timeout(SHORT_CMD_TIMEOUT, cmd.output())
        .await
        .map_err(|_| "Timed out deleting remote.".to_string())?
        .map_err(|e| format!("Failed to delete remote: {e}"))?;

    if !output.status.success() {
        return Err(security::redact_secrets(
            String::from_utf8_lossy(&output.stderr).trim(),
        ));
    }
    Ok(())
}

fn copy_dir_recursive_sync(src: &std::path::Path, dst: &std::path::Path) -> Result<usize, String> {
    std::fs::create_dir_all(dst)
        .map_err(|e| format!("Failed to create folder '{}': {e}", dst.display()))?;
    let mut count = 0usize;
    let entries = std::fs::read_dir(src)
        .map_err(|e| format!("Failed to read folder '{}': {e}", src.display()))?;
    for entry in entries {
        let entry = entry.map_err(|e| format!("Failed to inspect folder entry: {e}"))?;
        let src_child = entry.path();
        let dst_child = dst.join(entry.file_name());
        let ft = entry
            .file_type()
            .map_err(|e| format!("Failed to read entry type: {e}"))?;
        if ft.is_symlink() {
            continue;
        }
        if ft.is_dir() {
            count += copy_dir_recursive_sync(&src_child, &dst_child)?;
        } else if ft.is_file() {
            std::fs::copy(&src_child, &dst_child)
                .map_err(|e| format!("Failed to copy '{}': {e}", src_child.display()))?;
            count += 1;
        }
    }
    Ok(count)
}

/// Uploads a local file or folder into a mounted folder (realtime VFS) or directly to a cloud remote path.
pub async fn upload_local_file(
    bin: PathBuf,
    local_path: PathBuf,
    dest_dir: String,
    is_mounted_local_dir: bool,
) -> Result<String, String> {
    let file_name = local_path
        .file_name()
        .and_then(|s| s.to_str())
        .ok_or_else(|| "Selected item has no valid filename.".to_string())?
        .to_string();
    let meta = tokio::fs::metadata(&local_path)
        .await
        .map_err(|e| format!("Cannot read '{}': {e}", local_path.display()))?;
    let is_dir = meta.is_dir();

    if is_mounted_local_dir {
        let dest_root = PathBuf::from(&dest_dir);
        let target_path = dest_root.join(&file_name);
        if let (Ok(canon_src), Ok(canon_dst_root)) = (
            std::fs::canonicalize(&local_path),
            std::fs::canonicalize(&dest_root),
        ) {
            let canon_target = canon_dst_root.join(&file_name);
            if canon_src == canon_target {
                return Err(format!("'{file_name}' is already in this folder."));
            }
            if is_dir && canon_dst_root.starts_with(&canon_src) {
                return Err(format!(
                    "Cannot copy folder '{file_name}' into itself or its own subfolder."
                ));
            }
        }
        if is_dir {
            let src_clone = local_path.clone();
            let dst_clone = target_path.clone();
            let copied = tokio::task::spawn_blocking(move || {
                copy_dir_recursive_sync(&src_clone, &dst_clone)
            })
            .await
            .map_err(|e| format!("Folder copy task failed: {e}"))??;
            return Ok(format!(
                "Saved folder '{file_name}' ({copied} file(s)) to mounted drive (syncing to cloud)."
            ));
        }
        tokio::fs::copy(&local_path, &target_path)
            .await
            .map_err(|e| format!("Failed to write into mounted folder: {e}"))?;
        return Ok(format!(
            "Saved '{file_name}' to mounted folder (syncing to cloud)."
        ));
    }

    let remote_dest = if dest_dir.ends_with(':') || dest_dir.ends_with('/') {
        format!("{dest_dir}{file_name}")
    } else {
        format!("{dest_dir}/{file_name}")
    };

    let subcmd = if is_dir { "copy" } else { "copyto" };
    let mut cmd = Command::new(bin);
    cmd.args([
        subcmd,
        "--",
        local_path.to_string_lossy().as_ref(),
        &remote_dest,
    ])
    .stdin(Stdio::null())
    .stdout(Stdio::piped())
    .stderr(Stdio::piped())
    .kill_on_drop(true);
    platform::configure_child_process(&mut cmd);

    let output = tokio::time::timeout(Duration::from_secs(300), cmd.output())
        .await
        .map_err(|_| "Upload timed out after 5 minutes.".to_string())?
        .map_err(|e| format!("Failed to upload item: {e}"))?;

    if !output.status.success() {
        return Err(security::redact_secrets(
            String::from_utf8_lossy(&output.stderr).trim(),
        ));
    }
    Ok(format!("Uploaded '{file_name}' to '{remote_dest}'."))
}

/// Downloads a remote or mounted file into a chosen local destination folder.
pub async fn download_remote_file(
    bin: PathBuf,
    source_file: String,
    local_dest_dir: PathBuf,
) -> Result<String, String> {
    let mut cmd = Command::new(bin);
    cmd.args([
        "copy",
        "--",
        &source_file,
        local_dest_dir.to_string_lossy().as_ref(),
    ])
    .stdin(Stdio::null())
    .stdout(Stdio::piped())
    .stderr(Stdio::piped())
    .kill_on_drop(true);
    platform::configure_child_process(&mut cmd);

    let output = tokio::time::timeout(Duration::from_secs(300), cmd.output())
        .await
        .map_err(|_| "Download timed out after 5 minutes.".to_string())?
        .map_err(|e| format!("Failed to download file: {e}"))?;

    if !output.status.success() {
        return Err(security::redact_secrets(
            String::from_utf8_lossy(&output.stderr).trim(),
        ));
    }
    Ok(format!(
        "Downloaded '{}' to '{}'.",
        source_file,
        local_dest_dir.display()
    ))
}

/// Creates a new folder inside a mounted local drive (synced by VFS) or directly on a cloud remote.
pub async fn create_remote_dir(
    bin: PathBuf,
    parent_dir: String,
    folder_name: String,
    is_mounted_local_dir: bool,
) -> Result<String, String> {
    let clean = folder_name.trim();
    if clean.is_empty() {
        return Err("Folder name cannot be empty.".to_string());
    }
    if clean.len() > 120
        || clean.contains('/')
        || clean.contains('\\')
        || clean.contains('\0')
        || clean == "."
        || clean == ".."
    {
        return Err("Folder name contains invalid path characters.".to_string());
    }

    if is_mounted_local_dir {
        let target = PathBuf::from(&parent_dir).join(clean);
        tokio::fs::create_dir_all(&target)
            .await
            .map_err(|e| format!("Failed to create folder '{clean}': {e}"))?;
        return Ok(format!(
            "Created folder '{clean}' (realtime backup syncing to cloud)."
        ));
    }

    let remote_target = if parent_dir.ends_with(':') || parent_dir.ends_with('/') {
        format!("{parent_dir}{clean}")
    } else {
        format!("{parent_dir}/{clean}")
    };
    if remote_target.starts_with('-') || remote_target.contains('\0') {
        return Err("Invalid remote folder target.".to_string());
    }

    let mut cmd = Command::new(bin);
    cmd.args(["mkdir", "--", &remote_target])
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .kill_on_drop(true);
    platform::configure_child_process(&mut cmd);

    let output = tokio::time::timeout(SHORT_CMD_TIMEOUT, cmd.output())
        .await
        .map_err(|_| format!("Timed out creating folder '{clean}'."))?
        .map_err(|e| format!("Failed to run engine mkdir: {e}"))?;

    if !output.status.success() {
        return Err(concise_engine_error(&String::from_utf8_lossy(
            &output.stderr,
        )));
    }
    Ok(format!("Created folder '{clean}' on cloud drive."))
}

/// Validates a single file or folder name for create/rename operations.
pub fn validate_item_name(raw: &str) -> Result<String, String> {
    let clean = raw.trim();
    if clean.is_empty() {
        return Err("Name cannot be empty.".to_string());
    }
    if clean.len() > 120
        || clean.contains('/')
        || clean.contains('\\')
        || clean.contains('\0')
        || clean.chars().any(char::is_control)
        || clean == "."
        || clean == ".."
    {
        return Err("Name contains invalid path characters.".to_string());
    }
    Ok(clean.to_string())
}

/// Prevents accidental deletion of root paths, home directory, or configured drive mount roots.
pub fn validate_deletable_path(path: &str, protected_roots: &[String]) -> Result<(), String> {
    let trimmed = path.trim();
    if trimmed.is_empty() || trimmed.contains('\0') || trimmed.starts_with('-') {
        return Err("Invalid path for deletion.".to_string());
    }
    let normalized = if trimmed == "/" {
        "/"
    } else {
        trimmed.trim_end_matches(['/', '\\'])
    };
    if normalized.is_empty() || normalized == "/" || security::is_windows_drive_letter(normalized) {
        return Err("Refusing to delete a root drive or filesystem root.".to_string());
    }
    if crate::engine::browser::is_remote_path(trimmed) {
        if let Some((_, rest)) = trimmed.split_once(':') {
            if rest.trim_matches('/').is_empty() {
                return Err("Refusing to delete an entire cloud remote root.".to_string());
            }
        }
    }
    if let Some(home) = std::env::var_os("HOME").or_else(|| std::env::var_os("USERPROFILE")) {
        let home_str = home.to_string_lossy();
        let home_norm = home_str.trim().trim_end_matches(['/', '\\']);
        if !home_norm.is_empty() && normalized == home_norm {
            return Err("Refusing to delete your Home directory.".to_string());
        }
    }
    for root in protected_roots {
        let root_norm = root.trim().trim_end_matches(['/', '\\']);
        if !root_norm.is_empty() && normalized == root_norm {
            return Err("Refusing to delete a drive mount root directory.".to_string());
        }
    }
    Ok(())
}

fn unique_local_copy_target(dest_dir: &std::path::Path, original_name: &str, is_dir: bool) -> PathBuf {
    let direct = dest_dir.join(original_name);
    if !direct.exists() {
        return direct;
    }
    let (stem, ext) = if is_dir {
        (original_name, "")
    } else if let Some((s, e)) = original_name.rsplit_once('.') {
        if !s.is_empty() {
            (s, e)
        } else {
            (original_name, "")
        }
    } else {
        (original_name, "")
    };
    for idx in 1..=999 {
        let suffix = if idx == 1 {
            " (copy)".to_string()
        } else {
            format!(" (copy {idx})")
        };
        let candidate_name = if ext.is_empty() {
            format!("{stem}{suffix}")
        } else {
            format!("{stem}{suffix}.{ext}")
        };
        let candidate = dest_dir.join(candidate_name);
        if !candidate.exists() {
            return candidate;
        }
    }
    dest_dir.join(format!("{original_name}-{}", uuid::Uuid::new_v4().simple()))
}

/// Copies or moves (Cut) a file or folder into `dest_dir` across local mounts or cloud remotes.
pub async fn paste_item(
    bin: PathBuf,
    src_path: String,
    src_name: String,
    src_is_dir: bool,
    dest_dir: String,
    is_cut: bool,
) -> Result<String, String> {
    let clean_name = validate_item_name(&src_name)?;
    let src_is_remote = crate::engine::browser::is_remote_path(&src_path);
    let dst_is_remote = crate::engine::browser::is_remote_path(&dest_dir);

    if !src_is_remote && !dst_is_remote {
        let src = PathBuf::from(&src_path);
        let dst_root = PathBuf::from(&dest_dir);
        let meta = tokio::fs::metadata(&src)
            .await
            .map_err(|e| format!("Source '{clean_name}' is no longer accessible: {e}"))?;
        let is_dir = meta.is_dir();

        if let (Ok(canon_src), Ok(canon_dst_root)) =
            (std::fs::canonicalize(&src), std::fs::canonicalize(&dst_root))
        {
            if is_dir && canon_dst_root.starts_with(&canon_src) {
                return Err(format!(
                    "Cannot paste folder '{clean_name}' into itself or its own subfolder."
                ));
            }
            let direct_dst = canon_dst_root.join(&clean_name);
            if is_cut && canon_src == direct_dst {
                return Err(format!("'{clean_name}' is already in this folder."));
            }
        }

        if is_cut {
            let target = dst_root.join(&clean_name);
            if target.exists() {
                return Err(format!(
                    "An item named '{clean_name}' already exists in this folder."
                ));
            }
            if tokio::fs::rename(&src, &target).await.is_ok() {
                return Ok(format!("Moved '{clean_name}' to '{dest_dir}'."));
            }
            // Cross-filesystem move fallback: copy fully first, only remove source on verified success.
            let src_clone = src.clone();
            let target_clone = target.clone();
            if is_dir {
                tokio::task::spawn_blocking(move || copy_dir_recursive_sync(&src_clone, &target_clone))
                    .await
                    .map_err(|e| format!("Folder move task failed: {e}"))??;
                tokio::fs::remove_dir_all(&src)
                    .await
                    .map_err(|e| format!("Copied '{clean_name}', but failed to remove original: {e}"))?;
            } else {
                tokio::fs::copy(&src, &target)
                    .await
                    .map_err(|e| format!("Failed to copy '{clean_name}' during move: {e}"))?;
                tokio::fs::remove_file(&src)
                    .await
                    .map_err(|e| format!("Copied '{clean_name}', but failed to remove original: {e}"))?;
            }
            return Ok(format!("Moved '{clean_name}' to '{dest_dir}'."));
        }

        let target = unique_local_copy_target(&dst_root, &clean_name, is_dir);
        let final_name = target
            .file_name()
            .and_then(|s| s.to_str())
            .unwrap_or(&clean_name)
            .to_string();
        if is_dir {
            let src_clone = src.clone();
            let target_clone = target.clone();
            let copied = tokio::task::spawn_blocking(move || {
                copy_dir_recursive_sync(&src_clone, &target_clone)
            })
            .await
            .map_err(|e| format!("Folder copy task failed: {e}"))??;
            return Ok(format!(
                "Copied folder '{final_name}' ({copied} file(s)) to '{dest_dir}'."
            ));
        }
        tokio::fs::copy(&src, &target)
            .await
            .map_err(|e| format!("Failed to copy '{clean_name}': {e}"))?;
        return Ok(format!("Copied '{final_name}' to '{dest_dir}'."));
    }

    let remote_target = crate::engine::browser::join_path(&dest_dir, &clean_name);
    if remote_target == src_path {
        return Err(format!("'{clean_name}' is already in this folder."));
    }
    let subcmd = match (is_cut, src_is_dir) {
        (true, true) => "move",
        (true, false) => "moveto",
        (false, true) => "copy",
        (false, false) => "copyto",
    };
    let mut cmd = Command::new(bin);
    cmd.args([subcmd, "--", &src_path, &remote_target])
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .kill_on_drop(true);
    platform::configure_child_process(&mut cmd);

    let output = tokio::time::timeout(Duration::from_secs(300), cmd.output())
        .await
        .map_err(|_| "Paste operation timed out after 5 minutes.".to_string())?
        .map_err(|e| format!("Failed to run paste command: {e}"))?;
    if !output.status.success() {
        return Err(concise_engine_error(&String::from_utf8_lossy(&output.stderr)));
    }
    let verb = if is_cut { "Moved" } else { "Copied" };
    Ok(format!("{verb} '{clean_name}' to '{dest_dir}'."))
}

/// Renames a file or folder inside a mounted local drive or cloud remote.
pub async fn rename_item(
    bin: PathBuf,
    item_path: String,
    new_name: String,
    is_dir: bool,
) -> Result<String, String> {
    let clean = validate_item_name(&new_name)?;
    let parent = crate::engine::browser::parent_path(&item_path)
        .ok_or_else(|| "Cannot rename a root directory.".to_string())?;
    let new_path = crate::engine::browser::join_path(&parent, &clean);
    if new_path == item_path {
        return Ok(format!("Name unchanged ('{clean}')."));
    }

    if !crate::engine::browser::is_remote_path(&item_path) {
        let dst = PathBuf::from(&new_path);
        if dst.exists() {
            return Err(format!("An item named '{clean}' already exists here."));
        }
        tokio::fs::rename(&item_path, &dst)
            .await
            .map_err(|e| format!("Failed to rename to '{clean}': {e}"))?;
        return Ok(format!("Renamed to '{clean}'."));
    }

    let subcmd = if is_dir { "move" } else { "moveto" };
    let mut cmd = Command::new(bin);
    cmd.args([subcmd, "--", &item_path, &new_path])
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .kill_on_drop(true);
    platform::configure_child_process(&mut cmd);

    let output = tokio::time::timeout(SHORT_CMD_TIMEOUT, cmd.output())
        .await
        .map_err(|_| format!("Timed out renaming to '{clean}'."))?
        .map_err(|e| format!("Failed to rename item: {e}"))?;
    if !output.status.success() {
        return Err(concise_engine_error(&String::from_utf8_lossy(&output.stderr)));
    }
    Ok(format!("Renamed to '{clean}'."))
}

/// Permanently deletes a file or folder after validating it is not a protected root path.
pub async fn delete_item(
    bin: PathBuf,
    item_path: String,
    is_dir: bool,
    protected_roots: Vec<String>,
) -> Result<String, String> {
    validate_deletable_path(&item_path, &protected_roots)?;
    let display_name = item_path
        .trim_end_matches(['/', '\\'])
        .rsplit(['/', '\\', ':'])
        .next()
        .unwrap_or(&item_path)
        .to_string();

    if !crate::engine::browser::is_remote_path(&item_path) {
        let p = PathBuf::from(&item_path);
        let meta = tokio::fs::symlink_metadata(&p)
            .await
            .map_err(|e| format!("Cannot inspect '{display_name}': {e}"))?;
        if meta.is_dir() && !meta.file_type().is_symlink() {
            tokio::fs::remove_dir_all(&p)
                .await
                .map_err(|e| format!("Failed to delete folder '{display_name}': {e}"))?;
        } else {
            tokio::fs::remove_file(&p)
                .await
                .map_err(|e| format!("Failed to delete file '{display_name}': {e}"))?;
        }
        return Ok(format!("Deleted '{display_name}'."));
    }

    let subcmd = if is_dir { "purge" } else { "deletefile" };
    let mut cmd = Command::new(bin);
    cmd.args([subcmd, "--", &item_path])
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .kill_on_drop(true);
    platform::configure_child_process(&mut cmd);

    let output = tokio::time::timeout(Duration::from_secs(120), cmd.output())
        .await
        .map_err(|_| format!("Timed out deleting '{display_name}'."))?
        .map_err(|e| format!("Failed to delete '{display_name}': {e}"))?;
    if !output.status.success() {
        return Err(concise_engine_error(&String::from_utf8_lossy(&output.stderr)));
    }
    Ok(format!("Deleted '{display_name}'."))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[tokio::test]
    async fn upload_local_file_copies_file_and_folder_and_blocks_self_copy() {
        let base = std::env::temp_dir().join(format!("lcd-upload-test-{}", uuid::Uuid::new_v4()));
        let src_dir = base.join("src_folder");
        let dst_dir = base.join("mount_root");
        std::fs::create_dir_all(src_dir.join("nested")).unwrap();
        std::fs::create_dir_all(&dst_dir).unwrap();
        let single_file = base.join("hello.txt");
        std::fs::write(&single_file, b"hello").unwrap();
        std::fs::write(src_dir.join("nested").join("doc.txt"), b"nested").unwrap();

        let dummy_bin = PathBuf::from("nonexistent");
        let res_file = upload_local_file(
            dummy_bin.clone(),
            single_file,
            dst_dir.to_string_lossy().into_owned(),
            true,
        )
        .await
        .expect("single file copy into mounted dir should succeed");
        assert!(res_file.contains("hello.txt"));
        assert!(dst_dir.join("hello.txt").is_file());

        let res_self = upload_local_file(
            dummy_bin.clone(),
            dst_dir.join("hello.txt"),
            dst_dir.to_string_lossy().into_owned(),
            true,
        )
        .await;
        assert!(res_self.is_err(), "copying a file onto itself must fail cleanly");

        let res_dir = upload_local_file(
            dummy_bin.clone(),
            src_dir.clone(),
            dst_dir.to_string_lossy().into_owned(),
            true,
        )
        .await
        .expect("folder copy into mounted dir should succeed");
        assert!(res_dir.contains("src_folder"));
        assert!(dst_dir.join("src_folder").join("nested").join("doc.txt").is_file());

        let res_cycle = upload_local_file(
            dummy_bin,
            src_dir.clone(),
            src_dir.join("nested").to_string_lossy().into_owned(),
            true,
        )
        .await;
        assert!(res_cycle.is_err(), "copying folder into its own subfolder must fail");

        let _ = std::fs::remove_dir_all(&base);
    }

    #[tokio::test]
    async fn copy_cut_paste_rename_and_delete_work_and_block_protected_roots() {
        let base = std::env::temp_dir().join(format!("lcd-fileops-test-{}", uuid::Uuid::new_v4()));
        let dir_a = base.join("folder_a");
        let dir_b = base.join("folder_b");
        std::fs::create_dir_all(&dir_a).unwrap();
        std::fs::create_dir_all(&dir_b).unwrap();
        let file_a = dir_a.join("notes.txt");
        std::fs::write(&file_a, b"cloud-data").unwrap();
        let dummy = PathBuf::from("nonexistent");

        // 1. Copy into same folder auto-generates `notes (copy).txt`
        let copy_same = paste_item(
            dummy.clone(),
            file_a.to_string_lossy().into_owned(),
            "notes.txt".to_string(),
            false,
            dir_a.to_string_lossy().into_owned(),
            false,
        )
        .await
        .expect("copy in same folder should duplicate");
        assert!(copy_same.contains("notes (copy).txt"));
        assert!(dir_a.join("notes (copy).txt").is_file());

        // 2. Cut (move) duplicate into folder_b
        let moved = paste_item(
            dummy.clone(),
            dir_a.join("notes (copy).txt").to_string_lossy().into_owned(),
            "notes (copy).txt".to_string(),
            false,
            dir_b.to_string_lossy().into_owned(),
            true,
        )
        .await
        .expect("cut/paste move should succeed");
        assert!(moved.contains("Moved"));
        assert!(!dir_a.join("notes (copy).txt").exists());
        assert!(dir_b.join("notes (copy).txt").is_file());

        // 3. Rename inside folder_b
        let renamed = rename_item(
            dummy.clone(),
            dir_b.join("notes (copy).txt").to_string_lossy().into_owned(),
            "final.txt".to_string(),
            false,
        )
        .await
        .expect("rename should succeed");
        assert!(renamed.contains("final.txt"));
        assert!(dir_b.join("final.txt").is_file());

        // 4. Reject invalid names & protected root deletion
        assert!(validate_item_name("../evil").is_err());
        assert!(validate_deletable_path("/", &[]).is_err());
        assert!(validate_deletable_path("my_drive:", &[]).is_err());
        assert!(validate_deletable_path(
            &dir_b.to_string_lossy(),
            &[dir_b.to_string_lossy().into_owned()]
        )
        .is_err());

        // 5. Delete file cleanly
        let deleted = delete_item(
            dummy,
            dir_b.join("final.txt").to_string_lossy().into_owned(),
            false,
            vec![dir_b.to_string_lossy().into_owned()],
        )
        .await
        .expect("delete should succeed");
        assert!(deleted.contains("final.txt"));
        assert!(!dir_b.join("final.txt").exists());

        let _ = std::fs::remove_dir_all(&base);
    }

    #[test]
    fn parses_listremotes_long_output() {
        let raw = "goog:      drive\nwork_od:   onedrive\ntera_dav:  webdav\n\n";
        assert_eq!(
            parse_listremotes_long(raw),
            vec![
                ("goog".to_string(), "drive".to_string()),
                ("work_od".to_string(), "onedrive".to_string()),
                ("tera_dav".to_string(), "webdav".to_string()),
            ]
        );
    }

    #[test]
    fn extracts_oauth_loopback_url_from_engine_output() {
        let notice = r#"2026/12/11 NOTICE: Make sure your Redirect URL is set to "http://127.0.0.1:53682/" in your custom config."#;
        assert_eq!(extract_local_auth_url(notice), None);

        let line = r#"2026/12/11 NOTICE: If your browser doesn't open automatically go to the following link: http://127.0.0.1:53682/auth?state=abc123"#;
        assert_eq!(
            extract_local_auth_url(line).as_deref(),
            Some("http://127.0.0.1:53682/auth?state=abc123")
        );
        assert_eq!(extract_local_auth_url("normal log"), None);
    }

    #[test]
    fn detects_auth_errors_and_strips_client_id_notice() {
        let raw = "engine error: 2026/12/11 NOTICE: my_google_drive: This remote uses the engine's shared Google Drive client_id, which will be heavily rate limited.\n2026/12/11 CRITICAL: Failed to create file system for \"my_google_drive:\": drive: failed when making oauth client: empty token found - please run \"engine config reconnect my_google_drive:\"";
        assert!(is_auth_error_message(raw));
        let concise = concise_engine_error(raw);
        assert!(!concise.contains("shared Google Drive client_id"));
        assert!(concise.contains("empty token found"));
        assert!(!is_auth_error_message("permission denied on /mnt/foo"));
    }

    #[test]
    fn extracts_oauth_token_json_from_raw_and_engine_authorize_wrapper() {
        let wrapped = "Paste the following into your remote machine --->\n{\"access_token\":\"ya29.test\",\"token_type\":\"Bearer\",\"refresh_token\":\"1//test\",\"expiry\":\"2030-01-01T00:00:00Z\"}\n<---End paste\n";
        let compact = extract_oauth_token_json(wrapped).expect("wrapped token");
        assert!(compact.starts_with('{') && compact.contains("\"access_token\":\"ya29.test\""));

        let missing = r#"{"token_type":"Bearer"}"#;
        assert!(extract_oauth_token_json(missing).is_err());
        assert!(extract_oauth_token_json("not json at all").is_err());
    }
}

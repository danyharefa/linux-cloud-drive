//! Multi-account cloud drive registry, app settings, and atomic JSON persistence.

use crate::platform;
use crate::security;
use chrono::{DateTime, Utc};
use directories::{BaseDirs, ProjectDirs};
use serde::{Deserialize, Serialize};
use std::collections::HashSet;
use std::path::PathBuf;
use std::sync::OnceLock;
use uuid::Uuid;

/// Supported cloud storage provider types.
#[derive(Debug, Clone, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum CloudProvider {
    GoogleDrive,
    OneDrive,
    Dropbox,
    TeraBoxWebDav,
    S3,
    WebDav,
    Mega,
    ProtonDrive,
    Other(String),
}

impl CloudProvider {
    /// Maps an `engine listremotes --long` backend type string into [`CloudProvider`].
    pub fn from_backend_type(backend_type: &str) -> Self {
        match backend_type.trim().to_ascii_lowercase().as_str() {
            "drive" => Self::GoogleDrive,
            "onedrive" => Self::OneDrive,
            "dropbox" => Self::Dropbox,
            "webdav" => Self::WebDav,
            "s3" => Self::S3,
            "mega" => Self::Mega,
            "protondrive" => Self::ProtonDrive,
            other => Self::Other(other.to_string()),
        }
    }

    /// Returns the engine backend type passed to `engine config create`.
    pub fn backend_type(&self) -> &str {
        match self {
            Self::GoogleDrive => "drive",
            Self::OneDrive => "onedrive",
            Self::Dropbox => "dropbox",
            Self::TeraBoxWebDav | Self::WebDav => "webdav",
            Self::S3 => "s3",
            Self::Mega => "mega",
            Self::ProtonDrive => "protondrive",
            Self::Other(s) => s.as_str(),
        }
    }

    /// Human-readable provider name shown in UI cards and dropdowns.
    pub fn display_label(&self) -> &str {
        match self {
            Self::GoogleDrive => "Google Drive",
            Self::OneDrive => "OneDrive",
            Self::Dropbox => "Dropbox",
            Self::TeraBoxWebDav => "TeraBox",
            Self::S3 => "S3 Storage",
            Self::WebDav => "Server NAS",
            Self::Mega => "Mega",
            Self::ProtonDrive => "Proton Drive",
            Self::Other(s) => s.as_str(),
        }
    }

    /// Concise provider name used in Windows Explorer style drive titles (`A Google Drive (A)`).
    pub fn explorer_label(&self) -> &str {
        match self {
            Self::GoogleDrive => "Google Drive",
            Self::OneDrive => "OneDrive",
            Self::Dropbox => "Dropbox",
            Self::TeraBoxWebDav => "TeraBox",
            Self::S3 => "S3 Drive",
            Self::WebDav => "Server NAS",
            Self::Mega => "Mega",
            Self::ProtonDrive => "Proton Drive",
            Self::Other(s) => s.as_str(),
        }
    }

    /// Folder group name used to organize mounts by cloud type (`~/CloudDrives/<Group>/<Account>`).
    pub fn folder_group_name(&self) -> &str {
        match self {
            Self::GoogleDrive => "Google Drive",
            Self::OneDrive => "OneDrive",
            Self::Dropbox => "Dropbox",
            Self::TeraBoxWebDav => "TeraBox",
            Self::S3 => "S3",
            Self::WebDav => "Server NAS",
            Self::Mega => "Mega",
            Self::ProtonDrive => "Proton Drive",
            Self::Other(_) => "Other Clouds",
        }
    }

    /// Short uppercase badge shown on provider cards and sidebar rows.
    pub fn short_code(&self) -> &str {
        match self {
            Self::GoogleDrive => "GDRIVE",
            Self::OneDrive => "ONEDRIVE",
            Self::Dropbox => "DROPBOX",
            Self::TeraBoxWebDav => "TERABOX",
            Self::S3 => "S3",
            Self::WebDav => "NAS",
            Self::Mega => "MEGA",
            Self::ProtonDrive => "PROTON",
            Self::Other(_) => "CLOUD",
        }
    }

    /// Whether the provider uses browser OAuth flow via `engine config create`.
    pub fn is_oauth(&self) -> bool {
        matches!(self, Self::GoogleDrive | Self::OneDrive | Self::Dropbox)
    }

    /// Standard providers offered in the Add Account modal.
    pub fn catalog() -> &'static [CloudProvider] {
        &[
            CloudProvider::GoogleDrive,
            CloudProvider::TeraBoxWebDav,
            CloudProvider::OneDrive,
            CloudProvider::WebDav,
        ]
    }
}

/// Persisted cloud account mapped to a dedicated realtime virtual drive folder or Windows drive letter.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct CloudAccount {
    pub id: Uuid,
    pub provider: CloudProvider,
    pub remote_name: String,
    pub display_name: String,
    pub mount_target: String,
    #[serde(default)]
    pub drive_slot: Option<char>,
    #[serde(default)]
    pub auto_mount: bool,
    #[serde(default = "default_cache_gb")]
    pub vfs_cache_max_gb: u32,
    pub created_at: DateTime<Utc>,
}

/// Maps a zero-based account order (`0`, `1`, `2`, ...) to sequential drive letters (`'A'`, `'B'`, `'C'`, ...).
pub fn slot_char_for_index(idx: usize) -> char {
    (b'A' + (idx.min(25) as u8)) as char
}

/// Returns the first unused uppercase drive slot letter `'A'..='Z'` across existing accounts.
pub fn next_available_drive_slot(existing: &[CloudAccount]) -> char {
    let mut used = HashSet::new();
    for (idx, acc) in existing.iter().enumerate() {
        used.insert(acc.drive_letter(idx));
    }
    for letter in 'A'..='Z' {
        if !used.contains(&letter) {
            return letter;
        }
    }
    slot_char_for_index(existing.len())
}

/// Ensures every account has a unique uppercase `'A'..='Z'` `drive_slot`. Returns `true` if modified.
pub fn ensure_drive_slots(accounts: &mut [CloudAccount]) -> bool {
    let mut used = HashSet::new();
    let mut changed = false;
    for acc in accounts.iter_mut() {
        if let Some(ch) = acc.drive_slot.map(|c| c.to_ascii_uppercase()) {
            if ch.is_ascii_uppercase() && used.insert(ch) {
                if acc.drive_slot != Some(ch) {
                    acc.drive_slot = Some(ch);
                    changed = true;
                }
            } else {
                acc.drive_slot = None;
                changed = true;
            }
        }
    }
    for acc in accounts.iter_mut() {
        if acc.drive_slot.is_none() {
            let next = ('A'..='Z').find(|c| !used.contains(c)).unwrap_or('Z');
            used.insert(next);
            acc.drive_slot = Some(next);
            changed = true;
        }
    }
    changed
}

impl CloudAccount {
    /// Returns the assigned sequential drive letter (`'A'`, `'B'`, `'C'`, ...).
    pub fn drive_letter(&self, fallback_idx: usize) -> char {
        self.drive_slot
            .map(|c| c.to_ascii_uppercase())
            .filter(|c| c.is_ascii_uppercase())
            .unwrap_or_else(|| slot_char_for_index(fallback_idx))
    }

    /// Formats the Explorer drive title strictly as `<Account Name> <Provider> (<Slot>)`:
        /// - Account `"A"` on Google Drive (1st) -> `"A Google Drive (A)"`
    /// - Account `"B"` on Google Drive (2nd) -> `"B Google Drive (B)"`
    /// - Account `"C"` on OneDrive (3rd) -> `"C OneDrive (C)"`
    pub fn explorer_title(&self, fallback_idx: usize) -> String {
        let letter = self.drive_letter(fallback_idx);
        let name = self.display_name.trim();
        let prov = self.provider.explorer_label();
        if name.is_empty() || name.eq_ignore_ascii_case(prov) {
            format!("{prov} ({letter})")
        } else {
            format!("{name} {prov} ({letter})")
        }
    }
}

fn default_cache_gb() -> u32 {
    10
}

/// Global application preferences persisted to `~/.config/linux-cloud-drive/settings.json`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct AppSettings {
    #[serde(default)]
    pub custom_engine_path: Option<String>,
    #[serde(default = "default_mount_root")]
    pub mount_root: String,
    #[serde(default = "default_true")]
    pub sync_file_manager_bookmarks: bool,
    #[serde(default = "default_write_back_secs")]
    pub vfs_write_back_secs: u32,
    #[serde(default = "default_poll_interval_secs")]
    pub poll_interval_secs: u32,
    #[serde(default = "default_true")]
    pub dark_mode: bool,
}

fn default_true() -> bool {
    true
}

fn default_write_back_secs() -> u32 {
    5
}

fn default_poll_interval_secs() -> u32 {
    15
}

pub fn default_mount_root() -> String {
    if let Some(base) = BaseDirs::new() {
        return base
            .home_dir()
            .join("CloudDrives")
            .to_string_lossy()
            .into_owned();
    }
    std::env::var("HOME")
        .map(|h| PathBuf::from(h).join("CloudDrives").to_string_lossy().into_owned())
        .unwrap_or_else(|_| "/tmp/CloudDrives".to_string())
}

impl Default for AppSettings {
    fn default() -> Self {
        Self {
            custom_engine_path: None,
            mount_root: default_mount_root(),
            sync_file_manager_bookmarks: true,
            vfs_write_back_secs: default_write_back_secs(),
            poll_interval_secs: default_poll_interval_secs(),
            dark_mode: true,
        }
    }
}

/// Sanitizes a single path segment for folder naming across Linux and Windows.
pub fn sanitize_folder_segment(raw: &str, fallback: &str) -> String {
    let cleaned: String = raw
        .trim()
        .chars()
        .map(|c| {
            if c.is_control() || matches!(c, '/' | '\\' | ':' | '*' | '?' | '"' | '<' | '>' | '|') {
                '_'
            } else {
                c
            }
        })
        .collect();
    let trimmed = cleaned.trim().trim_matches('.');
    if trimmed.is_empty() || trimmed.starts_with('-') {
        fallback.to_string()
    } else {
        trimmed.to_string()
    }
}

/// Computes a collision-free mount target grouped by cloud type (or free Windows drive letter).
pub fn default_mount_target(
    provider: &CloudProvider,
    display_name: &str,
    mount_root: &str,
    used_targets: &HashSet<String>,
) -> String {
    #[cfg(target_os = "windows")]
    {
        let os_used = platform::used_drive_letters();
        for ch in 'G'..='Z' {
            let letter = format!("{ch}:");
            let upper = letter.to_ascii_uppercase();
            if !os_used.contains(&upper)
                && !used_targets
                    .iter()
                    .any(|t| t.trim().to_ascii_uppercase().starts_with(&upper))
            {
                return letter;
            }
        }
    }

    #[cfg(not(target_os = "windows"))]
    let _ = platform::used_drive_letters();

    let safe_account = sanitize_folder_segment(display_name, provider.short_code());
    let base_dir = PathBuf::from(mount_root).join(provider.folder_group_name());
    let first = base_dir.join(&safe_account).to_string_lossy().into_owned();
    if !used_targets.contains(&first) {
        return first;
    }
    for idx in 2..=99 {
        let candidate = base_dir
            .join(format!("{safe_account}-{idx}"))
            .to_string_lossy()
            .into_owned();
        if !used_targets.contains(&candidate) {
            return candidate;
        }
    }
    base_dir
        .join(format!("{safe_account}-{}", Uuid::new_v4().simple()))
        .to_string_lossy()
        .into_owned()
}

/// Discovers configured engine remotes that are not yet registered in `accounts.json`.
pub fn discover_untracked_remotes(
    existing: &[CloudAccount],
    remotes_with_types: &[(String, String)],
    mount_root: &str,
) -> Vec<CloudAccount> {
    let mut known_remotes: HashSet<String> = existing
        .iter()
        .map(|a| a.remote_name.to_ascii_lowercase())
        .collect();
    let mut used_targets: HashSet<String> = existing
        .iter()
        .map(|a| a.mount_target.clone())
        .collect();

    let mut used_slots: HashSet<char> = existing
        .iter()
        .enumerate()
        .map(|(i, a)| a.drive_letter(i))
        .collect();
    let mut discovered = Vec::new();
    for (remote_name, backend_type) in remotes_with_types {
        if security::validate_remote_name(remote_name).is_err() {
            continue;
        }
        if !known_remotes.insert(remote_name.to_ascii_lowercase()) {
            continue;
        }
        let provider = CloudProvider::from_backend_type(backend_type);
        let display_name = remote_name.clone();
        let mount_target =
            default_mount_target(&provider, &display_name, mount_root, &used_targets);
        used_targets.insert(mount_target.clone());
        let slot = ('A'..='Z').find(|c| !used_slots.contains(c)).unwrap_or('Z');
        used_slots.insert(slot);
        discovered.push(CloudAccount {
            id: Uuid::new_v4(),
            provider,
            remote_name: remote_name.clone(),
            display_name,
            mount_target,
            drive_slot: Some(slot),
            auto_mount: false,
            vfs_cache_max_gb: default_cache_gb(),
            created_at: Utc::now(),
        });
    }
    discovered
}

/// Custom Google Cloud OAuth Console Desktop App credentials persisted strictly outside Git (`0600`).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, Default)]
pub struct GoogleOAuthConfig {
    pub client_id: String,
    pub client_secret: String,
    #[serde(default)]
    pub project_id: Option<String>,
    #[serde(default)]
    pub account_hint: Option<String>,
}

impl GoogleOAuthConfig {
    /// Returns `true` when both non-empty `client_id` and `client_secret` are configured.
    pub fn is_configured(&self) -> bool {
        !self.client_id.trim().is_empty() && !self.client_secret.trim().is_empty()
    }

    /// Returns a safely truncated `client_id` preview for UI display (never exposes `client_secret`).
    pub fn masked_client_id(&self) -> String {
        let trimmed = self.client_id.trim();
        let chars: Vec<char> = trimmed.chars().collect();
        if chars.len() <= 40 {
            trimmed.to_string()
        } else {
            let prefix: String = chars.iter().take(10).collect();
            let suffix: String = chars[chars.len() - 26..].iter().collect();
            format!("{prefix}...{suffix}")
        }
    }

    /// Validates both `client_id` and `client_secret` formats before persistence or RC injection.
    pub fn validate(&self) -> Result<(), String> {
        let id = self.client_id.trim();
        let sec = self.client_secret.trim();
        if id.is_empty() && sec.is_empty() {
            return Ok(());
        }
        if id.is_empty() || sec.is_empty() {
            return Err(
                "Both Google OAuth Client ID and Client Secret are required (or clear both)."
                    .to_string(),
            );
        }
        if id.len() > 256 || sec.len() > 256 {
            return Err("Google OAuth Client ID/Secret exceeds 256 characters.".to_string());
        }
        if id.chars().any(|c| c.is_whitespace() || c.is_control())
            || sec.chars().any(|c| c.is_whitespace() || c.is_control())
        {
            return Err(
                "Google OAuth Client ID and Client Secret cannot contain spaces or control characters."
                    .to_string(),
            );
        }
        Ok(())
    }
}

/// Parses a Google Cloud Console downloaded OAuth Client JSON (`installed`, `web`, or flat format).
pub fn parse_google_oauth_client_json(raw: &str) -> Result<GoogleOAuthConfig, String> {
    if raw.len() > 65_536 {
        return Err("OAuth JSON file exceeds 64 KB limit.".to_string());
    }
    let val: serde_json::Value =
        serde_json::from_str(raw.trim()).map_err(|e| format!("Invalid OAuth JSON file: {e}"))?;
    let root = val
        .as_object()
        .ok_or_else(|| "OAuth JSON root must be a JSON object.".to_string())?;

    let container = root
        .get("installed")
        .and_then(|v| v.as_object())
        .or_else(|| root.get("web").and_then(|v| v.as_object()))
        .unwrap_or(root);

    let client_id = container
        .get("client_id")
        .and_then(|v| v.as_str())
        .map(str::trim)
        .unwrap_or("")
        .to_string();
    let client_secret = container
        .get("client_secret")
        .and_then(|v| v.as_str())
        .map(str::trim)
        .unwrap_or("")
        .to_string();
    let project_id = container
        .get("project_id")
        .and_then(|v| v.as_str())
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(ToString::to_string);

    let cfg = GoogleOAuthConfig {
        client_id,
        client_secret,
        project_id,
        account_hint: None,
    };
    cfg.validate()?;
    if !cfg.is_configured() {
        return Err(
            "OAuth JSON is missing required \"client_id\" and \"client_secret\" fields. Ensure you created a Desktop App OAuth Client ID in Google Cloud Console."
                .to_string(),
        );
    }
    Ok(cfg)
}

fn config_file_path(filename: &str) -> Option<PathBuf> {
    ProjectDirs::from("", "", "linux-cloud-drive").map(|dirs| dirs.config_dir().join(filename))
}

fn legacy_config_file_path(filename: &str) -> Option<PathBuf> {
    ProjectDirs::from("", "", "hermes-drive").map(|dirs| dirs.config_dir().join(filename))
}

fn accounts_save_lock() -> &'static tokio::sync::Mutex<u64> {
    static LOCK: OnceLock<tokio::sync::Mutex<u64>> = OnceLock::new();
    LOCK.get_or_init(|| tokio::sync::Mutex::new(0))
}

fn settings_save_lock() -> &'static tokio::sync::Mutex<u64> {
    static LOCK: OnceLock<tokio::sync::Mutex<u64>> = OnceLock::new();
    LOCK.get_or_init(|| tokio::sync::Mutex::new(0))
}

fn oauth_save_lock() -> &'static tokio::sync::Mutex<u64> {
    static LOCK: OnceLock<tokio::sync::Mutex<u64>> = OnceLock::new();
    LOCK.get_or_init(|| tokio::sync::Mutex::new(0))
}

/// Loads saved cloud accounts from `~/.config/linux-cloud-drive/accounts.json` (with read-only legacy fallback).
pub fn load_accounts_sync() -> Result<Vec<CloudAccount>, String> {
    let Some(path) = config_file_path("accounts.json") else {
        return Err("Unable to determine configuration directory.".to_string());
    };
    let bytes = match std::fs::read(&path) {
        Ok(b) => b,
        Err(err) if err.kind() == std::io::ErrorKind::NotFound => {
            if let Some(legacy) = legacy_config_file_path("accounts.json") {
                match std::fs::read(&legacy) {
                    Ok(b) => b,
                    Err(e2) if e2.kind() == std::io::ErrorKind::NotFound => return Ok(Vec::new()),
                    Err(e2) => return Err(format!("Failed to read {}: {e2}", legacy.display())),
                }
            } else {
                return Ok(Vec::new());
            }
        }
        Err(err) => return Err(format!("Failed to read {}: {err}", path.display())),
    };
    let mut accounts: Vec<CloudAccount> = serde_json::from_slice(&bytes)
        .map_err(|err| format!("Invalid JSON in {}: {err}", path.display()))?;
    ensure_drive_slots(&mut accounts);
    Ok(accounts)
}

/// Atomically persists cloud accounts in monotonic `seq` order.
pub async fn save_accounts(seq: u64, accounts: Vec<CloudAccount>) -> Result<(), String> {
    let mut last_seq = accounts_save_lock().lock().await;
    if seq <= *last_seq {
        return Ok(());
    }
    let path = config_file_path("accounts.json")
        .ok_or_else(|| "Unable to determine configuration directory.".to_string())?;
    write_json_atomic(&path, &accounts).await?;
    *last_seq = seq;
    Ok(())
}

/// Loads global preferences from `~/.config/linux-cloud-drive/settings.json` (with read-only legacy fallback).
pub fn load_settings_sync() -> AppSettings {
    let Some(path) = config_file_path("settings.json") else {
        return AppSettings::default();
    };
    let bytes = match std::fs::read(&path) {
        Ok(b) => b,
        Err(_) => {
            let Some(legacy) = legacy_config_file_path("settings.json") else {
                return AppSettings::default();
            };
            let Ok(b) = std::fs::read(&legacy) else {
                return AppSettings::default();
            };
            b
        }
    };
    serde_json::from_slice(&bytes).unwrap_or_default()
}

/// Atomically persists global preferences in monotonic `seq` order.
pub async fn save_settings(seq: u64, settings: AppSettings) -> Result<(), String> {
    let mut last_seq = settings_save_lock().lock().await;
    if seq <= *last_seq {
        return Ok(());
    }
    let path = config_file_path("settings.json")
        .ok_or_else(|| "Unable to determine configuration directory.".to_string())?;
    write_json_atomic(&path, &settings).await?;
    *last_seq = seq;
    Ok(())
}

/// Loads custom Google Cloud OAuth Console config from env vars or `~/.config/linux-cloud-drive/google-oauth.json`.
pub fn load_google_oauth_sync() -> GoogleOAuthConfig {
    if let (Ok(id), Ok(sec)) = (
        std::env::var("LINUX_CLOUD_DRIVE_GOOGLE_CLIENT_ID"),
        std::env::var("LINUX_CLOUD_DRIVE_GOOGLE_CLIENT_SECRET"),
    ) {
        let cfg = GoogleOAuthConfig {
            client_id: id.trim().to_string(),
            client_secret: sec.trim().to_string(),
            project_id: None,
            account_hint: None,
        };
        if cfg.validate().is_ok() && cfg.is_configured() {
            return cfg;
        }
    }

    let Some(path) = config_file_path("google-oauth.json") else {
        return GoogleOAuthConfig::default();
    };
    let Ok(bytes) = std::fs::read(&path) else {
        return GoogleOAuthConfig::default();
    };
    let parsed: GoogleOAuthConfig = serde_json::from_slice(&bytes).unwrap_or_default();
    if parsed.validate().is_ok() {
        parsed
    } else {
        GoogleOAuthConfig::default()
    }
}

/// Atomically persists (with `0600` mode on Unix) or removes `~/.config/linux-cloud-drive/google-oauth.json`.
pub async fn save_google_oauth(seq: u64, cfg: GoogleOAuthConfig) -> Result<(), String> {
    cfg.validate()?;
    let mut last_seq = oauth_save_lock().lock().await;
    if seq <= *last_seq {
        return Ok(());
    }
    let path = config_file_path("google-oauth.json")
        .ok_or_else(|| "Unable to determine configuration directory.".to_string())?;

    if !cfg.is_configured() {
        match tokio::fs::remove_file(&path).await {
            Ok(()) => {}
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => {}
            Err(e) => return Err(format!("Failed to clear Google OAuth config: {e}")),
        }
        *last_seq = seq;
        return Ok(());
    }

    let normalized = GoogleOAuthConfig {
        client_id: cfg.client_id.trim().to_string(),
        client_secret: cfg.client_secret.trim().to_string(),
        project_id: cfg
            .project_id
            .as_deref()
            .map(str::trim)
            .filter(|v| !v.is_empty())
            .map(ToString::to_string),
        account_hint: cfg
            .account_hint
            .as_deref()
            .map(str::trim)
            .filter(|v| !v.is_empty())
            .map(ToString::to_string),
    };
    write_secret_json_atomic(path, normalized).await?;
    *last_seq = seq;
    Ok(())
}

async fn write_secret_json_atomic<T: Serialize + Send + 'static>(
    path: PathBuf,
    value: T,
) -> Result<(), String> {
    let data = serde_json::to_vec_pretty(&value)
        .map_err(|e| format!("Failed to serialize secret configuration: {e}"))?;
    tokio::task::spawn_blocking(move || -> Result<(), String> {
        use std::io::Write;
        if let Some(parent) = path.parent() {
            if !parent.exists() {
                #[cfg(unix)]
                {
                    use std::os::unix::fs::DirBuilderExt;
                    std::fs::DirBuilder::new()
                        .recursive(true)
                        .mode(0o700)
                        .create(parent)
                        .map_err(|e| format!("Failed to create config directory: {e}"))?;
                }
                #[cfg(not(unix))]
                {
                    std::fs::create_dir_all(parent)
                        .map_err(|e| format!("Failed to create config directory: {e}"))?;
                }
            }
        }
        let tmp_path = path.with_extension("json.tmp");
        let mut opts = std::fs::OpenOptions::new();
        opts.write(true).create(true).truncate(true);
        #[cfg(unix)]
        {
            use std::os::unix::fs::OpenOptionsExt;
            opts.mode(0o600);
        }
        let mut file = opts
            .open(&tmp_path)
            .map_err(|e| format!("Failed to create temporary OAuth file: {e}"))?;
        file.write_all(&data)
            .map_err(|e| format!("Failed to write OAuth config: {e}"))?;
        file.flush()
            .map_err(|e| format!("Failed to flush OAuth config: {e}"))?;
        file.sync_all()
            .map_err(|e| format!("Failed to sync OAuth config: {e}"))?;
        drop(file);
        std::fs::rename(&tmp_path, &path)
            .map_err(|e| format!("Failed to save {}: {e}", path.display()))?;
        Ok(())
    })
    .await
    .map_err(|e| format!("OAuth config save task panicked: {e}"))?
}

/// Atomically writes sensitive/per-user files with `0600` permissions on Unix (`0700` dir when created).
pub(crate) async fn write_bytes_private_atomic(path: PathBuf, data: Vec<u8>) -> Result<(), String> {
    tokio::task::spawn_blocking(move || {
        use std::io::Write;
        if let Some(parent) = path.parent() {
            if !parent.exists() {
                #[cfg(unix)]
                {
                    use std::os::unix::fs::DirBuilderExt;
                    let mut builder = std::fs::DirBuilder::new();
                    builder.recursive(true).mode(0o700);
                    builder
                        .create(parent)
                        .map_err(|e| format!("Failed to create config directory: {e}"))?;
                }
                #[cfg(not(unix))]
                {
                    std::fs::create_dir_all(parent)
                        .map_err(|e| format!("Failed to create config directory: {e}"))?;
                }
            }
        }
        let tmp_path = path.with_extension("json.tmp");
        let mut opts = std::fs::OpenOptions::new();
        opts.write(true).create(true).truncate(true);
        #[cfg(unix)]
        {
            use std::os::unix::fs::OpenOptionsExt;
            opts.mode(0o600);
        }
        let mut file = opts
            .open(&tmp_path)
            .map_err(|e| format!("Failed to create temporary config file: {e}"))?;
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            let _ = std::fs::set_permissions(&tmp_path, std::fs::Permissions::from_mode(0o600));
        }
        file.write_all(&data)
            .map_err(|e| format!("Failed to write temporary config file: {e}"))?;
        file.flush()
            .map_err(|e| format!("Failed to flush temporary config file: {e}"))?;
        file.sync_all()
            .map_err(|e| format!("Failed to sync temporary config file: {e}"))?;
        drop(file);
        std::fs::rename(&tmp_path, &path)
            .map_err(|e| format!("Failed to save {}: {e}", path.display()))?;
        Ok(())
    })
    .await
    .map_err(|e| format!("Config save task panicked: {e}"))?
}

async fn write_json_atomic<T: Serialize>(path: &std::path::Path, value: &T) -> Result<(), String> {
    let data = serde_json::to_vec_pretty(value)
        .map_err(|e| format!("Failed to serialize configuration: {e}"))?;
    write_bytes_private_atomic(path.to_path_buf(), data).await
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn groups_mount_targets_by_cloud_provider_without_collisions() {
        let mut used = HashSet::new();
        let p1 = default_mount_target(&CloudProvider::GoogleDrive, "Kerja", "/home/u/CloudDrives", &used);
        used.insert(p1.clone());
        let p2 = default_mount_target(&CloudProvider::GoogleDrive, "Kerja", "/home/u/CloudDrives", &used);
        used.insert(p2.clone());
        let p3 = default_mount_target(&CloudProvider::TeraBoxWebDav, "Arsip", "/home/u/CloudDrives", &used);

        assert!(p1.contains("Google Drive"));
        assert_ne!(p1, p2);
        assert!(p2.ends_with("Kerja-2"));
        assert!(p3.contains("TeraBox"));
    }

    #[test]
    fn roundtrips_accounts_and_discovers_untracked_remotes() {
        let existing = vec![CloudAccount {
            id: Uuid::new_v4(),
            provider: CloudProvider::GoogleDrive,
            remote_name: "goog".to_string(),
            display_name: "GDrive Utama".to_string(),
            mount_target: "/home/u/CloudDrives/Google Drive/GDrive Utama".to_string(),
            drive_slot: Some('A'),
            auto_mount: true,
            vfs_cache_max_gb: 10,
            created_at: Utc::now(),
        }];
        let json = serde_json::to_string(&existing).expect("serialize");
        let parsed: Vec<CloudAccount> = serde_json::from_str(&json).expect("deserialize");
        assert_eq!(parsed.len(), 1);
        assert_eq!(parsed[0].provider, CloudProvider::GoogleDrive);

        let remotes = vec![
            ("goog".to_string(), "drive".to_string()),
            ("work_onedrive".to_string(), "onedrive".to_string()),
            ("--bad".to_string(), "webdav".to_string()),
        ];
        let new_accounts = discover_untracked_remotes(&parsed, &remotes, "/home/u/CloudDrives");
        assert_eq!(new_accounts.len(), 1);
        assert_eq!(new_accounts[0].remote_name, "work_onedrive");
        assert_eq!(new_accounts[0].provider, CloudProvider::OneDrive);
    }

    #[test]
    fn parses_google_oauth_client_json_installed_and_web_formats() {
        let secret_prefix = "GOCSPX";
        let installed_id = format!("{}-{}", "123456789012", "abcdefghijklmnop.apps.googleusercontent.com");
        let installed_secret = format!("{secret_prefix}-fake-test-only-value");
        let installed = format!(
            r#"{{"installed":{{"client_id":"{installed_id}","project_id":"linux-cloud-drive-demo","client_secret":"{installed_secret}"}}}}"#
        );
        let parsed = parse_google_oauth_client_json(&installed).expect("installed json");
        assert_eq!(parsed.client_id, installed_id);
        assert_eq!(parsed.project_id.as_deref(), Some("linux-cloud-drive-demo"));
        assert!(parsed.is_configured());
        assert!(parsed.masked_client_id().starts_with("1234567890..."));
        assert!(parsed.masked_client_id().ends_with("apps.googleusercontent.com"));

        let web_id = format!("{}-{}", "999999999999", "zyxw.apps.googleusercontent.com");
        let web_secret = format!("{secret_prefix}-exampleFakeWebSecret02");
        let web = format!(r#"{{"web":{{"client_id":"{web_id}","client_secret":"{web_secret}"}}}}"#);
        let parsed_web = parse_google_oauth_client_json(&web).expect("web json");
        assert_eq!(parsed_web.client_id, web_id);
        assert_eq!(parsed_web.project_id, None);
    }

    #[cfg(unix)]
    #[tokio::test]
    async fn private_atomic_write_enforces_0600_permissions() {
        use std::os::unix::fs::PermissionsExt;
        let dir = std::env::temp_dir().join(format!("lcd-perm-test-{}", Uuid::new_v4()));
        let target = dir.join("accounts.json");
        write_bytes_private_atomic(target.clone(), b"{}".to_vec())
            .await
            .expect("private write should succeed");
        let mode = std::fs::metadata(&target).expect("metadata").permissions().mode() & 0o777;
        assert_eq!(mode, 0o600);
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn rejects_invalid_or_oversized_google_oauth_inputs() {
        let missing_secret = r#"{"installed":{"client_id":"123.apps.googleusercontent.com"}}"#;
        assert!(parse_google_oauth_client_json(missing_secret).is_err());

        let with_whitespace = GoogleOAuthConfig {
            client_id: "bad id with spaces".to_string(),
            client_secret: "secret".to_string(),
            project_id: None,
            account_hint: None,
        };
        assert!(with_whitespace.validate().is_err());

        let huge = "a".repeat(65_537);
        assert!(parse_google_oauth_client_json(&huge).is_err());
    }

    #[test]
    fn assigns_sequential_drive_slots_and_formats_explorer_titles() {
        let mut accounts = vec![
            CloudAccount {
                id: Uuid::new_v4(),
                provider: CloudProvider::GoogleDrive,
                remote_name: "a_gdrive".to_string(),
                display_name: "A".to_string(),
                mount_target: "/tmp/a".to_string(),
                drive_slot: None,
                auto_mount: true,
                vfs_cache_max_gb: 10,
                created_at: Utc::now(),
            },
            CloudAccount {
                id: Uuid::new_v4(),
                provider: CloudProvider::GoogleDrive,
                remote_name: "b_gdrive".to_string(),
                display_name: "B".to_string(),
                mount_target: "/tmp/b".to_string(),
                drive_slot: None,
                auto_mount: true,
                vfs_cache_max_gb: 10,
                created_at: Utc::now(),
            },
            CloudAccount {
                id: Uuid::new_v4(),
                provider: CloudProvider::OneDrive,
                remote_name: "c_onedrive".to_string(),
                display_name: "C".to_string(),
                mount_target: "/tmp/c".to_string(),
                drive_slot: None,
                auto_mount: true,
                vfs_cache_max_gb: 10,
                created_at: Utc::now(),
            },
            CloudAccount {
                id: Uuid::new_v4(),
                provider: CloudProvider::GoogleDrive,
                remote_name: "my_google_drive".to_string(),
                display_name: "My Google Drive".to_string(),
                mount_target: "/tmp/d".to_string(),
                drive_slot: None,
                auto_mount: true,
                vfs_cache_max_gb: 10,
                created_at: Utc::now(),
            },
        ];
        assert!(ensure_drive_slots(&mut accounts));
        assert_eq!(accounts[0].explorer_title(0), "A Google Drive (A)");
        assert_eq!(accounts[1].explorer_title(1), "B Google Drive (B)");
        assert_eq!(accounts[2].explorer_title(2), "C OneDrive (C)");
        assert_eq!(accounts[3].explorer_title(3), "My Google Drive Google Drive (D)");
        assert_eq!(next_available_drive_slot(&accounts), 'E');
    }
}

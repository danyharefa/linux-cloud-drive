//! Security validation, path canonicalization, and log secret redaction helpers.

use std::path::Path;

/// Validates an engine remote name against a strict allowlist so flags or paths cannot be injected.
pub fn validate_remote_name(name: &str) -> Result<(), String> {
    let trimmed = name.trim();
    if trimmed.is_empty() {
        return Err("Remote name cannot be empty.".to_string());
    }
    if trimmed.len() > 48 {
        return Err("Remote name must be at most 48 characters.".to_string());
    }
    if trimmed.starts_with('-') {
        return Err("Remote name cannot start with '-'.".to_string());
    }
    if !trimmed
        .chars()
        .all(|c| c.is_ascii_alphanumeric() || c == '_' || c == '-')
    {
        return Err(
            "Remote name may only contain ASCII letters, digits, '-' or '_'.".to_string(),
        );
    }
    Ok(())
}

/// Converts a human display name into a safe engine remote slug.
pub fn sanitize_remote_slug(display_name: &str, fallback_prefix: &str) -> String {
    let mut out = String::new();
    let mut prev_sep = false;
    for ch in display_name.trim().chars() {
        if ch.is_ascii_alphanumeric() {
            out.push(ch.to_ascii_lowercase());
            prev_sep = false;
        } else if !prev_sep && !out.is_empty() {
            out.push('_');
            prev_sep = true;
        }
    }
    while out.ends_with('_') {
        out.pop();
    }
    if out.is_empty() || out.starts_with('-') {
        let clean_prefix: String = fallback_prefix
            .chars()
            .filter(|c| c.is_ascii_alphanumeric() || *c == '_')
            .collect();
        if clean_prefix.is_empty() {
            "cloud_drive".to_string()
        } else {
            clean_prefix
        }
    } else if out.len() > 40 {
        out[..40].trim_end_matches('_').to_string()
    } else {
        out
    }
}

/// Validates an HTTP or HTTPS endpoint URL (rejects control characters, whitespace, and non-HTTP schemes).
pub fn validate_http_url(raw: &str) -> Result<(), String> {
    let trimmed = raw.trim();
    if trimmed.is_empty() {
        return Err("URL cannot be empty.".to_string());
    }
    if trimmed.chars().any(|c| c.is_control() || c.is_whitespace()) {
        return Err("URL cannot contain whitespace or control characters.".to_string());
    }
    let rest = trimmed
        .strip_prefix("https://")
        .or_else(|| trimmed.strip_prefix("http://"))
        .ok_or_else(|| "URL must start with https:// or http://.".to_string())?;
    let host = rest.split('/').next().unwrap_or("");
    if host.is_empty() || host.starts_with('.') {
        return Err("URL must include a valid host name or IP address.".to_string());
    }
    Ok(())
}

/// Validates whether `raw` looks like a Windows drive letter mount target (`G:` or `G:\`).
pub fn is_windows_drive_letter(raw: &str) -> bool {
    let trimmed = raw.trim();
    let bytes = trimmed.as_bytes();
    match bytes {
        [letter, b':'] => letter.is_ascii_alphabetic(),
        [letter, b':', b'\\'] => letter.is_ascii_alphabetic(),
        _ => false,
    }
}

/// Validates a local mount path before starting `engine mount`.
pub fn validate_mount_path(mount_point: &str) -> Result<(), String> {
    let trimmed = mount_point.trim();
    if trimmed.is_empty() {
        return Err("Mount folder cannot be empty.".to_string());
    }
    if trimmed.contains('\0') {
        return Err("Mount folder contains an invalid null character.".to_string());
    }
    if trimmed.starts_with('-') {
        return Err("Mount folder cannot start with '-'.".to_string());
    }

    if is_windows_drive_letter(trimmed) {
        #[cfg(target_os = "windows")]
        {
            return Ok(());
        }
        #[cfg(not(target_os = "windows"))]
        {
            return Err(
                "Windows drive letters (like G:) are only supported on Windows. Use a local folder path on Linux."
                    .to_string(),
            );
        }
    }

    let path = Path::new(trimmed);
    match std::fs::symlink_metadata(path) {
        Ok(meta) => {
            if meta.file_type().is_symlink() {
                return Err(format!(
                    "Mount path '{trimmed}' cannot be a symbolic link."
                ));
            }
            if !meta.is_dir() {
                return Err(format!(
                    "Mount path '{trimmed}' already exists and is not a folder."
                ));
            }
            let mut entries = std::fs::read_dir(path)
                .map_err(|e| format!("Cannot inspect mount folder '{trimmed}': {e}"))?;
            if entries.next().is_some() {
                return Err(format!(
                    "Mount folder '{trimmed}' is not empty. Choose an empty folder so existing local files are not hidden."
                ));
            }
            Ok(())
        }
        Err(err) if err.kind() == std::io::ErrorKind::NotFound => Ok(()),
        Err(err) => Err(format!("Cannot inspect mount path '{trimmed}': {err}")),
    }
}

/// Redacts common credential patterns (Basic/Bearer headers, passwords, secrets, tokens) from logs.
pub fn redact_secrets(input: &str) -> String {
    let mut out = input.to_string();

    for scheme in ["Basic ", "Bearer "] {
        let mut idx = 0usize;
        while let Some(pos) = out[idx..].find(scheme) {
            let start = idx + pos + scheme.len();
            let rest = &out[start..];
            let end_rel = rest
                .find(|c: char| c.is_whitespace() || c == '"' || c == '\'' || c == ',')
                .unwrap_or(rest.len());
            if end_rel > 0 {
                out.replace_range(start..start + end_rel, "[REDACTED]");
                idx = start + "[REDACTED]".len();
            } else {
                idx = start;
            }
        }
    }

    // Redact Google OAuth client secrets matching GOCSPX-...
    let mut g_idx = 0usize;
    while let Some(pos) = out[g_idx..].find("GOCSPX-") {
        let start = g_idx + pos;
        let rest = &out[start..];
        let end_rel = rest
            .find(|c: char| c.is_whitespace() || c == '"' || c == '\'' || c == ',' || c == '&' || c == '}')
            .unwrap_or(rest.len());
        if end_rel > "GOCSPX-".len() {
            out.replace_range(start..start + end_rel, "[REDACTED]");
            g_idx = start + "[REDACTED]".len();
        } else {
            g_idx = start + "GOCSPX-".len();
        }
    }

    for key in [
        "secret_access_key",
        "client_secret",
        "access_token",
        "refresh_token",
        "rc_pass",
        "rc-pass",
        "password",
        "pass",
        "token",
        "secret",
    ] {
        out = redact_key_value_case_insensitive(&out, key);
    }

    out
}

fn redact_key_value_case_insensitive(input: &str, key: &str) -> String {
    let lower = input.to_ascii_lowercase();
    let mut result = String::with_capacity(input.len());
    let mut cursor = 0usize;

    while let Some(rel) = lower[cursor..].find(key) {
        let key_start = cursor + rel;
        let boundary_ok = key_start == 0
            || !lower.as_bytes()[key_start - 1].is_ascii_alphanumeric()
                && lower.as_bytes()[key_start - 1] != b'_';
        let after_key = key_start + key.len();
        if !boundary_ok {
            result.push_str(&input[cursor..after_key]);
            cursor = after_key;
            continue;
        }

        let mut sep = after_key;
        let bytes = lower.as_bytes();
        while sep < bytes.len() && (bytes[sep] == b' ' || bytes[sep] == b'"' || bytes[sep] == b'\'')
        {
            sep += 1;
        }
        if sep < bytes.len() && (bytes[sep] == b'=' || bytes[sep] == b':') {
            sep += 1;
            while sep < bytes.len() && bytes[sep] == b' ' {
                sep += 1;
            }
            if sep < bytes.len() && (bytes[sep] == b'"' || bytes[sep] == b'\'') {
                let quote = bytes[sep];
                sep += 1;
                result.push_str(&input[cursor..sep]);
                let val_end = input[sep..]
                    .find(|c: char| c as u8 == quote || c == '\n')
                    .map(|p| sep + p)
                    .unwrap_or(input.len());
                result.push_str("[REDACTED]");
                cursor = val_end;
            } else {
                result.push_str(&input[cursor..sep]);
                let val_end = input[sep..]
                    .find(|c: char| c.is_whitespace() || c == ',' || c == '&' || c == '}')
                    .map(|p| sep + p)
                    .unwrap_or(input.len());
                result.push_str("[REDACTED]");
                cursor = val_end;
            }
        } else {
            result.push_str(&input[cursor..after_key]);
            cursor = after_key;
        }
    }
    result.push_str(&input[cursor..]);
    result
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::path::PathBuf;
    use std::time::{SystemTime, UNIX_EPOCH};

    fn unique_temp_dir(label: &str) -> PathBuf {
        let nanos = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .expect("clock")
            .as_nanos();
        let dir = std::env::temp_dir().join(format!("lcd_sec_{label}_{nanos}"));
        std::fs::create_dir_all(&dir).expect("create temp dir");
        dir
    }

    #[test]
    fn validates_remote_names_strictly() {
        assert!(validate_remote_name("gdrive_work").is_ok());
        assert!(validate_remote_name("OneDrive-1").is_ok());
        assert!(validate_remote_name("").is_err());
        assert!(validate_remote_name("--config=/etc/passwd").is_err());
        assert!(validate_remote_name("bad:remote").is_err());
        assert!(validate_remote_name("../escape").is_err());
        assert!(validate_remote_name("has space").is_err());
    }

    #[test]
    fn sanitizes_slug_and_validates_urls() {
        assert_eq!(sanitize_remote_slug("GDrive Kerja!", "gdrive"), "gdrive_kerja");
        assert_eq!(sanitize_remote_slug("---", "webdav"), "webdav");
        assert!(validate_http_url("http://127.0.0.1:5244/dav").is_ok());
        assert!(validate_http_url("https://cloud.example.com/remote.php/dav").is_ok());
        assert!(validate_http_url("file:///etc/passwd").is_err());
        assert!(validate_http_url("https://evil.com/path with space").is_err());
    }

    #[test]
    fn validates_mount_paths_and_rejects_non_empty_dirs() {
        let base = unique_temp_dir("mount");
        let empty = base.join("empty");
        std::fs::create_dir_all(&empty).expect("mkdir empty");
        assert!(validate_mount_path(empty.to_str().unwrap()).is_ok());

        let populated = base.join("populated");
        std::fs::create_dir_all(&populated).expect("mkdir populated");
        std::fs::write(populated.join("existing.txt"), b"data").expect("write");
        assert!(validate_mount_path(populated.to_str().unwrap()).is_err());
        assert!(validate_mount_path("-flag").is_err());

        let _ = std::fs::remove_dir_all(&base);
    }

    #[test]
    fn redacts_secrets_in_logs() {
        let prefix = "GOCSPX";
        let fake_json_secret = format!("{prefix}-exampleFakeToken99");
        let fake_standalone = format!("{prefix}-standaloneSecret01");
        let raw = format!(
            r#"POST 127.0.0.1 Authorization: Basic dGVzdDpzZWNyZXQ= {{"pass":"SuperSecret99","client_secret":"{fake_json_secret}","rc-pass":abc123,"user":"alice"}} {fake_standalone}"#
        );
        let clean = redact_secrets(&raw);
        assert!(!clean.contains("dGVzdDpzZWNyZXQ="));
        assert!(!clean.contains("SuperSecret99"));
        assert!(!clean.contains(&fake_json_secret));
        assert!(!clean.contains(&fake_standalone));
        assert!(!clean.contains("abc123"));
        assert!(clean.contains("alice"));
    }
}

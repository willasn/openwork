use serde_json::Value;

use crate::error::AppResult;

const PREFIX: &str = "owsec:v1:";

pub fn is_sealed(value: &str) -> bool {
    value.starts_with(PREFIX)
}

pub fn seal(plain: &str) -> AppResult<String> {
    if plain.trim().is_empty() || is_sealed(plain) {
        return Ok(plain.to_string());
    }
    platform::seal(plain)
}

pub fn open(value: &str) -> AppResult<String> {
    if !is_sealed(value) {
        return Ok(value.to_string());
    }
    platform::open(value)
}

pub fn open_or_original(value: &str) -> String {
    if !is_sealed(value) {
        return value.to_string();
    }
    match open(value) {
        Ok(text) => text,
        Err(error) => {
            eprintln!("[openwork] failed to decrypt stored credential: {error}");
            String::new()
        }
    }
}

fn seal_field(value: &mut Value, key: &str) {
    let Some(slot) = value.get_mut(key) else {
        return;
    };
    let Some(plain) = slot.as_str() else {
        return;
    };
    if plain.trim().is_empty() || is_sealed(plain) {
        return;
    }
    match seal(plain) {
        Ok(sealed) => *slot = Value::String(sealed),
        Err(error) => eprintln!("[openwork] failed to encrypt credential field {key}: {error}"),
    }
}

fn open_field(value: &mut Value, key: &str) {
    let Some(slot) = value.get_mut(key) else {
        return;
    };
    let Some(stored) = slot.as_str() else {
        return;
    };
    if !is_sealed(stored) {
        return;
    }
    let opened = open_or_original(stored);
    *slot = Value::String(opened);
}

fn transform_secret_map(parent: &mut Value, key: &str, seal_mode: bool) {
    let Some(map) = parent.get_mut(key).and_then(Value::as_object_mut) else {
        return;
    };
    for (_, entry) in map.iter_mut() {
        let Some(text) = entry.as_str() else {
            continue;
        };
        if seal_mode {
            if text.trim().is_empty() || is_sealed(text) {
                continue;
            }
            match seal(text) {
                Ok(sealed) => *entry = Value::String(sealed),
                Err(error) => {
                    eprintln!("[openwork] failed to encrypt credential value: {error}");
                }
            }
        } else if is_sealed(text) {
            *entry = Value::String(open_or_original(text));
        }
    }
}

fn transform_models(value: &mut Value, seal_mode: bool) {
    for key in ["providers", "mediaProviders"] {
        let Some(providers) = value.get_mut(key).and_then(Value::as_array_mut) else {
            continue;
        };
        for provider in providers {
            if seal_mode {
                seal_field(provider, "apiKey");
            } else {
                open_field(provider, "apiKey");
            }
        }
    }
}

fn transform_mcp(value: &mut Value, seal_mode: bool) {
    let Some(servers) = value.get_mut("servers").and_then(Value::as_array_mut) else {
        return;
    };
    for server in servers {
        transform_secret_map(server, "env", seal_mode);
        transform_secret_map(server, "headers", seal_mode);
    }
}

pub fn transform_config_value(file: &str, value: &mut Value, seal_mode: bool) {
    match file {
        "models.json" => transform_models(value, seal_mode),
        "mcp.json" => transform_mcp(value, seal_mode),
        "git_sync.json" | "github_sync.json" => {
            if seal_mode {
                seal_field(value, "password");
            } else {
                open_field(value, "password");
            }
        }
        _ => {}
    }
}

#[cfg(windows)]
mod platform {
    use base64::Engine;
    use windows_sys::Win32::Foundation::LocalFree;
    use windows_sys::Win32::Security::Cryptography::{
        CRYPT_INTEGER_BLOB, CRYPTPROTECT_UI_FORBIDDEN, CryptProtectData, CryptUnprotectData,
    };

    use super::PREFIX;
    use crate::error::{AppError, AppResult};

    fn protect(data: &[u8]) -> Result<Vec<u8>, String> {
        unsafe {
            let input = CRYPT_INTEGER_BLOB {
                cbData: data.len() as u32,
                pbData: data.as_ptr() as *mut u8,
            };
            let mut output = CRYPT_INTEGER_BLOB::default();
            let ok = CryptProtectData(
                &input,
                std::ptr::null(),
                std::ptr::null(),
                std::ptr::null(),
                std::ptr::null(),
                CRYPTPROTECT_UI_FORBIDDEN,
                &mut output,
            );
            if ok == 0 {
                return Err(format!(
                    "Windows DPAPI 加密失败（{}）",
                    std::io::Error::last_os_error()
                ));
            }
            let bytes =
                std::slice::from_raw_parts(output.pbData, output.cbData as usize).to_vec();
            LocalFree(output.pbData as *mut core::ffi::c_void);
            Ok(bytes)
        }
    }

    fn unprotect(data: &[u8]) -> Result<Vec<u8>, String> {
        unsafe {
            let input = CRYPT_INTEGER_BLOB {
                cbData: data.len() as u32,
                pbData: data.as_ptr() as *mut u8,
            };
            let mut output = CRYPT_INTEGER_BLOB::default();
            let ok = CryptUnprotectData(
                &input,
                std::ptr::null_mut(),
                std::ptr::null(),
                std::ptr::null(),
                std::ptr::null(),
                CRYPTPROTECT_UI_FORBIDDEN,
                &mut output,
            );
            if ok == 0 {
                return Err(format!(
                    "Windows DPAPI 解密失败（{}）",
                    std::io::Error::last_os_error()
                ));
            }
            let bytes =
                std::slice::from_raw_parts(output.pbData, output.cbData as usize).to_vec();
            LocalFree(output.pbData as *mut core::ffi::c_void);
            Ok(bytes)
        }
    }

    pub fn seal(plain: &str) -> AppResult<String> {
        if super::is_sealed(plain) {
            return Ok(plain.to_string());
        }
        let encrypted = protect(plain.as_bytes())
            .map_err(|error| AppError::msg(format!("保存凭据失败：{error}")))?;
        let encoded = base64::engine::general_purpose::STANDARD.encode(encrypted);
        Ok(format!("{PREFIX}dpapi:{encoded}"))
    }

    pub fn open(value: &str) -> AppResult<String> {
        let body = value
            .strip_prefix(PREFIX)
            .and_then(|rest| rest.strip_prefix("dpapi:"))
            .ok_or_else(|| AppError::msg("凭据格式与当前系统不匹配，请重新填写 API Key"))?;
        let bytes = base64::engine::general_purpose::STANDARD
            .decode(body)
            .map_err(|_| AppError::msg("凭据内容损坏，请重新填写 API Key"))?;
        let plain = unprotect(&bytes)
            .map_err(|error| AppError::msg(format!("读取凭据失败：{error}")))?;
        String::from_utf8(plain)
            .map_err(|_| AppError::msg("凭据解码失败，请重新填写 API Key"))
    }

    #[cfg(test)]
    mod tests {
        use super::*;

        #[test]
        fn dpapi_roundtrip_does_not_store_plaintext() {
            let sealed = seal("sk-secret-value-123").unwrap();
            assert!(sealed.starts_with("owsec:v1:dpapi:"));
            assert!(!sealed.contains("sk-secret-value-123"));
            assert_eq!(open(&sealed).unwrap(), "sk-secret-value-123");
            assert_ne!(seal("sk-secret-value-123").unwrap(), sealed);
            assert!(seal(&sealed).unwrap() == sealed);
        }
    }
}

#[cfg(target_os = "macos")]
mod platform {
    use std::process::Command;

    use uuid::Uuid;

    use super::PREFIX;
    use crate::error::{AppError, AppResult};

    const SERVICE: &str = "com.openwork.desktop.secret";

    pub fn seal(plain: &str) -> AppResult<String> {
        let account = Uuid::new_v4().to_string();
        let output = Command::new("security")
            .args([
                "add-generic-password",
                "-U",
                "-a",
                &account,
                "-s",
                SERVICE,
                "-w",
                plain,
            ])
            .output()
            .map_err(|error| AppError::msg(format!("写入系统钥匙串失败：{error}")))?;
        if !output.status.success() {
            let detail = String::from_utf8_lossy(&output.stderr).trim().to_string();
            return Err(AppError::msg(format!("写入系统钥匙串失败：{detail}")));
        }
        Ok(format!("{PREFIX}keychain:{account}"))
    }

    pub fn open(value: &str) -> AppResult<String> {
        let account = value
            .strip_prefix(PREFIX)
            .and_then(|rest| rest.strip_prefix("keychain:"))
            .ok_or_else(|| AppError::msg("凭据格式与当前系统不匹配，请重新填写 API Key"))?;
        let output = Command::new("security")
            .args(["find-generic-password", "-a", account, "-s", SERVICE, "-w"])
            .output()
            .map_err(|error| AppError::msg(format!("读取系统钥匙串失败：{error}")))?;
        if !output.status.success() {
            return Err(AppError::msg("读取系统钥匙串失败，请重新填写 API Key"));
        }
        let text = String::from_utf8_lossy(&output.stdout);
        Ok(text.trim_end_matches(['\r', '\n']).to_string())
    }
}

#[cfg(not(any(windows, target_os = "macos")))]
mod platform {
    use crate::error::AppResult;

    pub fn seal(plain: &str) -> AppResult<String> {
        Ok(plain.to_string())
    }

    pub fn open(value: &str) -> AppResult<String> {
        Ok(value.to_string())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn transform_models_seals_and_opens_api_key() {
        let mut value = json!({
            "providers": [
                {"id": "p1", "apiKey": "sk-plain-123456"},
                {"id": "p2", "apiKey": ""}
            ]
        });
        transform_config_value("models.json", &mut value, true);
        let stored = value["providers"][0]["apiKey"].as_str().unwrap().to_string();
        assert_ne!(stored, "sk-plain-123456");
        if cfg!(windows) {
            assert!(stored.starts_with("owsec:v1:dpapi:"));
        }
        transform_config_value("models.json", &mut value, true);
        assert_eq!(
            value["providers"][0]["apiKey"].as_str().unwrap(),
            stored,
            "sealing must be idempotent"
        );
        transform_config_value("models.json", &mut value, false);
        assert_eq!(
            value["providers"][0]["apiKey"].as_str().unwrap(),
            "sk-plain-123456"
        );
        assert_eq!(value["providers"][1]["apiKey"].as_str().unwrap(), "");
    }

    #[test]
    fn transform_models_seals_media_provider_api_key() {
        let mut value = json!({
            "providers": [],
            "mediaProviders": [{"id": "m1", "apiKey": "sk-media-123456"}]
        });
        transform_config_value("models.json", &mut value, true);
        let stored = value["mediaProviders"][0]["apiKey"].as_str().unwrap().to_string();
        assert_ne!(stored, "sk-media-123456");
        transform_config_value("models.json", &mut value, false);
        assert_eq!(
            value["mediaProviders"][0]["apiKey"].as_str().unwrap(),
            "sk-media-123456"
        );
    }

    #[test]
    fn transform_mcp_and_git_secrets() {
        let mut mcp = json!({
            "servers": [
                {"id": "s1", "env": {"TOKEN": "tok-123456"}, "headers": {"Authorization": "Bearer abcdef"}}
            ]
        });
        transform_config_value("mcp.json", &mut mcp, true);
        assert_ne!(mcp["servers"][0]["env"]["TOKEN"], "tok-123456");
        assert_ne!(mcp["servers"][0]["headers"]["Authorization"], "Bearer abcdef");
        transform_config_value("mcp.json", &mut mcp, false);
        assert_eq!(mcp["servers"][0]["env"]["TOKEN"], "tok-123456");
        assert_eq!(
            mcp["servers"][0]["headers"]["Authorization"],
            "Bearer abcdef"
        );

        let mut git = json!({"username": "u", "password": "ghp-secret-123"});
        transform_config_value("git_sync.json", &mut git, true);
        assert_ne!(git["password"], "ghp-secret-123");
        transform_config_value("git_sync.json", &mut git, false);
        assert_eq!(git["password"], "ghp-secret-123");
    }
}

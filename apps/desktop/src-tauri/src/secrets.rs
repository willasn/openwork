use base64::Engine;
use serde_json::Value;

use crate::error::{AppError, AppResult};

const PREFIX: &str = "owsec:v1:";
const SYNC_PREFIX: &str = "owsec:v1:sync:";
const SYNC_AAD: &[u8] = b"openwork-sync-secret-v1";
const SYNC_SALT: &[u8] = b"openwork-git-sync-key-v1";
const SYNC_ITERATIONS: u32 = 100_000;

#[cfg(windows)]
const LOCAL_SEAL_PREFIX: &str = "owsec:v1:dpapi:";
#[cfg(target_os = "macos")]
const LOCAL_SEAL_PREFIX: &str = "owsec:v1:keychain:";
#[cfg(not(any(windows, target_os = "macos")))]
const LOCAL_SEAL_PREFIX: &str = "";

pub fn is_sealed(value: &str) -> bool {
    value.starts_with(PREFIX)
}

pub fn is_sync_sealed(value: &str) -> bool {
    value.starts_with(SYNC_PREFIX)
}

pub fn is_local_sealed(value: &str) -> bool {
    !LOCAL_SEAL_PREFIX.is_empty() && value.starts_with(LOCAL_SEAL_PREFIX)
}

/// 其它平台的本地凭据密文，当前系统无法解密。
pub fn is_foreign_sealed(value: &str) -> bool {
    is_sealed(value) && !is_sync_sealed(value) && !is_local_sealed(value)
}

fn derive_sync_key(passphrase: &str) -> [u8; 32] {
    let mut key = [0u8; 32];
    let iterations = std::num::NonZeroU32::new(SYNC_ITERATIONS).expect("non-zero iterations");
    ring::pbkdf2::derive(
        ring::pbkdf2::PBKDF2_HMAC_SHA256,
        iterations,
        SYNC_SALT,
        passphrase.as_bytes(),
        &mut key,
    );
    key
}

fn sync_nonce(key: &[u8], plain: &[u8]) -> [u8; 12] {
    let hmac_key = ring::hmac::Key::new(ring::hmac::HMAC_SHA256, key);
    let mut ctx = ring::hmac::Context::with_key(&hmac_key);
    ctx.update(SYNC_AAD);
    ctx.update(plain);
    let tag = ctx.sign();
    let mut nonce = [0u8; 12];
    nonce.copy_from_slice(&tag.as_ref()[..12]);
    nonce
}

/// 用同步口令派生密钥做确定性 AES-256-GCM 加密，同一明文在任意设备得到相同密文。
pub fn sync_seal(plain: &str, key: &[u8; 32]) -> AppResult<String> {
    if plain.trim().is_empty() {
        return Ok(String::new());
    }
    let nonce_bytes = sync_nonce(key, plain.as_bytes());
    let unbound = ring::aead::UnboundKey::new(&ring::aead::AES_256_GCM, key)
        .map_err(|_| AppError::msg("加解密密钥初始化失败"))?;
    let sealing = ring::aead::LessSafeKey::new(unbound);
    let mut in_out = plain.as_bytes().to_vec();
    sealing
        .seal_in_place_append_tag(
            ring::aead::Nonce::assume_unique_for_key(nonce_bytes),
            ring::aead::Aad::from(SYNC_AAD),
            &mut in_out,
        )
        .map_err(|_| AppError::msg("加密同步密钥失败"))?;
    let mut payload = Vec::with_capacity(12 + in_out.len());
    payload.extend_from_slice(&nonce_bytes);
    payload.extend_from_slice(&in_out);
    Ok(format!(
        "{SYNC_PREFIX}{}",
        base64::engine::general_purpose::STANDARD.encode(payload)
    ))
}

pub fn sync_open(value: &str, key: &[u8; 32]) -> AppResult<String> {
    let body = value
        .strip_prefix(SYNC_PREFIX)
        .ok_or_else(|| AppError::msg("同步密钥格式不正确"))?;
    let payload = base64::engine::general_purpose::STANDARD
        .decode(body)
        .map_err(|_| AppError::msg("同步密钥内容损坏"))?;
    if payload.len() < 12 {
        return Err(AppError::msg("同步密钥内容损坏"));
    }
    let (nonce_bytes, ciphertext) = payload.split_at(12);
    let mut nonce = [0u8; 12];
    nonce.copy_from_slice(nonce_bytes);
    let unbound = ring::aead::UnboundKey::new(&ring::aead::AES_256_GCM, key)
        .map_err(|_| AppError::msg("加解密密钥初始化失败"))?;
    let opening = ring::aead::LessSafeKey::new(unbound);
    let mut in_out = ciphertext.to_vec();
    let plain = opening
        .open_in_place(
            ring::aead::Nonce::assume_unique_for_key(nonce),
            ring::aead::Aad::from(SYNC_AAD),
            &mut in_out,
        )
        .map_err(|_| AppError::msg("加解密密钥不正确，无法解密同步的密钥"))?;
    String::from_utf8(plain.to_vec()).map_err(|_| AppError::msg("同步密钥解码失败"))
}

fn visit_secret_slots(
    file: &str,
    value: &mut Value,
    visit: &mut impl FnMut(&mut Value) -> AppResult<()>,
) -> AppResult<()> {
    match file {
        "models.json" => {
            for key in ["providers", "mediaProviders"] {
                let Some(providers) = value.get_mut(key).and_then(Value::as_array_mut) else {
                    continue;
                };
                for provider in providers {
                    if let Some(slot) = provider.get_mut("apiKey") {
                        visit(slot)?;
                    }
                }
            }
        }
        "mcp.json" => {
            let Some(servers) = value.get_mut("servers").and_then(Value::as_array_mut) else {
                return Ok(());
            };
            for server in servers {
                for key in ["env", "headers"] {
                    let Some(map) = server.get_mut(key).and_then(Value::as_object_mut) else {
                        continue;
                    };
                    for (_, slot) in map.iter_mut() {
                        visit(slot)?;
                    }
                }
            }
        }
        _ => {}
    }
    Ok(())
}

/// 上传前把本机密文转成用加解密密钥加密的同步密文。
pub fn export_sync_value(file: &str, value: &mut Value, sync_key: &str) -> AppResult<()> {
    if sync_key.trim().is_empty() {
        return Ok(());
    }
    let key = derive_sync_key(sync_key);
    visit_secret_slots(file, value, &mut |slot| {
        let Some(text) = slot.as_str() else {
            return Ok(());
        };
        if text.trim().is_empty() {
            return Ok(());
        }
        let plain = if is_sync_sealed(text) {
            match sync_open(text, &key) {
                Ok(plain) => plain,
                Err(_) => return Ok(()),
            }
        } else if is_local_sealed(text) {
            match open(text) {
                Ok(plain) => plain,
                Err(_) => return Ok(()),
            }
        } else if is_foreign_sealed(text) {
            return Ok(());
        } else {
            text.to_string()
        };
        *slot = Value::String(sync_seal(&plain, &key)?);
        Ok(())
    })
}

/// 拉取后把同步密文解回明文并重新用本机凭据加密。
pub fn apply_sync_value(file: &str, value: &mut Value, sync_key: &str) -> AppResult<()> {
    let key = if sync_key.trim().is_empty() {
        None
    } else {
        Some(derive_sync_key(sync_key))
    };
    visit_secret_slots(file, value, &mut |slot| {
        let Some(text) = slot.as_str() else {
            return Ok(());
        };
        if is_sync_sealed(text) {
            let Some(key) = key.as_ref() else {
                return Err(AppError::msg("同步内容中的密钥已加密，请先填写加解密密钥"));
            };
            let plain = sync_open(text, key)?;
            *slot = Value::String(seal(&plain)?);
        } else if is_foreign_sealed(text) {
            return Err(AppError::msg(
                "同步内容中的密钥由其它系统加密，当前系统无法解密，请重新填写密钥",
            ));
        } else if is_local_sealed(text) || text.trim().is_empty() {
            // 已是本机密文或为空，保持不变
        } else {
            *slot = Value::String(seal(text)?);
        }
        Ok(())
    })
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
                seal_field(value, "syncKey");
            } else {
                open_field(value, "password");
                open_field(value, "syncKey");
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
    fn sync_secret_roundtrip_is_deterministic_and_key_bound() {
        let key = derive_sync_key("shared-pass-123");
        let sealed = sync_seal("sk-sync-secret", &key).unwrap();
        assert!(is_sync_sealed(&sealed));
        assert!(!sealed.contains("sk-sync-secret"));
        assert_eq!(sync_seal("sk-sync-secret", &key).unwrap(), sealed);
        assert_eq!(sync_open(&sealed, &key).unwrap(), "sk-sync-secret");
        let other = derive_sync_key("other-pass-456");
        assert_ne!(sync_seal("sk-sync-secret", &other).unwrap(), sealed);
        assert!(sync_open(&sealed, &other).is_err());
        assert_eq!(sync_seal("", &key).unwrap(), "");
    }

    #[test]
    fn export_and_apply_sync_values_reencrypt_across_devices() {
        let mut local = json!({
            "providers": [{"id": "p1", "apiKey": "sk-local-123"}],
            "mediaProviders": []
        });
        export_sync_value("models.json", &mut local, "shared-key").unwrap();
        let exported = local["providers"][0]["apiKey"].as_str().unwrap().to_string();
        assert!(is_sync_sealed(&exported));
        assert!(!exported.contains("sk-local-123"));

        let mut remote = local.clone();
        assert!(apply_sync_value("models.json", &mut remote, "wrong-key").is_err());
        assert!(apply_sync_value("models.json", &mut remote, "").is_err());
        apply_sync_value("models.json", &mut remote, "shared-key").unwrap();
        let stored = remote["providers"][0]["apiKey"].as_str().unwrap().to_string();
        assert_ne!(stored, exported);
        assert_eq!(open_or_original(&stored), "sk-local-123");

        let mut mcp = json!({
            "servers": [{"id": "s1", "env": {"TOKEN": "tok-1"}, "headers": {"Authorization": "Bearer abc"}}]
        });
        export_sync_value("mcp.json", &mut mcp, "shared-key").unwrap();
        assert!(is_sync_sealed(mcp["servers"][0]["env"]["TOKEN"].as_str().unwrap()));
        apply_sync_value("mcp.json", &mut mcp, "shared-key").unwrap();
        assert_eq!(
            open_or_original(mcp["servers"][0]["headers"]["Authorization"].as_str().unwrap()),
            "Bearer abc"
        );
    }

    fn sample_foreign_credential() -> &'static str {
        if cfg!(windows) {
            "owsec:v1:keychain:foreign-account"
        } else {
            "owsec:v1:dpapi:AQIDBA=="
        }
    }

    #[test]
    fn foreign_platform_ciphertext_is_not_accepted() {
        let foreign = sample_foreign_credential();
        assert!(is_foreign_sealed(foreign));
        assert!(!is_foreign_sealed("sk-plain"));
        let local_example = if cfg!(windows) {
            "owsec:v1:dpapi:AQIDBA=="
        } else if cfg!(target_os = "macos") {
            "owsec:v1:keychain:local-account"
        } else {
            "owsec:v1:sync:AQIDBA=="
        };
        assert!(!is_foreign_sealed(local_example));

        let mut models = json!({"providers": [{"id": "p1", "apiKey": foreign}]});
        assert!(apply_sync_value("models.json", &mut models, "shared-key").is_err());
        export_sync_value("models.json", &mut models, "shared-key").unwrap();
        assert_eq!(models["providers"][0]["apiKey"], foreign);

        let mut mcp =
            json!({"servers": [{"id": "s1", "env": {"TOKEN": foreign}, "headers": {}}]});
        assert!(apply_sync_value("mcp.json", &mut mcp, "shared-key").is_err());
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

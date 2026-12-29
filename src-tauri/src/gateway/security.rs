//! Local database encryption helpers.
//!
//! The SQLite database is kept in memory while the gateway is running and is
//! persisted as a single ChaCha20-Poly1305 encrypted file. On first launch a
//! unique random 256-bit key is generated and stored in `byok.key` with
//! owner-only permissions.

use crate::gateway::config::{data_dir, db_path, key_path};
use base64::{engine::general_purpose::STANDARD, Engine as _};
use chacha20poly1305::aead::{Aead, KeyInit, Payload};
use chacha20poly1305::{ChaCha20Poly1305, Key, Nonce};
use rand::RngCore;
use std::fs;
use std::io::Write;
use std::path::Path;

pub const DB_MAGIC: &[u8] = b"BYOKDB1\0";
const NONCE_LEN: usize = 12;
const KEY_LEN: usize = 32;

pub fn generate_key() -> [u8; KEY_LEN] {
    let mut key = [0u8; KEY_LEN];
    rand::rng().fill_bytes(&mut key);
    key
}

pub fn encode_key(key: &[u8; KEY_LEN]) -> String {
    STANDARD.encode(key)
}

pub fn decode_key(text: &str) -> Result<[u8; KEY_LEN], String> {
    let raw = STANDARD
        .decode(text.trim())
        .map_err(|_| "本地数据库密钥格式无效".to_string())?;
    if raw.len() != KEY_LEN {
        return Err("本地数据库密钥长度无效".to_string());
    }
    let mut key = [0u8; KEY_LEN];
    key.copy_from_slice(&raw);
    Ok(key)
}

/// Encrypt a database image as `BYOKDB1\0 || nonce || ciphertext+tag`.
pub fn encrypt_db(key: &[u8; KEY_LEN], plain: &[u8]) -> Result<Vec<u8>, String> {
    let cipher = ChaCha20Poly1305::new(Key::from_slice(key));
    let mut nonce_bytes = [0u8; NONCE_LEN];
    rand::rng().fill_bytes(&mut nonce_bytes);
    let ciphertext = cipher
        .encrypt(
            Nonce::from_slice(&nonce_bytes),
            Payload {
                msg: plain,
                aad: DB_MAGIC,
            },
        )
        .map_err(|_| "加密本地数据库失败".to_string())?;
    let mut out = Vec::with_capacity(DB_MAGIC.len() + NONCE_LEN + ciphertext.len());
    out.extend_from_slice(DB_MAGIC);
    out.extend_from_slice(&nonce_bytes);
    out.extend_from_slice(&ciphertext);
    Ok(out)
}

pub fn decrypt_db(key: &[u8; KEY_LEN], data: &[u8]) -> Result<Vec<u8>, String> {
    if !is_encrypted(data) {
        return Err("本地数据库不是加密格式".to_string());
    }
    let nonce_start = DB_MAGIC.len();
    let ciphertext_start = nonce_start + NONCE_LEN;
    if data.len() <= ciphertext_start {
        return Err("本地数据库密文不完整".to_string());
    }
    let nonce = Nonce::from_slice(&data[nonce_start..ciphertext_start]);
    let cipher = ChaCha20Poly1305::new(Key::from_slice(key));
    cipher
        .decrypt(
            nonce,
            Payload {
                msg: &data[ciphertext_start..],
                aad: DB_MAGIC,
            },
        )
        .map_err(|_| "解密本地数据库失败：密钥不匹配或文件已损坏".to_string())
}

pub fn is_encrypted(data: &[u8]) -> bool {
    data.starts_with(DB_MAGIC)
}

pub fn is_plaintext_sqlite(data: &[u8]) -> bool {
    data.starts_with(b"SQLite format 3\0")
}

fn set_private_permissions(path: &Path) -> Result<(), String> {
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        fs::set_permissions(path, fs::Permissions::from_mode(0o600)).map_err(|e| e.to_string())?;
    }
    #[cfg(not(unix))]
    {
        let _ = path;
    }
    Ok(())
}

pub fn write_private_file(path: &Path, bytes: &[u8]) -> Result<(), String> {
    if let Some(parent) = path.parent() {
        fs::create_dir_all(parent).map_err(|e| e.to_string())?;
    }
    let file_name = path
        .file_name()
        .and_then(|name| name.to_str())
        .unwrap_or("byok");
    let tmp = path.with_file_name(format!("{file_name}.tmp"));
    {
        let mut options = fs::OpenOptions::new();
        options.write(true).create(true).truncate(true);
        #[cfg(unix)]
        {
            use std::os::unix::fs::OpenOptionsExt;
            options.mode(0o600);
        }
        let mut file = options.open(&tmp).map_err(|e| e.to_string())?;
        file.write_all(bytes).map_err(|e| e.to_string())?;
        file.sync_all().map_err(|e| e.to_string())?;
    }
    fs::rename(&tmp, path).map_err(|e| e.to_string())?;
    set_private_permissions(path)?;
    Ok(())
}

/// Load the installation-unique database key. A brand new key is generated
/// only when neither the key file nor an existing database exists, so a lost
/// key never silently replaces the user's encrypted data.
pub fn load_or_create_key() -> Result<[u8; KEY_LEN], String> {
    let path = key_path();
    if path.exists() {
        let text = fs::read_to_string(&path)
            .map_err(|e| format!("读取本地数据库密钥失败：{e}"))?;
        let key = decode_key(&text)?;
        set_private_permissions(&path)?;
        return Ok(key);
    }
    if db_path().exists() {
        // A legacy plaintext SQLite database is upgraded by generating the
        // first installation-unique key; encrypted data without its key must
        // never be silently replaced.
        let legacy_plaintext = fs::read(db_path())
            .map(|raw| is_plaintext_sqlite(&raw))
            .unwrap_or(false);
        if !legacy_plaintext {
            return Err(format!(
                "找不到本地数据库密钥文件 {}，无法解密已有数据",
                path.display()
            ));
        }
    }
    let key = generate_key();
    write_private_file(&path, format!("{}\n", encode_key(&key)).as_bytes())?;
    Ok(key)
}

/// Ensure the key file is ready and return the data directory path (used by
/// status endpoints/diagnostics without exposing the key itself).
pub fn key_file_path() -> String {
    key_path().to_string_lossy().to_string()
}

pub fn data_directory_exists() -> bool {
    data_dir().exists()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn encrypts_and_decrypts_database_images() {
        let key = generate_key();
        let plain = b"SQLite format 3\0 fake database bytes".to_vec();
        let cipher = encrypt_db(&key, &plain).unwrap();
        assert!(is_encrypted(&cipher));
        assert!(!String::from_utf8_lossy(&cipher).contains("SQLite"));
        assert_eq!(decrypt_db(&key, &cipher).unwrap(), plain);
        // A fresh nonce is generated for every encryption.
        let cipher2 = encrypt_db(&key, &plain).unwrap();
        assert_ne!(cipher, cipher2);
    }

    #[test]
    fn rejects_wrong_key_and_tampered_ciphertext() {
        let key = generate_key();
        let other = generate_key();
        assert_ne!(key, other);
        let cipher = encrypt_db(&key, b"secret").unwrap();
        assert!(decrypt_db(&other, &cipher).is_err());
        let mut tampered = cipher.clone();
        let last = tampered.len() - 1;
        tampered[last] ^= 0x01;
        assert!(decrypt_db(&key, &tampered).is_err());
    }

    #[test]
    fn key_encoding_roundtrip() {
        let key = generate_key();
        assert_eq!(decode_key(&encode_key(&key)).unwrap(), key);
        assert!(decode_key("not-a-key").is_err());
    }
}

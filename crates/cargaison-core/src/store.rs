use std::fs::File;
use std::io::Write;
use std::path::{Path, PathBuf};

use iroh::SecretKey;
use rand::RngCore;
use serde::{Deserialize, Serialize};

use crate::crypto::format_fingerprint;
use crate::error::Result;

const MAX_HISTORY: usize = 200;

fn default_true() -> bool {
    true
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct AppConfig {
    pub display_name: String,
    pub download_dir: String,
    pub parallel_streams: u8,
    pub enable_mdns: bool,
    pub minimize_to_tray: bool,
    #[serde(default = "default_true")]
    pub auto_check_updates: bool,
}

impl Default for AppConfig {
    fn default() -> Self {
        let user_name = std::env::var("USERNAME")
            .or_else(|_| std::env::var("USER"))
            .unwrap_or_else(|_| "Utilisateur".into());
        let dl = dirs::download_dir()
            .or_else(dirs::home_dir)
            .unwrap_or_else(|| PathBuf::from("."))
            .join("Cargaison");
        Self {
            display_name: user_name,
            download_dir: dl.to_string_lossy().into_owned(),
            parallel_streams: 8,
            enable_mdns: true,
            minimize_to_tray: true,
            auto_check_updates: true,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct FriendEntry {
    pub endpoint_id: String,
    pub alias: String,
    pub fingerprint: String,
    pub relay_url: Option<String>,
    pub auto_accept: bool,
    pub added_at_unix: u64,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum TransferDirection {
    Send,
    Receive,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct HistoryRecord {
    pub id: String,
    pub direction: TransferDirection,
    pub peer_name: String,
    pub display_name: String,
    pub total_bytes: u64,
    pub total_files: usize,
    pub avg_speed_bps: u64,
    pub status: String,
    pub dest_path: Option<String>,
    pub finished_at_unix: u64,
}

pub struct AppStore {
    root: PathBuf,
}

impl AppStore {
    pub fn new(root: PathBuf) -> Result<Self> {
        std::fs::create_dir_all(&root)?;
        Ok(Self { root })
    }

    pub fn default_data_dir() -> PathBuf {
        dirs::data_dir()
            .unwrap_or_else(|| PathBuf::from("."))
            .join("Cargaison")
    }

    pub fn load_or_create_secret_key(&self) -> Result<SecretKey> {
        let path = self.root.join("identity.key");
        if path.exists() {
            let bytes = std::fs::read(&path)?;
            if bytes.len() == 32 {
                let mut arr = [0u8; 32];
                arr.copy_from_slice(&bytes);
                return Ok(SecretKey::from_bytes(&arr));
            }
        }
        let mut raw = [0u8; 32];
        rand::thread_rng().fill_bytes(&mut raw);
        self.write_atomic(&path, &raw)?;
        Ok(SecretKey::from_bytes(&raw))
    }

    pub fn load_config(&self) -> Result<AppConfig> {
        let path = self.root.join("config.json");
        if path.exists() {
            if let Ok(raw) = std::fs::read_to_string(&path) {
                if let Ok(cfg) = serde_json::from_str::<AppConfig>(&raw) {
                    return Ok(cfg);
                }
            }
        }
        let mut cfg = AppConfig::default();
        if let Some(parent) = self.root.parent() {
            if parent.join("portable.txt").exists() || parent.join(".portable").exists() {
                cfg.download_dir = parent.join("downloads").to_string_lossy().into_owned();
            }
        }
        self.save_config(&cfg)?;
        Ok(cfg)
    }

    pub fn save_config(&self, cfg: &AppConfig) -> Result<()> {
        let path = self.root.join("config.json");
        let json = serde_json::to_vec_pretty(cfg)
            .map_err(|e| crate::error::CargaisonError::Serialization(e.to_string()))?;
        self.write_atomic(&path, &json)
    }

    pub fn load_friends(&self) -> Result<Vec<FriendEntry>> {
        let path = self.root.join("friends.json");
        if path.exists() {
            if let Ok(raw) = std::fs::read_to_string(&path) {
                if let Ok(list) = serde_json::from_str::<Vec<FriendEntry>>(&raw) {
                    return Ok(list);
                }
            }
        }
        Ok(Vec::new())
    }

    pub fn save_friends(&self, friends: &[FriendEntry]) -> Result<()> {
        let path = self.root.join("friends.json");
        let json = serde_json::to_vec_pretty(friends)
            .map_err(|e| crate::error::CargaisonError::Serialization(e.to_string()))?;
        self.write_atomic(&path, &json)
    }

    pub fn upsert_friend(
        &self,
        endpoint_id: iroh::EndpointId,
        alias: String,
        relay_url: Option<String>,
    ) -> Result<Vec<FriendEntry>> {
        let mut friends = self.load_friends()?;
        let eid_str = endpoint_id.to_string();
        let fp = format_fingerprint(endpoint_id.as_bytes());
        let now = unix_now();

        if let Some(existing) = friends.iter_mut().find(|f| f.endpoint_id == eid_str) {
            existing.alias = alias;
            if relay_url.is_some() {
                existing.relay_url = relay_url;
            }
            existing.fingerprint = fp;
        } else {
            friends.push(FriendEntry {
                endpoint_id: eid_str,
                alias,
                fingerprint: fp,
                relay_url,
                auto_accept: false,
                added_at_unix: now,
            });
        }
        self.save_friends(&friends)?;
        Ok(friends)
    }

    pub fn load_history(&self) -> Result<Vec<HistoryRecord>> {
        let path = self.root.join("history.json");
        if path.exists() {
            if let Ok(raw) = std::fs::read_to_string(&path) {
                if let Ok(list) = serde_json::from_str::<Vec<HistoryRecord>>(&raw) {
                    return Ok(list);
                }
            }
        }
        Ok(Vec::new())
    }

    pub fn push_history(&self, record: HistoryRecord) -> Result<Vec<HistoryRecord>> {
        let mut list = self.load_history()?;
        list.insert(0, record);
        list.truncate(MAX_HISTORY);
        let path = self.root.join("history.json");
        let json = serde_json::to_vec_pretty(&list)
            .map_err(|e| crate::error::CargaisonError::Serialization(e.to_string()))?;
        self.write_atomic(&path, &json)?;
        Ok(list)
    }

    pub fn clear_history(&self) -> Result<()> {
        let path = self.root.join("history.json");
        self.write_atomic(&path, b"[]")
    }

    fn write_atomic(&self, path: &Path, data: &[u8]) -> Result<()> {
        let mut tmp = path.as_os_str().to_os_string();
        tmp.push(".tmp");
        let tmp_path = PathBuf::from(tmp);
        let mut f = File::create(&tmp_path)?;
        f.write_all(data)?;
        f.sync_data()?;
        drop(f);
        std::fs::rename(&tmp_path, path)?;
        Ok(())
    }
}

pub fn unix_now() -> u64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_secs())
        .unwrap_or(0)
}

#[cfg(test)]
mod tests {
    use super::*;
    use tempfile::tempdir;

    #[test]
    fn portable_mode_uses_local_data_and_downloads_dirs() {
        let tmp = tempdir().unwrap();
        std::fs::write(tmp.path().join("portable.txt"), b"portable").unwrap();
        let data_dir = tmp.path().join("data");
        let store = AppStore::new(data_dir.clone()).unwrap();
        let cfg = store.load_config().unwrap();

        assert!(data_dir.join("config.json").exists());
        assert_eq!(
            PathBuf::from(&cfg.download_dir),
            tmp.path().join("downloads")
        );
    }
}

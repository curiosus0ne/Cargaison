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
    #[serde(default = "default_true")]
    pub auto_install_updates: bool,
    #[serde(default)]
    pub verify_blake3_on_disk: bool,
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
            auto_install_updates: true,
            verify_blake3_on_disk: false,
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
    #[serde(default)]
    pub request_delivered: bool,
    #[serde(default)]
    pub mutual_confirmed: bool,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct IncomingFriendRequest {
    pub sender_id: String,
    pub sender_name: String,
    pub sender_fingerprint: String,
    pub relay_url: Option<String>,
    pub received_at_unix: u64,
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
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub error: Option<String>,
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
                request_delivered: false,
                mutual_confirmed: false,
            });
        }
        self.save_friends(&friends)?;
        Ok(friends)
    }

    pub fn set_friend_request_state(
        &self,
        endpoint_id: &str,
        delivered: Option<bool>,
        mutual: Option<bool>,
        relay_url: Option<String>,
    ) -> Result<Vec<FriendEntry>> {
        let mut friends = self.load_friends()?;
        if let Some(existing) = friends.iter_mut().find(|f| f.endpoint_id == endpoint_id) {
            if let Some(d) = delivered {
                existing.request_delivered = d;
            }
            if let Some(m) = mutual {
                existing.mutual_confirmed = m;
            }
            if relay_url.is_some() {
                existing.relay_url = relay_url;
            }
            self.save_friends(&friends)?;
        }
        Ok(friends)
    }

    pub fn load_friend_requests(&self) -> Result<Vec<IncomingFriendRequest>> {
        let path = self.root.join("friend_requests.json");
        if path.exists() {
            if let Ok(raw) = std::fs::read_to_string(&path) {
                if let Ok(list) = serde_json::from_str::<Vec<IncomingFriendRequest>>(&raw) {
                    return Ok(list);
                }
            }
        }
        Ok(Vec::new())
    }

    pub fn save_friend_requests(&self, list: &[IncomingFriendRequest]) -> Result<()> {
        let path = self.root.join("friend_requests.json");
        let json = serde_json::to_vec_pretty(list)
            .map_err(|e| crate::error::CargaisonError::Serialization(e.to_string()))?;
        self.write_atomic(&path, &json)
    }

    pub fn upsert_friend_request(
        &self,
        req: IncomingFriendRequest,
    ) -> Result<Vec<IncomingFriendRequest>> {
        let mut list = self.load_friend_requests()?;
        if let Some(existing) = list.iter_mut().find(|r| r.sender_id == req.sender_id) {
            existing.sender_name = req.sender_name;
            existing.sender_fingerprint = req.sender_fingerprint;
            if req.relay_url.is_some() {
                existing.relay_url = req.relay_url;
            }
            existing.received_at_unix = req.received_at_unix;
        } else {
            list.insert(0, req);
        }
        self.save_friend_requests(&list)?;
        Ok(list)
    }

    pub fn remove_friend_request(
        &self,
        sender_id: &str,
    ) -> Result<(Option<IncomingFriendRequest>, Vec<IncomingFriendRequest>)> {
        let mut list = self.load_friend_requests()?;
        let removed = list
            .iter()
            .position(|r| r.sender_id == sender_id)
            .map(|idx| list.remove(idx));
        if removed.is_some() {
            self.save_friend_requests(&list)?;
        }
        Ok((removed, list))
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

    pub fn remove_history_item(&self, id: &str, finished_at_unix: u64) -> Result<Vec<HistoryRecord>> {
        let mut list = self.load_history()?;
        if let Some(pos) = list
            .iter()
            .position(|r| r.id == id && r.finished_at_unix == finished_at_unix)
        {
            list.remove(pos);
            let path = self.root.join("history.json");
            let json = serde_json::to_vec_pretty(&list)
                .map_err(|e| crate::error::CargaisonError::Serialization(e.to_string()))?;
            self.write_atomic(&path, &json)?;
        }
        Ok(list)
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

    #[test]
    fn friend_requests_persist_and_deduplicate() {
        let tmp = tempdir().unwrap();
        let store = AppStore::new(tmp.path().to_path_buf()).unwrap();

        let req1 = IncomingFriendRequest {
            sender_id: "peer_a".into(),
            sender_name: "Alice".into(),
            sender_fingerprint: "AAAA-1111".into(),
            relay_url: Some("https://relay.example/".into()),
            received_at_unix: 100,
        };
        let list = store.upsert_friend_request(req1).unwrap();
        assert_eq!(list.len(), 1);

        // Same sender_id deduplicates and preserves relay_url when new relay_url is None
        let req2 = IncomingFriendRequest {
            sender_id: "peer_a".into(),
            sender_name: "Alice Renamed".into(),
            sender_fingerprint: "AAAA-1111".into(),
            relay_url: None,
            received_at_unix: 200,
        };
        let list = store.upsert_friend_request(req2).unwrap();
        assert_eq!(list.len(), 1);
        assert_eq!(list[0].sender_name, "Alice Renamed");
        assert_eq!(list[0].relay_url.as_deref(), Some("https://relay.example/"));

        let loaded = store.load_friend_requests().unwrap();
        assert_eq!(loaded.len(), 1);

        let (removed, remaining) = store.remove_friend_request("peer_a").unwrap();
        assert!(removed.is_some());
        assert!(remaining.is_empty());

        // Legacy FriendEntry JSON without request_delivered/mutual_confirmed deserializes cleanly
        let legacy_json = r#"[{"endpoint_id":"abc","alias":"Bob","fingerprint":"1234","relay_url":null,"auto_accept":false,"added_at_unix":50}]"#;
        let parsed: Vec<FriendEntry> = serde_json::from_str(legacy_json).unwrap();
        assert_eq!(parsed.len(), 1);
        assert!(!parsed[0].request_delivered);
        assert!(!parsed[0].mutual_confirmed);
    }

    #[test]
    fn remove_history_item_removes_exact_record() {
        let tmp = tempdir().unwrap();
        let store = AppStore::new(tmp.path().to_path_buf()).unwrap();
        let r1 = HistoryRecord {
            id: "tx-1".into(),
            direction: TransferDirection::Receive,
            peer_name: "Alice".into(),
            display_name: "a.bin".into(),
            total_bytes: 100,
            total_files: 1,
            avg_speed_bps: 50,
            status: "completed".into(),
            error: None,
            dest_path: None,
            finished_at_unix: 1000,
        };
        let r2 = HistoryRecord {
            id: "tx-2".into(),
            direction: TransferDirection::Send,
            peer_name: "Bob".into(),
            display_name: "b.bin".into(),
            total_bytes: 200,
            total_files: 1,
            avg_speed_bps: 60,
            status: "failed".into(),
            error: Some("Erreur disque".into()),
            dest_path: None,
            finished_at_unix: 2000,
        };
        store.push_history(r1).unwrap();
        store.push_history(r2).unwrap();

        let remaining = store.remove_history_item("tx-1", 1000).unwrap();
        assert_eq!(remaining.len(), 1);
        assert_eq!(remaining[0].id, "tx-2");
        assert_eq!(remaining[0].error.as_deref(), Some("Erreur disque"));
    }

    #[test]
    fn legacy_config_defaults_updater_and_blake3_flags() {
        let json = r#"{
            "display_name": "Julien",
            "download_dir": "C:\\Downloads\\Cargaison",
            "parallel_streams": 8,
            "enable_mdns": true,
            "minimize_to_tray": true
        }"#;
        let cfg: AppConfig = serde_json::from_str(json).unwrap();
        assert!(cfg.auto_check_updates);
        assert!(cfg.auto_install_updates);
        assert!(!cfg.verify_blake3_on_disk);
    }
}

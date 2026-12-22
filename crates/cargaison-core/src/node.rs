use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::str::FromStr;
use std::sync::atomic::{AtomicU8, Ordering};
use std::sync::Arc;
use std::time::{Duration, Instant};

use iroh_mdns_address_lookup::MdnsAddressLookup;
use iroh::endpoint::{presets, Connection, QuicTransportConfig, VarInt};
use iroh::protocol::{AcceptError, ProtocolHandler, Router};
use iroh::{Endpoint, EndpointAddr, EndpointId, RelayUrl};
use rand::RngCore;
use serde::{Deserialize, Serialize};
use tokio::sync::{mpsc, oneshot, RwLock};
use tokio_util::sync::CancellationToken;

use crate::crypto::{
    compute_auth_proof, derive_session_key, format_fingerprint, verify_auth_proof, SessionCipher,
};
use crate::error::{CargaisonError, Result};
use crate::manifest::build_manifest;
use crate::protocol::{
    read_control, write_control, ControlMsg, CARGAISON_ALPN, CARGAISON_ALPN_V2, CARGAISON_ALPN_V3,
};
use crate::store::{
    unix_now, AppConfig, AppStore, FriendEntry, HistoryRecord, IncomingFriendRequest,
    TransferDirection,
};
use crate::ticket::{FriendCode, TransferTicket};
use crate::transfer::{
    cleanup_incomplete_files, detect_connection_kind, run_receiver_data_phase,
    run_sender_data_phase, spawn_meter_ticker, ActiveTransferControl, ConnectionKind,
    IncomingFriendOffer, LiveMeter, OfferCreated, OutgoingTicketOffer, PendingFriendDecision,
    PendingFriendOffer, TransferSnapshot, TransferStatus, CANCEL_REASON_DELETE_PARTIAL,
    CANCEL_REASON_KEEP_PARTIAL, CANCEL_REASON_NONE,
};

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct IdentityInfo {
    pub endpoint_id: String,
    pub fingerprint: String,
    pub display_name: String,
    pub friend_code: String,
    pub relay_url: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct NodeStatus {
    pub online: bool,
    pub relay_connected: bool,
    pub relay_url: Option<String>,
    pub direct_addrs_count: usize,
    pub mdns_enabled: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(tag = "kind", content = "payload", rename_all = "snake_case")]
pub enum CoreEvent {
    TransferUpdated(TransferSnapshot),
    TransferRemoved(String),
    IncomingFriendOffer(IncomingFriendOffer),
    IncomingOffersUpdated(Vec<IncomingFriendOffer>),
    NodeStatusChanged(NodeStatus),
    HistoryUpdated(Vec<HistoryRecord>),
    FriendsUpdated(Vec<FriendEntry>),
    IncomingFriendRequest(IncomingFriendRequest),
    FriendRequestsUpdated(Vec<IncomingFriendRequest>),
    FriendRequestAccepted {
        endpoint_id: String,
        display_name: String,
    },
}

#[derive(Clone)]
pub struct CargaisonNode {
    inner: Arc<NodeInner>,
}

struct NodeInner {
    endpoint: Endpoint,
    router: RwLock<Option<Router>>,
    store: Arc<AppStore>,
    config: RwLock<AppConfig>,
    offers: Arc<RwLock<HashMap<[u8; 16], Arc<OutgoingTicketOffer>>>>,
    active_transfers: Arc<RwLock<HashMap<String, ActiveTransferControl>>>,
    pending_friend_offers: Arc<RwLock<HashMap<String, PendingFriendOffer>>>,
    recent_peer_addrs: RwLock<HashMap<String, EndpointAddr>>,
    event_tx: mpsc::UnboundedSender<CoreEvent>,
}

#[derive(Clone)]
struct CargaisonProtocolHandler {
    inner: Arc<NodeInner>,
}

impl std::fmt::Debug for CargaisonProtocolHandler {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("CargaisonProtocolHandler").finish()
    }
}

impl ProtocolHandler for CargaisonProtocolHandler {
    async fn accept(&self, connection: Connection) -> std::result::Result<(), AcceptError> {
        let inner = self.inner.clone();
        if let Err(err) = handle_incoming_connection(inner, connection).await {
            tracing::warn!("Incoming connection handler ended with error: {err}");
        }
        Ok(())
    }
}

fn high_throughput_quic_config() -> QuicTransportConfig {
    QuicTransportConfig::builder()
        .stream_receive_window(VarInt::from_u32(64 * 1024 * 1024))
        .receive_window(VarInt::from_u32(256 * 1024 * 1024))
        .send_window(128 * 1024 * 1024)
        .max_concurrent_uni_streams(VarInt::from_u32(64))
        .max_concurrent_bidi_streams(VarInt::from_u32(32))
        .keep_alive_interval(Duration::from_secs(5))
        .max_idle_timeout(Some(
            Duration::from_secs(300)
                .try_into()
                .expect("valid idle timeout"),
        ))
        .build()
}

impl CargaisonNode {
    pub async fn start(
        data_dir: Option<PathBuf>,
    ) -> Result<(Self, mpsc::UnboundedReceiver<CoreEvent>)> {
        Self::start_internal(data_dir, false).await
    }

    pub async fn start_local_for_test(
        data_dir: PathBuf,
    ) -> Result<(Self, mpsc::UnboundedReceiver<CoreEvent>)> {
        Self::start_internal(Some(data_dir), true).await
    }

    async fn start_internal(
        data_dir: Option<PathBuf>,
        local_only: bool,
    ) -> Result<(Self, mpsc::UnboundedReceiver<CoreEvent>)> {
        let dir = data_dir.unwrap_or_else(AppStore::default_data_dir);
        let store = Arc::new(AppStore::new(dir)?);
        let secret_key = store.load_or_create_secret_key()?;
        let config = store.load_config()?;
        let (event_tx, event_rx) = mpsc::unbounded_channel();

        let endpoint = if local_only {
            Endpoint::builder(presets::Minimal)
                .secret_key(secret_key)
                .alpns(vec![
                    CARGAISON_ALPN_V3.to_vec(),
                    CARGAISON_ALPN_V2.to_vec(),
                    CARGAISON_ALPN.to_vec(),
                ])
                .transport_config(high_throughput_quic_config())
                .bind()
                .await
                .map_err(|e| CargaisonError::Network(e.to_string()))?
        } else {
            let ep = Endpoint::builder(presets::N0)
                .secret_key(secret_key)
                .alpns(vec![
                    CARGAISON_ALPN_V3.to_vec(),
                    CARGAISON_ALPN_V2.to_vec(),
                    CARGAISON_ALPN.to_vec(),
                ])
                .transport_config(high_throughput_quic_config())
                .bind()
                .await
                .map_err(|e| CargaisonError::Network(e.to_string()))?;
            if config.enable_mdns {
                if let Ok(mdns) = MdnsAddressLookup::builder().build(ep.id()) {
                    let _ = ep.address_lookup().map(|al| al.add(mdns));
                }
            }
            ep
        };

        let inner = Arc::new(NodeInner {
            endpoint: endpoint.clone(),
            router: RwLock::new(None),
            store,
            config: RwLock::new(config),
            offers: Arc::new(RwLock::new(HashMap::new())),
            active_transfers: Arc::new(RwLock::new(HashMap::new())),
            pending_friend_offers: Arc::new(RwLock::new(HashMap::new())),
            recent_peer_addrs: RwLock::new(HashMap::new()),
            event_tx,
        });

        let handler = CargaisonProtocolHandler {
            inner: inner.clone(),
        };
        let router = Router::builder(endpoint)
            .accept(CARGAISON_ALPN_V3, handler.clone())
            .accept(CARGAISON_ALPN_V2, handler.clone())
            .accept(CARGAISON_ALPN, handler)
            .spawn();
        *inner.router.write().await = Some(router);

        let node = Self { inner };
        if !local_only {
            node.spawn_status_watcher();
        }
        Ok((node, event_rx))
    }

    fn spawn_status_watcher(&self) {
        let inner = self.inner.clone();
        tokio::spawn(async move {
            let _ = tokio::time::timeout(Duration::from_secs(4), inner.endpoint.online()).await;
            let mut ticker = tokio::time::interval(Duration::from_secs(4));
            let mut tick_count: u64 = 0;
            loop {
                let status = build_node_status(&inner).await;
                let _ = inner.event_tx.send(CoreEvent::NodeStatusChanged(status));
                tick_count = tick_count.wrapping_add(1);
                if tick_count == 2 || tick_count.is_multiple_of(10) {
                    if let Ok(friends) = inner.store.load_friends() {
                        for f in friends {
                            if !f.request_delivered && !f.mutual_confirmed {
                                if let Ok(eid) = EndpointId::from_str(&f.endpoint_id) {
                                    let inner_c = inner.clone();
                                    let relay_owned = f.relay_url.clone();
                                    tokio::spawn(async move {
                                        let addr = resolve_friend_addr(
                                            &inner_c,
                                            eid,
                                            relay_owned.as_deref(),
                                        )
                                        .await;
                                        let _ = deliver_friend_request_once(inner_c, addr).await;
                                    });
                                }
                            }
                        }
                    }
                }
                ticker.tick().await;
            }
        });
    }

    pub async fn shutdown(&self) {
        let router = self.inner.router.write().await.take();
        if let Some(r) = router {
            let _ = r.shutdown().await;
        }
        self.inner.endpoint.close().await;
    }

    pub fn endpoint_addr(&self) -> EndpointAddr {
        self.inner.endpoint.addr()
    }

    pub fn endpoint_id(&self) -> EndpointId {
        self.inner.endpoint.id()
    }

    pub async fn get_identity(&self) -> Result<IdentityInfo> {
        let cfg = self.inner.config.read().await.clone();
        let addr = self.inner.endpoint.addr();
        let relay_url = addr.relay_urls().next().map(|u| u.to_string());
        let fc = FriendCode {
            endpoint_id: addr.id,
            display_name: cfg.display_name.clone(),
            relay_url: relay_url.clone(),
        };
        Ok(IdentityInfo {
            endpoint_id: addr.id.to_string(),
            fingerprint: format_fingerprint(addr.id.as_bytes()),
            display_name: cfg.display_name,
            friend_code: fc.encode()?,
            relay_url,
        })
    }

    pub async fn get_node_status(&self) -> NodeStatus {
        build_node_status(&self.inner).await
    }

    pub async fn get_config(&self) -> AppConfig {
        self.inner.config.read().await.clone()
    }

    pub async fn update_config(&self, mut next: AppConfig) -> Result<AppConfig> {
        next.parallel_streams = next.parallel_streams.clamp(1, 16);
        if next.display_name.trim().is_empty() {
            next.display_name = "Utilisateur".into();
        }
        self.inner.store.save_config(&next)?;
        *self.inner.config.write().await = next.clone();
        Ok(next)
    }

    pub async fn create_ticket_offer(
        &self,
        paths: Vec<PathBuf>,
        password: Option<String>,
        wait_online: bool,
    ) -> Result<OfferCreated> {
        let (manifest, source_paths) = build_manifest(&paths)?;
        let mut transfer_id = [0u8; 16];
        let mut transfer_secret = [0u8; 32];
        let mut salt = [0u8; 16];
        let mut auth_challenge = [0u8; 32];
        rand::thread_rng().fill_bytes(&mut transfer_id);
        rand::thread_rng().fill_bytes(&mut transfer_secret);
        rand::thread_rng().fill_bytes(&mut salt);
        rand::thread_rng().fill_bytes(&mut auth_challenge);

        let clean_pwd = password.as_deref().filter(|p| !p.is_empty());
        let requires_password = clean_pwd.is_some();
        let password_key = derive_session_key(&transfer_secret, &salt, clean_pwd)?;

        if wait_online {
            let _ = tokio::time::timeout(Duration::from_secs(3), self.inner.endpoint.online()).await;
        }
        let endpoint_addr = self.inner.endpoint.addr();

        let ticket = TransferTicket {
            endpoint_addr,
            transfer_id,
            transfer_secret,
            has_password: requires_password,
            display_name: manifest.display_name.clone(),
            total_bytes: manifest.total_bytes,
            total_files: manifest.total_files,
        };
        let ticket_str = ticket.encode()?;
        let transfer_id_str = uuid::Uuid::from_bytes(transfer_id).to_string();
        let cancel_token = CancellationToken::new();

        let offer = Arc::new(OutgoingTicketOffer {
            transfer_id,
            transfer_id_str: transfer_id_str.clone(),
            transfer_secret,
            salt,
            auth_challenge,
            password_key,
            requires_password,
            manifest: manifest.clone(),
            source_paths,
            ticket_str: ticket_str.clone(),
            cancel_token: cancel_token.clone(),
        });

        self.inner.offers.write().await.insert(transfer_id, offer);

        let cfg = self.inner.config.read().await.clone();
        let chunk_size = manifest.files.first().map(|f| f.chunk_size).unwrap_or(1_048_576);
        let snap = TransferSnapshot {
            id: transfer_id_str.clone(),
            direction: TransferDirection::Send,
            status: TransferStatus::WaitingPeer,
            peer_name: "En attente d'un pair".into(),
            display_name: manifest.display_name.clone(),
            total_files: manifest.total_files,
            completed_files: 0,
            total_bytes: manifest.total_bytes,
            transferred_bytes: 0,
            verified_bytes: 0,
            speed_bps: 0,
            speed_history: vec![],
            eta_seconds: None,
            connection_kind: ConnectionKind::Unknown,
            chunk_size,
            active_streams: cfg.parallel_streams,
            encrypted_password: requires_password,
            verified_blake3: false,
            resumable: false,
            dest_path: None,
            ticket: Some(ticket_str.clone()),
            error: None,
        };

        let cancel_reason = Arc::new(AtomicU8::new(CANCEL_REASON_NONE));

        supersede_duplicate_transfers(
            &self.inner,
            &transfer_id_str,
            TransferDirection::Send,
            &manifest.display_name,
            manifest.total_bytes,
            None,
            Some("ticket"),
        )
        .await;

        self.inner.active_transfers.write().await.insert(
            transfer_id_str.clone(),
            ActiveTransferControl {
                snapshot: snap.clone(),
                cancel_token,
                cancel_reason,
                pause_requested: false,
                resume_ticket: None,
                resume_dest_dir: None,
                resume_password: None,
                resume_friend_id: None,
                resume_paths: None,
                is_ticket_offer: true,
            },
        );
        let _ = self
            .inner
            .event_tx
            .send(CoreEvent::TransferUpdated(snap));

        Ok(OfferCreated {
            transfer_id: transfer_id_str,
            ticket: ticket_str,
            manifest,
        })
    }

    pub fn inspect_ticket(&self, ticket_str: &str) -> Result<crate::ticket::TicketPreview> {
        let t = TransferTicket::decode(ticket_str)?;
        Ok(t.preview())
    }

    pub async fn receive_from_ticket(
        &self,
        ticket_str: String,
        dest_dir: Option<PathBuf>,
        password: Option<String>,
    ) -> Result<String> {
        let ticket = TransferTicket::decode(&ticket_str)?;
        let cfg = self.inner.config.read().await.clone();
        let target_dir = dest_dir.unwrap_or_else(|| PathBuf::from(&cfg.download_dir));
        let transfer_id_str = uuid::Uuid::from_bytes(ticket.transfer_id).to_string();

        let clean_pwd = password.filter(|p| ticket.has_password && !p.is_empty());
        if ticket.has_password && clean_pwd.is_none() {
            return Err(CargaisonError::InvalidPassword);
        }

        let cancel_token = CancellationToken::new();
        let cancel_reason = Arc::new(AtomicU8::new(CANCEL_REASON_NONE));
        let target_dir_str = target_dir.to_string_lossy().into_owned();

        supersede_duplicate_transfers(
            &self.inner,
            &transfer_id_str,
            TransferDirection::Receive,
            &ticket.display_name,
            ticket.total_bytes,
            Some(&target_dir_str),
            None,
        )
        .await;

        let snap = TransferSnapshot {
            id: transfer_id_str.clone(),
            direction: TransferDirection::Receive,
            status: TransferStatus::Connecting,
            peer_name: format_fingerprint(ticket.endpoint_addr.id.as_bytes()),
            display_name: ticket.display_name.clone(),
            total_files: ticket.total_files,
            completed_files: 0,
            total_bytes: ticket.total_bytes,
            transferred_bytes: 0,
            verified_bytes: 0,
            speed_bps: 0,
            speed_history: vec![],
            eta_seconds: None,
            connection_kind: ConnectionKind::Unknown,
            chunk_size: 1_048_576,
            active_streams: cfg.parallel_streams,
            encrypted_password: ticket.has_password,
            verified_blake3: false,
            resumable: true,
            dest_path: Some(target_dir_str),
            ticket: Some(ticket_str.clone()),
            error: None,
        };

        let mut active = self.inner.active_transfers.write().await;
        if let Some(previous) = active.get(&transfer_id_str) {
            if previous.snapshot.direction != TransferDirection::Receive
                || !matches!(previous.snapshot.status, TransferStatus::Failed | TransferStatus::Paused)
            {
                return Err(CargaisonError::Protocol("Ce ticket est déjà utilisé".into()));
            }
        }
        active.insert(
            transfer_id_str.clone(),
            ActiveTransferControl {
                snapshot: snap.clone(),
                cancel_token: cancel_token.clone(),
                cancel_reason: cancel_reason.clone(),
                pause_requested: false,
                resume_ticket: Some(ticket_str),
                resume_dest_dir: Some(target_dir.clone()),
                resume_password: clean_pwd.clone(),
                resume_friend_id: None,
                resume_paths: None,
                is_ticket_offer: false,
            },
        );
        drop(active);
        let _ = self.inner.event_tx.send(CoreEvent::TransferUpdated(snap));

        let inner = self.inner.clone();
        let tid_clone = transfer_id_str.clone();
        tokio::spawn(async move {
            let res = execute_ticket_receive_with_options(
                inner.clone(),
                ticket,
                target_dir,
                clean_pwd,
                cancel_token,
                cancel_reason,
                false,
            )
            .await;
            finalize_transfer_state(inner, tid_clone, res).await;
        });

        Ok(transfer_id_str)
    }

    pub async fn send_to_friend(
        &self,
        friend_endpoint_id: String,
        paths: Vec<PathBuf>,
        password: Option<String>,
    ) -> Result<String> {
        let eid = EndpointId::from_str(friend_endpoint_id.trim())
            .map_err(|e| CargaisonError::InvalidTicket(format!("ID ami invalide : {e}")))?;
        let friends = self.inner.store.load_friends()?;
        let friend = friends.iter().find(|f| f.endpoint_id == friend_endpoint_id);
        let peer_label = friend
            .map(|f| f.alias.clone())
            .unwrap_or_else(|| format_fingerprint(eid.as_bytes()));
        let addr = resolve_friend_addr(
            &self.inner,
            eid,
            friend.and_then(|f| f.relay_url.as_deref()),
        )
        .await;

        let (manifest, source_paths) = build_manifest(&paths)?;
        let mut transfer_id = [0u8; 16];
        let mut transfer_secret = [0u8; 32];
        let mut salt = [0u8; 16];
        let mut auth_challenge = [0u8; 32];
        rand::thread_rng().fill_bytes(&mut transfer_id);
        rand::thread_rng().fill_bytes(&mut transfer_secret);
        rand::thread_rng().fill_bytes(&mut salt);
        rand::thread_rng().fill_bytes(&mut auth_challenge);

        let clean_pwd_owned = password.as_deref().filter(|p| !p.is_empty()).map(str::to_string);
        let requires_password = clean_pwd_owned.is_some();
        let password_key =
            derive_session_key(&transfer_secret, &salt, clean_pwd_owned.as_deref())?;

        let transfer_id_str = uuid::Uuid::from_bytes(transfer_id).to_string();
        let cfg = self.inner.config.read().await.clone();
        let chunk_size = manifest.files.first().map(|f| f.chunk_size).unwrap_or(1_048_576);
        let cancel_token = CancellationToken::new();
        let cancel_reason = Arc::new(AtomicU8::new(CANCEL_REASON_NONE));

        supersede_duplicate_transfers(
            &self.inner,
            &transfer_id_str,
            TransferDirection::Send,
            &manifest.display_name,
            manifest.total_bytes,
            None,
            Some(&friend_endpoint_id),
        )
        .await;

        let snap = TransferSnapshot {
            id: transfer_id_str.clone(),
            direction: TransferDirection::Send,
            status: TransferStatus::Connecting,
            peer_name: peer_label,
            display_name: manifest.display_name.clone(),
            total_files: manifest.total_files,
            completed_files: 0,
            total_bytes: manifest.total_bytes,
            transferred_bytes: 0,
            verified_bytes: 0,
            speed_bps: 0,
            speed_history: vec![],
            eta_seconds: None,
            connection_kind: ConnectionKind::Unknown,
            chunk_size,
            active_streams: cfg.parallel_streams,
            encrypted_password: requires_password,
            verified_blake3: false,
            resumable: true,
            dest_path: None,
            ticket: None,
            error: None,
        };

        self.inner.active_transfers.write().await.insert(
            transfer_id_str.clone(),
            ActiveTransferControl {
                snapshot: snap.clone(),
                cancel_token: cancel_token.clone(),
                cancel_reason,
                pause_requested: false,
                resume_ticket: None,
                resume_dest_dir: None,
                resume_password: clean_pwd_owned,
                resume_friend_id: Some(friend_endpoint_id),
                resume_paths: Some(paths),
                is_ticket_offer: true,
            },
        );
        let _ = self.inner.event_tx.send(CoreEvent::TransferUpdated(snap));

        // Register a resumable offer so the friend can reconnect and resume after pause/drop.
        let offer = Arc::new(OutgoingTicketOffer {
            transfer_id,
            transfer_id_str: transfer_id_str.clone(),
            transfer_secret,
            salt,
            auth_challenge,
            password_key,
            requires_password,
            manifest: manifest.clone(),
            source_paths: source_paths.clone(),
            ticket_str: String::new(),
            cancel_token: cancel_token.clone(),
        });
        self.inner.offers.write().await.insert(transfer_id, offer);

        let inner = self.inner.clone();
        let tid_clone = transfer_id_str.clone();
        tokio::spawn(async move {
            let res = execute_friend_send(
                inner.clone(),
                addr,
                transfer_id,
                transfer_secret,
                salt,
                auth_challenge,
                password_key,
                requires_password,
                manifest,
                source_paths,
                cancel_token,
            )
            .await;
            finalize_transfer_state(inner, tid_clone, res).await;
        });

        Ok(transfer_id_str)
    }

    pub async fn send_to_friend_addr(
        &self,
        addr: EndpointAddr,
        paths: Vec<PathBuf>,
        password: Option<String>,
    ) -> Result<String> {
        let friends = self.inner.store.load_friends()?;
        let eid_str = addr.id.to_string();
        let peer_label = friends
            .iter()
            .find(|f| f.endpoint_id == eid_str)
            .map(|f| f.alias.clone())
            .unwrap_or_else(|| format_fingerprint(addr.id.as_bytes()));

        let (manifest, source_paths) = build_manifest(&paths)?;
        let mut transfer_id = [0u8; 16];
        let mut transfer_secret = [0u8; 32];
        let mut salt = [0u8; 16];
        let mut auth_challenge = [0u8; 32];
        rand::thread_rng().fill_bytes(&mut transfer_id);
        rand::thread_rng().fill_bytes(&mut transfer_secret);
        rand::thread_rng().fill_bytes(&mut salt);
        rand::thread_rng().fill_bytes(&mut auth_challenge);

        let clean_pwd = password.as_deref().filter(|p| !p.is_empty());
        let requires_password = clean_pwd.is_some();
        let password_key = derive_session_key(&transfer_secret, &salt, clean_pwd)?;

        let transfer_id_str = uuid::Uuid::from_bytes(transfer_id).to_string();
        let cfg = self.inner.config.read().await.clone();
        let chunk_size = manifest.files.first().map(|f| f.chunk_size).unwrap_or(1_048_576);
        let cancel_token = CancellationToken::new();
        let cancel_reason = Arc::new(AtomicU8::new(CANCEL_REASON_NONE));

        supersede_duplicate_transfers(
            &self.inner,
            &transfer_id_str,
            TransferDirection::Send,
            &manifest.display_name,
            manifest.total_bytes,
            None,
            Some(&peer_label),
        )
        .await;

        let snap = TransferSnapshot {
            id: transfer_id_str.clone(),
            direction: TransferDirection::Send,
            status: TransferStatus::Connecting,
            peer_name: peer_label,
            display_name: manifest.display_name.clone(),
            total_files: manifest.total_files,
            completed_files: 0,
            total_bytes: manifest.total_bytes,
            transferred_bytes: 0,
            verified_bytes: 0,
            speed_bps: 0,
            speed_history: vec![],
            eta_seconds: None,
            connection_kind: ConnectionKind::Unknown,
            chunk_size,
            active_streams: cfg.parallel_streams,
            encrypted_password: requires_password,
            verified_blake3: false,
            resumable: false,
            dest_path: None,
            ticket: None,
            error: None,
        };

        self.inner.active_transfers.write().await.insert(
            transfer_id_str.clone(),
            ActiveTransferControl {
                snapshot: snap.clone(),
                cancel_token: cancel_token.clone(),
                cancel_reason,
                pause_requested: false,
                resume_ticket: None,
                resume_dest_dir: None,
                resume_password: None,
                resume_friend_id: None,
                resume_paths: None,
                is_ticket_offer: true,
            },
        );
        let _ = self.inner.event_tx.send(CoreEvent::TransferUpdated(snap));

        // Register a resumable offer so the friend can reconnect and resume after pause/drop.
        let offer = Arc::new(OutgoingTicketOffer {
            transfer_id,
            transfer_id_str: transfer_id_str.clone(),
            transfer_secret,
            salt,
            auth_challenge,
            password_key,
            requires_password,
            manifest: manifest.clone(),
            source_paths: source_paths.clone(),
            ticket_str: String::new(),
            cancel_token: cancel_token.clone(),
        });
        self.inner.offers.write().await.insert(transfer_id, offer);

        let inner = self.inner.clone();
        let tid_clone = transfer_id_str.clone();
        tokio::spawn(async move {
            let res = execute_friend_send(
                inner.clone(),
                addr,
                transfer_id,
                transfer_secret,
                salt,
                auth_challenge,
                password_key,
                requires_password,
                manifest,
                source_paths,
                cancel_token,
            )
            .await;
            finalize_transfer_state(inner, tid_clone, res).await;
        });

        Ok(transfer_id_str)
    }

    pub async fn list_incoming_offers(&self) -> Vec<IncomingFriendOffer> {
        self.inner
            .pending_friend_offers
            .read()
            .await
            .values()
            .map(|o| o.info.clone())
            .collect()
    }

    pub async fn respond_friend_offer(
        &self,
        offer_id: &str,
        accept: bool,
        dest_dir: Option<PathBuf>,
        password: Option<String>,
    ) -> Result<()> {
        let (pending, remaining) = {
            let mut guard = self.inner.pending_friend_offers.write().await;
            let pending = guard.remove(offer_id).ok_or(CargaisonError::OfferNotFound)?;
            let remaining: Vec<IncomingFriendOffer> =
                guard.values().map(|o| o.info.clone()).collect();
            (pending, remaining)
        };
        let _ = self
            .inner
            .event_tx
            .send(CoreEvent::IncomingOffersUpdated(remaining));

        let cfg = self.inner.config.read().await.clone();
        let final_dest = dest_dir.unwrap_or_else(|| PathBuf::from(&cfg.download_dir));
        let _ = pending.decision_tx.send(PendingFriendDecision {
            accepted: accept,
            dest_dir: Some(final_dest),
            password,
        });
        Ok(())
    }

    pub async fn pause_transfer(&self, id: &str) -> Result<()> {
        let mut guard = self.inner.active_transfers.write().await;
        let ctrl = guard.get_mut(id).ok_or(CargaisonError::OfferNotFound)?;
        if ctrl.snapshot.direction != TransferDirection::Receive && ctrl.resume_ticket.is_none() {
            // Senders wait for reconnect; only receiver side pauses actively
            return Err(CargaisonError::Protocol(
                "Seul le récepteur peut mettre en pause le téléchargement".into(),
            ));
        }
        ctrl.cancel_reason
            .store(CANCEL_REASON_KEEP_PARTIAL, Ordering::SeqCst);
        ctrl.pause_requested = true;
        ctrl.cancel_token.cancel();
        Ok(())
    }

    pub async fn resume_transfer(&self, id: &str) -> Result<String> {
        let (ticket, dest_dir, password, friend_id, paths) = {
            let guard = self.inner.active_transfers.read().await;
            let ctrl = guard.get(id).ok_or(CargaisonError::OfferNotFound)?;
            if !matches!(
                ctrl.snapshot.status,
                TransferStatus::Paused | TransferStatus::Failed
            ) {
                return Err(CargaisonError::Protocol(
                    "Ce transfert ne peut être repris que lorsqu'il est en pause ou en échec"
                        .into(),
                ));
            }
            (
                ctrl.resume_ticket.clone(),
                ctrl.resume_dest_dir.clone(),
                ctrl.resume_password.clone(),
                ctrl.resume_friend_id.clone(),
                ctrl.resume_paths.clone(),
            )
        };

        if let Some(ticket_str) = ticket {
            return self.receive_from_ticket(ticket_str, dest_dir, password).await;
        }
        if let (Some(fid), Some(p)) = (friend_id, paths) {
            if self.inner.active_transfers.write().await.remove(id).is_some() {
                if let Ok(u) = uuid::Uuid::parse_str(id) {
                    self.inner.offers.write().await.remove(u.as_bytes());
                }
                let _ = self
                    .inner
                    .event_tx
                    .send(CoreEvent::TransferRemoved(id.to_string()));
            }
            return self.send_to_friend(fid, p, password).await;
        }
        Err(CargaisonError::Protocol(
            "Reprise impossible pour cette session (demande un nouveau ticket ou relance l'envoi)".into(),
        ))
    }

    pub async fn cancel_transfer(&self, id: &str) -> Result<()> {
        let removed = self
            .inner
            .active_transfers
            .write()
            .await
            .remove(id)
            .ok_or(CargaisonError::OfferNotFound)?;

        removed
            .cancel_reason
            .store(CANCEL_REASON_DELETE_PARTIAL, Ordering::SeqCst);
        removed.cancel_token.cancel();

        if removed.is_ticket_offer {
            if let Ok(u) = uuid::Uuid::parse_str(id) {
                self.inner.offers.write().await.remove(u.as_bytes());
            }
        }

        let _ = self
            .inner
            .event_tx
            .send(CoreEvent::TransferRemoved(id.to_string()));
        Ok(())
    }

    pub async fn dismiss_transfer(&self, id: &str) -> Result<()> {
        let can_remove = {
            let mut guard = self.inner.active_transfers.write().await;
            let Some(ctrl) = guard.get(id) else {
                return Ok(());
            };
            if matches!(
                ctrl.snapshot.status,
                TransferStatus::WaitingPeer
                    | TransferStatus::WaitingAccept
                    | TransferStatus::Connecting
                    | TransferStatus::Transferring
                    | TransferStatus::Verifying
            ) {
                return Err(CargaisonError::Protocol(
                    "Annule le transfert actif avant de le retirer".into(),
                ));
            }
            guard.remove(id);
            true
        };
        if can_remove {
            if let Ok(u) = uuid::Uuid::parse_str(id) {
                self.inner.offers.write().await.remove(u.as_bytes());
            }
            let _ = self
                .inner
                .event_tx
                .send(CoreEvent::TransferRemoved(id.to_string()));
        }
        Ok(())
    }

    pub async fn clear_inactive_transfers(&self) -> Result<Vec<String>> {
        let removed_ids: Vec<String> = {
            let mut guard = self.inner.active_transfers.write().await;
            let ids: Vec<String> = guard
                .iter()
                .filter(|(_, c)| {
                    matches!(
                        c.snapshot.status,
                        TransferStatus::Completed
                            | TransferStatus::Failed
                            | TransferStatus::Cancelled
                    )
                })
                .map(|(id, _)| id.clone())
                .collect();
            for id in &ids {
                guard.remove(id);
            }
            ids
        };

        if !removed_ids.is_empty() {
            let mut offers = self.inner.offers.write().await;
            for id in &removed_ids {
                if let Ok(u) = uuid::Uuid::parse_str(id) {
                    offers.remove(u.as_bytes());
                }
                let _ = self.inner.event_tx.send(CoreEvent::TransferRemoved(id.clone()));
            }
        }
        Ok(removed_ids)
    }

    pub async fn list_transfers(&self) -> Vec<TransferSnapshot> {
        self.inner
            .active_transfers
            .read()
            .await
            .values()
            .map(|c| c.snapshot.clone())
            .collect()
    }

    pub fn list_history(&self) -> Result<Vec<HistoryRecord>> {
        self.inner.store.load_history()
    }

    pub fn clear_history(&self) -> Result<()> {
        self.inner.store.clear_history()?;
        let _ = self.inner.event_tx.send(CoreEvent::HistoryUpdated(vec![]));
        Ok(())
    }

    pub fn remove_history_item(&self, id: &str, finished_at_unix: u64) -> Result<Vec<HistoryRecord>> {
        let list = self.inner.store.remove_history_item(id, finished_at_unix)?;
        let _ = self.inner.event_tx.send(CoreEvent::HistoryUpdated(list.clone()));
        Ok(list)
    }

    pub fn list_friends(&self) -> Result<Vec<FriendEntry>> {
        self.inner.store.load_friends()
    }

    pub fn add_friend(&self, friend_code: &str, alias_override: Option<String>) -> Result<Vec<FriendEntry>> {
        let fc = FriendCode::decode(friend_code)?;
        if fc.endpoint_id == self.inner.endpoint.id() {
            return Err(CargaisonError::InvalidTicket(
                "Tu ne peux pas t'ajouter toi-même".into(),
            ));
        }
        let eid_str = fc.endpoint_id.to_string();
        let alias = alias_override
            .map(|s| s.trim().to_string())
            .filter(|s| !s.is_empty())
            .unwrap_or(fc.display_name);
        let (removed_req, remaining_reqs) = self.inner.store.remove_friend_request(&eid_str)?;
        let mut list =
            self.inner
                .store
                .upsert_friend(fc.endpoint_id, alias, fc.relay_url.clone())?;
        if removed_req.is_some() {
            list = self.inner.store.set_friend_request_state(
                &eid_str,
                Some(true),
                Some(true),
                fc.relay_url.clone(),
            )?;
            let _ = self
                .inner
                .event_tx
                .send(CoreEvent::FriendRequestsUpdated(remaining_reqs));
        }
        let _ = self
            .inner
            .event_tx
            .send(CoreEvent::FriendsUpdated(list.clone()));

        let mut addr = EndpointAddr::new(fc.endpoint_id);
        if let Some(ref r) = fc.relay_url {
            if let Ok(url) = RelayUrl::from_str(r) {
                addr = addr.with_relay_url(url);
            }
        }
        if let Ok(handle) = tokio::runtime::Handle::try_current() {
            let inner_c = self.inner.clone();
            let was_incoming = removed_req.is_some();
            handle.spawn(async move {
                if was_incoming {
                    deliver_friend_request_accepted(inner_c, addr).await;
                } else {
                    let _ = deliver_friend_request_once(inner_c, addr).await;
                }
            });
        }
        Ok(list)
    }

    pub async fn add_friend_by_addr_for_test(
        &self,
        addr: EndpointAddr,
        alias: Option<String>,
    ) -> Result<Vec<FriendEntry>> {
        if addr.id == self.inner.endpoint.id() {
            return Err(CargaisonError::InvalidTicket(
                "Tu ne peux pas t'ajouter toi-même".into(),
            ));
        }
        let eid_str = addr.id.to_string();
        self.inner
            .recent_peer_addrs
            .write()
            .await
            .insert(eid_str.clone(), addr.clone());
        let label = alias
            .map(|s| s.trim().to_string())
            .filter(|s| !s.is_empty())
            .unwrap_or_else(|| format_fingerprint(addr.id.as_bytes()));
        let relay_str = addr.relay_urls().next().map(|u| u.to_string());
        let list = self
            .inner
            .store
            .upsert_friend(addr.id, label, relay_str)?;
        let _ = self
            .inner
            .event_tx
            .send(CoreEvent::FriendsUpdated(list.clone()));
        let inner_c = self.inner.clone();
        tokio::spawn(async move {
            let _ = deliver_friend_request_once(inner_c, addr).await;
        });
        Ok(list)
    }

    pub fn list_incoming_friend_requests(&self) -> Result<Vec<IncomingFriendRequest>> {
        self.inner.store.load_friend_requests()
    }

    pub async fn respond_friend_request(
        &self,
        sender_id: &str,
        accept: bool,
        alias_override: Option<String>,
    ) -> Result<Vec<FriendEntry>> {
        let (removed, remaining) = self.inner.store.remove_friend_request(sender_id)?;
        let _ = self
            .inner
            .event_tx
            .send(CoreEvent::FriendRequestsUpdated(remaining));

        if !accept {
            return self.inner.store.load_friends();
        }

        let req = removed.ok_or(CargaisonError::OfferNotFound)?;
        let eid = EndpointId::from_str(req.sender_id.trim())
            .map_err(|e| CargaisonError::InvalidTicket(e.to_string()))?;
        let alias = alias_override
            .map(|s| s.trim().to_string())
            .filter(|s| !s.is_empty())
            .unwrap_or(req.sender_name);
        self.inner
            .store
            .upsert_friend(eid, alias, req.relay_url.clone())?;
        let friends = self.inner.store.set_friend_request_state(
            &req.sender_id,
            Some(true),
            Some(true),
            req.relay_url.clone(),
        )?;
        let _ = self
            .inner
            .event_tx
            .send(CoreEvent::FriendsUpdated(friends.clone()));

        let addr = resolve_friend_addr(&self.inner, eid, req.relay_url.as_deref()).await;
        let inner_c = self.inner.clone();
        tokio::spawn(async move {
            deliver_friend_request_accepted(inner_c, addr).await;
        });

        Ok(friends)
    }

    pub async fn resend_friend_request(&self, endpoint_id: &str) -> Result<bool> {
        let eid = EndpointId::from_str(endpoint_id.trim())
            .map_err(|e| CargaisonError::InvalidTicket(e.to_string()))?;
        let friends = self.inner.store.load_friends()?;
        let relay = friends
            .iter()
            .find(|f| f.endpoint_id == endpoint_id)
            .and_then(|f| f.relay_url.clone());
        let addr = resolve_friend_addr(&self.inner, eid, relay.as_deref()).await;
        deliver_friend_request_once(self.inner.clone(), addr)
            .await
            .map(|()| true)
    }

    pub fn update_friend(
        &self,
        endpoint_id: &str,
        alias: String,
        auto_accept: bool,
    ) -> Result<Vec<FriendEntry>> {
        let mut friends = self.inner.store.load_friends()?;
        let item = friends
            .iter_mut()
            .find(|f| f.endpoint_id == endpoint_id)
            .ok_or(CargaisonError::OfferNotFound)?;
        if !alias.trim().is_empty() {
            item.alias = alias.trim().to_string();
        }
        item.auto_accept = auto_accept;
        self.inner.store.save_friends(&friends)?;
        let _ = self
            .inner
            .event_tx
            .send(CoreEvent::FriendsUpdated(friends.clone()));
        Ok(friends)
    }

    pub fn remove_friend(&self, endpoint_id: &str) -> Result<Vec<FriendEntry>> {
        let mut friends = self.inner.store.load_friends()?;
        friends.retain(|f| f.endpoint_id != endpoint_id);
        self.inner.store.save_friends(&friends)?;
        let _ = self
            .inner
            .event_tx
            .send(CoreEvent::FriendsUpdated(friends.clone()));
        Ok(friends)
    }

    pub async fn ping_friend(&self, endpoint_id: &str) -> Result<u64> {
        let eid = EndpointId::from_str(endpoint_id.trim())
            .map_err(|e| CargaisonError::InvalidTicket(e.to_string()))?;
        let friends = self.inner.store.load_friends()?;
        let relay = friends
            .iter()
            .find(|f| f.endpoint_id == endpoint_id)
            .and_then(|f| f.relay_url.as_deref());
        let addr = resolve_friend_addr(&self.inner, eid, relay).await;
        let my_name = self.inner.config.read().await.display_name.clone();
        let start = Instant::now();
        let conn = tokio::time::timeout(
            Duration::from_secs(6),
            self.inner.endpoint.connect(addr, CARGAISON_ALPN),
        )
        .await
        .map_err(|_| CargaisonError::Network("Délai dépassé : ami hors ligne".into()))?
        .map_err(|e| CargaisonError::Network(e.to_string()))?;

        let (mut send, mut recv) = conn
            .open_bi()
            .await
            .map_err(|e| CargaisonError::Network(e.to_string()))?;
        write_control(&mut send, &ControlMsg::Ping { sender_name: my_name }).await?;
        let _ = read_control(&mut recv).await?;
        let rtt = start.elapsed().as_millis() as u64;
        conn.close(0u32.into(), b"ping done");
        Ok(rtt)
    }
}

async fn supersede_duplicate_transfers(
    inner: &NodeInner,
    keep_id: &str,
    direction: TransferDirection,
    display_name: &str,
    total_bytes: u64,
    dest_path: Option<&str>,
    peer_match: Option<&str>,
) {
    let mut removed_ids = Vec::new();
    let mut had_running = false;
    {
        let mut guard = inner.active_transfers.write().await;
        let matching_ids: Vec<String> = guard
            .iter()
            .filter(|(id, c)| {
                if id.as_str() == keep_id
                    || c.snapshot.direction != direction
                    || c.snapshot.display_name != display_name
                    || c.snapshot.total_bytes != total_bytes
                {
                    return false;
                }
                match direction {
                    TransferDirection::Receive => {
                        dest_path.is_none() || c.snapshot.dest_path.as_deref() == dest_path
                    }
                    TransferDirection::Send => match peer_match {
                        Some("ticket") => {
                            c.is_ticket_offer
                                && c.resume_friend_id.is_none()
                                && c.snapshot.ticket.is_some()
                        }
                        Some(target_peer) => {
                            c.resume_friend_id.as_deref() == Some(target_peer)
                                || c.snapshot.peer_name == target_peer
                        }
                        None => false,
                    },
                }
            })
            .map(|(id, _)| id.clone())
            .collect();

        for old_id in matching_ids {
            if let Some(ctrl) = guard.remove(&old_id) {
                let is_running = matches!(
                    ctrl.snapshot.status,
                    TransferStatus::WaitingPeer
                        | TransferStatus::WaitingAccept
                        | TransferStatus::Connecting
                        | TransferStatus::Transferring
                        | TransferStatus::Verifying
                );
                if is_running {
                    ctrl.cancel_reason
                        .store(CANCEL_REASON_KEEP_PARTIAL, Ordering::SeqCst);
                    ctrl.cancel_token.cancel();
                    had_running = true;
                }
                removed_ids.push(old_id);
            }
        }
    }

    if !removed_ids.is_empty() {
        let mut offers = inner.offers.write().await;
        for old_id in &removed_ids {
            if let Ok(u) = uuid::Uuid::parse_str(old_id) {
                offers.remove(u.as_bytes());
            }
            let _ = inner.event_tx.send(CoreEvent::TransferRemoved(old_id.clone()));
        }
    }

    if had_running {
        tokio::time::sleep(Duration::from_millis(200)).await;
    }
}

async fn should_cleanup_partial(
    inner: &NodeInner,
    cancel_reason: &AtomicU8,
    transfer_id_str: &str,
    display_name: &str,
    dest_dir: &Path,
) -> bool {
    if cancel_reason.load(Ordering::SeqCst) != CANCEL_REASON_DELETE_PARTIAL {
        return false;
    }
    let dest_str = dest_dir.to_string_lossy();
    let guard = inner.active_transfers.read().await;
    let another_active = guard.iter().any(|(id, c)| {
        id != transfer_id_str
            && c.snapshot.direction == TransferDirection::Receive
            && c.snapshot.display_name == display_name
            && c.snapshot.dest_path.as_deref() == Some(dest_str.as_ref())
    });
    !another_active
}

async fn resolve_friend_addr(
    inner: &NodeInner,
    endpoint_id: EndpointId,
    relay_url: Option<&str>,
) -> EndpointAddr {
    let mut addr = inner
        .recent_peer_addrs
        .read()
        .await
        .get(&endpoint_id.to_string())
        .cloned()
        .unwrap_or_else(|| EndpointAddr::new(endpoint_id));
    if let Some(r) = relay_url {
        if let Ok(url) = RelayUrl::from_str(r) {
            addr = addr.with_relay_url(url);
        }
    }
    addr
}

async fn cache_peer_addr_from_conn(
    inner: &NodeInner,
    conn: &Connection,
    relay_url: Option<&str>,
) {
    let remote_id = conn.remote_id();
    let mut addr = EndpointAddr::new(remote_id)
        .with_addrs(conn.paths().iter().map(|p| p.remote_addr().clone()));
    if let Some(r) = relay_url {
        if let Ok(url) = RelayUrl::from_str(r) {
            addr = addr.with_relay_url(url);
        }
    }
    inner
        .recent_peer_addrs
        .write()
        .await
        .insert(remote_id.to_string(), addr);
}

async fn deliver_friend_request_once(inner: Arc<NodeInner>, addr: EndpointAddr) -> Result<()> {
    let conn = tokio::time::timeout(
        Duration::from_secs(8),
        connect_with_alpn_fallback(&inner.endpoint, addr.clone(), false, &CancellationToken::new()),
    )
    .await
    .map_err(|_| {
        CargaisonError::Network(
            "Ami hors ligne — la demande sera réessayée automatiquement".into(),
        )
    })??;

    let (mut send, mut recv) = conn
        .open_bi()
        .await
        .map_err(|e| CargaisonError::Network(e.to_string()))?;

    let my_name = inner.config.read().await.display_name.clone();
    let my_relay = inner
        .endpoint
        .addr()
        .relay_urls()
        .next()
        .map(|u| u.to_string());

    write_control(
        &mut send,
        &ControlMsg::FriendRequest {
            sender_name: my_name,
            relay_url: my_relay,
        },
    )
    .await?;

    match tokio::time::timeout(Duration::from_secs(6), read_control(&mut recv)).await {
        Ok(Ok(ControlMsg::FriendRequestAck { already_friends, .. })) => {
            let mutual = if already_friends { Some(true) } else { None };
            let updated = inner.store.set_friend_request_state(
                &addr.id.to_string(),
                Some(true),
                mutual,
                None,
            )?;
            let _ = inner.event_tx.send(CoreEvent::FriendsUpdated(updated));
            let _ = send.finish();
            conn.close(0u32.into(), b"friend_req_done");
            Ok(())
        }
        Ok(Ok(_)) => Err(CargaisonError::Protocol(
            "Réponse FriendRequestAck attendue".into(),
        )),
        Ok(Err(e)) => Err(e),
        Err(_) => Err(CargaisonError::Network(
            "Délai dépassé lors de l'envoi de la demande d'ami".into(),
        )),
    }
}

async fn deliver_friend_request_accepted(inner: Arc<NodeInner>, addr: EndpointAddr) {
    let Ok(Ok(conn)) = tokio::time::timeout(
        Duration::from_secs(8),
        connect_with_alpn_fallback(&inner.endpoint, addr, false, &CancellationToken::new()),
    )
    .await
    else {
        return;
    };

    let Ok((mut send, mut recv)) = conn.open_bi().await else {
        return;
    };

    let my_name = inner.config.read().await.display_name.clone();
    let my_relay = inner
        .endpoint
        .addr()
        .relay_urls()
        .next()
        .map(|u| u.to_string());

    if write_control(
        &mut send,
        &ControlMsg::FriendRequestAccepted {
            display_name: my_name,
            relay_url: my_relay,
        },
    )
    .await
    .is_err()
    {
        return;
    }
    let _ = send.finish();
    let _ = tokio::time::timeout(Duration::from_secs(3), read_control(&mut recv)).await;
    conn.close(0u32.into(), b"friend_ack_done");
}

async fn build_node_status(inner: &NodeInner) -> NodeStatus {
    let addr = inner.endpoint.addr();
    let relay_url = addr.relay_urls().next().map(|u| u.to_string());
    let direct_addrs_count = addr.ip_addrs().count();
    let cfg = inner.config.read().await;
    NodeStatus {
        online: !addr.is_empty(),
        relay_connected: relay_url.is_some(),
        relay_url,
        direct_addrs_count,
        mdns_enabled: cfg.enable_mdns,
    }
}

async fn handle_incoming_connection(inner: Arc<NodeInner>, conn: Connection) -> Result<()> {
    let (mut ctrl_send, mut ctrl_recv) = conn
        .accept_bi()
        .await
        .map_err(|e| CargaisonError::Network(e.to_string()))?;
    let first = read_control(&mut ctrl_recv).await?;

    match first {
        ControlMsg::Ping { .. } => {
            let name = inner.config.read().await.display_name.clone();
            write_control(&mut ctrl_send, &ControlMsg::Pong { display_name: name }).await?;
            let _ = ctrl_send.finish();
            Ok(())
        }
        ControlMsg::RequestOffer {
            transfer_id,
            receiver_name,
        } => {
            let offer = inner.offers.read().await.get(&transfer_id).cloned();
            let Some(offer) = offer else {
                write_control(
                    &mut ctrl_send,
                    &ControlMsg::Error {
                        message: "Offre introuvable ou expirée".into(),
                    },
                )
                .await?;
                let _ = ctrl_send.finish();
                let _ = tokio::time::timeout(Duration::from_secs(2), conn.closed()).await;
                return Err(CargaisonError::OfferNotFound);
            };

            let my_name = inner.config.read().await.display_name.clone();
            write_control(
                &mut ctrl_send,
                &ControlMsg::OfferMeta {
                    transfer_id: offer.transfer_id,
                    sender_name: my_name,
                    manifest: offer.manifest.clone(),
                    salt: offer.salt,
                    requires_password: offer.requires_password,
                    auth_challenge: offer.auth_challenge,
                },
            )
            .await?;

            if offer.requires_password {
                match read_control(&mut ctrl_recv).await? {
                    ControlMsg::AuthVerify { password_proof } => {
                        let ok = verify_auth_proof(
                            &offer.password_key,
                            &offer.auth_challenge,
                            &password_proof,
                        );
                        write_control(
                            &mut ctrl_send,
                            &ControlMsg::AuthResult {
                                ok,
                                error: if ok {
                                    None
                                } else {
                                    Some("Mot de passe incorrect".into())
                                },
                            },
                        )
                        .await?;
                        if !ok {
                            let _ = ctrl_send.finish();
                            let _ = tokio::time::timeout(Duration::from_secs(2), conn.closed())
                                .await;
                            return Err(CargaisonError::InvalidPassword);
                        }
                    }
                    _ => return Err(CargaisonError::Protocol("AuthVerify attendu".into())),
                }
            }

            let (stream_count, missing_plan) = match read_control(&mut ctrl_recv).await? {
                ControlMsg::StartTransfer {
                    stream_count,
                    missing_plan,
                } => (stream_count, missing_plan),
                ControlMsg::Error { message } => {
                    conn.close(0u32.into(), b"receiver error");
                    finalize_transfer_state(
                        inner,
                        offer.transfer_id_str.clone(),
                        Err::<(), _>(crate::transfer::receiver_error(message)),
                    ).await;
                    return Ok(());
                }
                _ => return Err(CargaisonError::Protocol("StartTransfer attendu".into())),
            };

            let cfg = inner.config.read().await.clone();
            let peer_display = if receiver_name.trim().is_empty() {
                format_fingerprint(conn.remote_id().as_bytes())
            } else {
                receiver_name
            };
            {
                let mut guard = inner.active_transfers.write().await;
                if let Some(ctrl) = guard.get_mut(&offer.transfer_id_str) {
                    ctrl.snapshot.status = TransferStatus::Transferring;
                    ctrl.snapshot.error = None;
                    ctrl.snapshot.speed_bps = 0;
                    ctrl.snapshot.eta_seconds = None;
                    ctrl.snapshot.peer_name = peer_display.clone();
                }
            }
            let meter = Arc::new(LiveMeter::new(
                offer.manifest.total_bytes,
                0,
                TransferStatus::Transferring,
                peer_display,
            ));
            let _ticker = spawn_meter_ticker(
                offer.transfer_id_str.clone(),
                meter.clone(),
                inner.active_transfers.clone(),
                inner.event_tx.clone(),
                conn.clone(),
            );

            let cipher = SessionCipher::new(offer.password_key);
            let res = run_sender_data_phase(
                conn,
                ctrl_send,
                ctrl_recv,
                offer.transfer_id,
                &offer.manifest,
                &offer.source_paths,
                cipher,
                missing_plan,
                stream_count,
                cfg.parallel_streams,
                meter.clone(),
                offer.cancel_token.clone(),
            )
            .await;

            finalize_transfer_state(inner, offer.transfer_id_str.clone(), res).await;
            Ok(())
        }
        ControlMsg::FriendOffer {
            sender_name,
            transfer_id,
            transfer_secret,
            manifest,
            salt,
            requires_password,
            auth_challenge,
        } => {
            let remote_id = conn.remote_id();
            let remote_id_str = remote_id.to_string();
            let friends = inner.store.load_friends()?;
            let matched_friend = friends.iter().find(|f| f.endpoint_id == remote_id_str);
            let display_sender = matched_friend
                .map(|f| f.alias.clone())
                .unwrap_or(sender_name);
            let auto_accept = matched_friend.is_some_and(|f| f.auto_accept) && !requires_password;

            let transfer_id_str = uuid::Uuid::from_bytes(transfer_id).to_string();
            let cfg = inner.config.read().await.clone();

            let decision = if auto_accept {
                PendingFriendDecision {
                    accepted: true,
                    dest_dir: Some(PathBuf::from(&cfg.download_dir)),
                    password: None,
                }
            } else {
                let (decision_tx, decision_rx) = oneshot::channel();
                let offer_info = IncomingFriendOffer {
                    offer_id: transfer_id_str.clone(),
                    sender_id: remote_id_str,
                    sender_fingerprint: format_fingerprint(remote_id.as_bytes()),
                    sender_name: display_sender.clone(),
                    manifest: manifest.clone(),
                    requires_password,
                    received_at_unix: unix_now(),
                };
                let (all_offers, replaced_txs) = {
                    let mut guard = inner.pending_friend_offers.write().await;
                    let dup_ids: Vec<String> = guard
                        .iter()
                        .filter(|(_, o)| {
                            o.info.sender_id == offer_info.sender_id
                                && o.info.manifest.display_name == offer_info.manifest.display_name
                                && o.info.manifest.total_bytes == offer_info.manifest.total_bytes
                        })
                        .map(|(k, _)| k.clone())
                        .collect();
                    let mut txs = Vec::with_capacity(dup_ids.len());
                    for k in dup_ids {
                        if let Some(old) = guard.remove(&k) {
                            txs.push(old.decision_tx);
                        }
                    }
                    guard.insert(
                        transfer_id_str.clone(),
                        PendingFriendOffer {
                            info: offer_info.clone(),
                            transfer_id,
                            transfer_secret,
                            salt,
                            auth_challenge,
                            decision_tx,
                        },
                    );
                    let list: Vec<IncomingFriendOffer> =
                        guard.values().map(|o| o.info.clone()).collect();
                    (list, txs)
                };
                for tx in replaced_txs {
                    let _ = tx.send(PendingFriendDecision {
                        accepted: false,
                        dest_dir: None,
                        password: None,
                    });
                }
                let _ = inner
                    .event_tx
                    .send(CoreEvent::IncomingFriendOffer(offer_info));
                let _ = inner
                    .event_tx
                    .send(CoreEvent::IncomingOffersUpdated(all_offers));

                match decision_rx.await {
                    Ok(d) => d,
                    Err(_) => PendingFriendDecision {
                        accepted: false,
                        dest_dir: None,
                        password: None,
                    },
                }
            };

            if !decision.accepted {
                write_control(
                    &mut ctrl_send,
                    &ControlMsg::FriendDecision {
                        accepted: false,
                        password_proof: None,
                        error: Some("Refusé par le destinataire".into()),
                    },
                )
                .await?;
                return Ok(());
            }

            let clean_pwd = decision.password.as_deref().filter(|p| requires_password && !p.is_empty());
            if requires_password && clean_pwd.is_none() {
                write_control(
                    &mut ctrl_send,
                    &ControlMsg::FriendDecision {
                        accepted: false,
                        password_proof: None,
                        error: Some("Mot de passe requis".into()),
                    },
                )
                .await?;
                return Err(CargaisonError::InvalidPassword);
            }

            let key = derive_session_key(&transfer_secret, &salt, clean_pwd)?;
            let proof = if requires_password {
                Some(compute_auth_proof(&key, &auth_challenge))
            } else {
                None
            };

            write_control(
                &mut ctrl_send,
                &ControlMsg::FriendDecision {
                    accepted: true,
                    password_proof: proof,
                    error: None,
                },
            )
            .await?;

            // Wait for sender confirmation if password was checked
            if requires_password {
                match read_control(&mut ctrl_recv).await? {
                    ControlMsg::AuthResult { ok: true, .. } => {}
                    ControlMsg::AuthResult { ok: false, error } => {
                        return Err(CargaisonError::Protocol(
                            error.unwrap_or_else(|| "Mot de passe incorrect".into()),
                        ));
                    }
                    _ => return Err(CargaisonError::Protocol("AuthResult attendu".into())),
                }
            }

            let dest_dir = decision
                .dest_dir
                .unwrap_or_else(|| PathBuf::from(&cfg.download_dir));
            let dest_dir_str = dest_dir.to_string_lossy().into_owned();
            let cancel_token = CancellationToken::new();
            let cancel_reason = Arc::new(AtomicU8::new(CANCEL_REASON_NONE));
            let chunk_size = manifest.files.first().map(|f| f.chunk_size).unwrap_or(1_048_576);

            supersede_duplicate_transfers(
                &inner,
                &transfer_id_str,
                TransferDirection::Receive,
                &manifest.display_name,
                manifest.total_bytes,
                Some(&dest_dir_str),
                None,
            )
            .await;

            let mut resume_addr = EndpointAddr::new(remote_id)
                .with_addrs(conn.paths().iter().map(|p| p.remote_addr().clone()));
            if let Some(Some(r)) = matched_friend.map(|f| f.relay_url.as_ref()) {
                if let Ok(url) = RelayUrl::from_str(r) {
                    resume_addr = resume_addr.with_relay_url(url);
                }
            }
            let resume_ticket = TransferTicket {
                endpoint_addr: resume_addr,
                transfer_id,
                transfer_secret,
                has_password: requires_password,
                display_name: manifest.display_name.clone(),
                total_bytes: manifest.total_bytes,
                total_files: manifest.total_files,
            }
            .encode()
            .ok();
            let resume_ticket_for_retry = resume_ticket.clone();

            let snap = TransferSnapshot {
                id: transfer_id_str.clone(),
                direction: TransferDirection::Receive,
                status: TransferStatus::Connecting,
                peer_name: display_sender.clone(),
                display_name: manifest.display_name.clone(),
                total_files: manifest.total_files,
                completed_files: 0,
                total_bytes: manifest.total_bytes,
                transferred_bytes: 0,
                verified_bytes: 0,
                speed_bps: 0,
                speed_history: vec![],
                eta_seconds: None,
                connection_kind: detect_connection_kind(&conn),
                chunk_size,
                active_streams: cfg.parallel_streams,
                encrypted_password: requires_password,
                verified_blake3: false,
                resumable: resume_ticket.is_some(),
                dest_path: Some(dest_dir_str),
                ticket: resume_ticket.clone(),
                error: None,
            };

            inner.active_transfers.write().await.insert(
                transfer_id_str.clone(),
                ActiveTransferControl {
                    snapshot: snap.clone(),
                    cancel_token: cancel_token.clone(),
                    cancel_reason: cancel_reason.clone(),
                    pause_requested: false,
                    resume_ticket,
                    resume_dest_dir: Some(dest_dir.clone()),
                    resume_password: decision.password.clone(),
                    resume_friend_id: None,
                    resume_paths: None,
                    is_ticket_offer: false,
                },
            );
            let _ = inner.event_tx.send(CoreEvent::TransferUpdated(snap));

            let meter = Arc::new(LiveMeter::new(
                manifest.total_bytes,
                0,
                TransferStatus::Connecting,
                display_sender,
            ));
            let _ticker = spawn_meter_ticker(
                transfer_id_str.clone(),
                meter.clone(),
                inner.active_transfers.clone(),
                inner.event_tx.clone(),
                conn.clone(),
            );

            let cipher = SessionCipher::new(key);
            let mut res = run_receiver_data_phase(
                conn,
                ctrl_send,
                ctrl_recv,
                transfer_id,
                &manifest,
                &dest_dir,
                cipher,
                cfg.parallel_streams,
                meter,
                cancel_token.clone(),
                cancel_reason.clone(),
            )
            .await;

            drop(_ticker);
            if matches!(&res, Err(CargaisonError::Network(_) | CargaisonError::RetryResume))
                && !cancel_token.is_cancelled()
            {
                if let Some(rt_str) = resume_ticket_for_retry {
                    if let Ok(rt) = TransferTicket::decode(&rt_str) {
                        tracing::warn!(
                            "Transient P2P error on friend transfer {transfer_id_str}; starting auto-reconnect"
                        );
                        res = execute_ticket_receive_with_options(
                            inner.clone(),
                            rt,
                            dest_dir.clone(),
                            decision.password.clone(),
                            cancel_token.clone(),
                            cancel_reason.clone(),
                            true,
                        )
                        .await
                        .and_then(|opt| {
                            opt.ok_or_else(|| {
                                CargaisonError::Protocol("Chemin de destination manquant".into())
                            })
                        });
                    }
                }
            }

            if matches!(res, Err(CargaisonError::Cancelled))
                && should_cleanup_partial(
                    &inner,
                    &cancel_reason,
                    &transfer_id_str,
                    &manifest.display_name,
                    &dest_dir,
                )
                .await
            {
                cleanup_incomplete_files(&manifest, &dest_dir);
            }

            finalize_transfer_state(inner, transfer_id_str, res.map(Some)).await;
            Ok(())
        }
        ControlMsg::FriendRequest {
            sender_name,
            relay_url,
        } => {
            let remote_id = conn.remote_id();
            let remote_id_str = remote_id.to_string();
            cache_peer_addr_from_conn(&inner, &conn, relay_url.as_deref()).await;

            let my_name = inner.config.read().await.display_name.clone();
            let friends = inner.store.load_friends()?;
            let already_friends = friends.iter().any(|f| f.endpoint_id == remote_id_str);

            if already_friends {
                let updated = inner.store.set_friend_request_state(
                    &remote_id_str,
                    Some(true),
                    Some(true),
                    relay_url,
                )?;
                let _ = inner.event_tx.send(CoreEvent::FriendsUpdated(updated));
                write_control(
                    &mut ctrl_send,
                    &ControlMsg::FriendRequestAck {
                        already_friends: true,
                        display_name: my_name,
                    },
                )
                .await?;
            } else {
                let fp = format_fingerprint(remote_id.as_bytes());
                let clean_name = if sender_name.trim().is_empty() {
                    fp.clone()
                } else {
                    sender_name.trim().to_string()
                };
                let req = IncomingFriendRequest {
                    sender_id: remote_id_str,
                    sender_name: clean_name,
                    sender_fingerprint: fp,
                    relay_url,
                    received_at_unix: unix_now(),
                };
                let updated_reqs = inner.store.upsert_friend_request(req.clone())?;
                let _ = inner
                    .event_tx
                    .send(CoreEvent::IncomingFriendRequest(req));
                let _ = inner
                    .event_tx
                    .send(CoreEvent::FriendRequestsUpdated(updated_reqs));
                write_control(
                    &mut ctrl_send,
                    &ControlMsg::FriendRequestAck {
                        already_friends: false,
                        display_name: my_name,
                    },
                )
                .await?;
            }
            let _ = ctrl_send.finish();
            let _ = tokio::time::timeout(Duration::from_secs(2), conn.closed()).await;
            Ok(())
        }
        ControlMsg::FriendRequestAccepted {
            display_name,
            relay_url,
        } => {
            let remote_id = conn.remote_id();
            let remote_id_str = remote_id.to_string();
            cache_peer_addr_from_conn(&inner, &conn, relay_url.as_deref()).await;

            let friends = inner.store.load_friends()?;
            if friends.iter().any(|f| f.endpoint_id == remote_id_str) {
                let updated = inner.store.set_friend_request_state(
                    &remote_id_str,
                    Some(true),
                    Some(true),
                    relay_url,
                )?;
                let _ = inner.event_tx.send(CoreEvent::FriendsUpdated(updated));
                let _ = inner.event_tx.send(CoreEvent::FriendRequestAccepted {
                    endpoint_id: remote_id_str,
                    display_name,
                });
            }
            let my_name = inner.config.read().await.display_name.clone();
            write_control(&mut ctrl_send, &ControlMsg::Pong { display_name: my_name }).await?;
            let _ = ctrl_send.finish();
            let _ = tokio::time::timeout(Duration::from_secs(2), conn.closed()).await;
            Ok(())
        }
        _ => Err(CargaisonError::Protocol("Message initial non supporté".into())),
    }
}

async fn execute_ticket_receive_with_options(
    inner: Arc<NodeInner>,
    ticket: TransferTicket,
    dest_dir: PathBuf,
    password: Option<String>,
    cancel_token: CancellationToken,
    cancel_reason: Arc<AtomicU8>,
    start_with_retry_delay: bool,
) -> Result<Option<PathBuf>> {
    const RETRY_DELAYS_SECS: &[u64] = &[3, 6, 12, 20, 30];
    let tid_str = uuid::Uuid::from_bytes(ticket.transfer_id).to_string();

    let mut attempts: Vec<(usize, u64)> = Vec::with_capacity(RETRY_DELAYS_SECS.len() + 1);
    if !start_with_retry_delay {
        attempts.push((0, 0));
    }
    for (i, d) in RETRY_DELAYS_SECS.iter().enumerate() {
        attempts.push((i + 1, *d));
    }

    for (attempt, delay) in attempts {
        if attempt > 0 {
            let msg = format!(
                "Reconnexion automatique dans {delay}s (tentative {attempt}/{})…",
                RETRY_DELAYS_SECS.len()
            );
            {
                let mut guard = inner.active_transfers.write().await;
                if let Some(ctrl) = guard.get_mut(&tid_str) {
                    ctrl.snapshot.status = TransferStatus::Connecting;
                    ctrl.snapshot.speed_bps = 0;
                    ctrl.snapshot.eta_seconds = None;
                    ctrl.snapshot.error = Some(msg);
                    let _ = inner
                        .event_tx
                        .send(CoreEvent::TransferUpdated(ctrl.snapshot.clone()));
                }
            }
            tokio::select! {
                _ = cancel_token.cancelled() => return Err(CargaisonError::Cancelled),
                _ = tokio::time::sleep(Duration::from_secs(delay)) => {}
            }
            {
                let mut guard = inner.active_transfers.write().await;
                if let Some(ctrl) = guard.get_mut(&tid_str) {
                    ctrl.snapshot.error = None;
                }
            }
        }

        match execute_ticket_receive_once(
            inner.clone(),
            ticket.clone(),
            dest_dir.clone(),
            password.clone(),
            cancel_token.clone(),
            cancel_reason.clone(),
        )
        .await
        {
            Ok(out) => return Ok(out),
            Err(CargaisonError::RetryResume)
                if !cancel_token.is_cancelled() && attempt < RETRY_DELAYS_SECS.len() =>
            {
                tracing::warn!("Invalid partial data on {tid_str}, retrying without stale blocks");
            }
            Err(CargaisonError::Network(msg))
                if !cancel_token.is_cancelled() && attempt < RETRY_DELAYS_SECS.len() =>
            {
                tracing::warn!("Transient P2P error on {tid_str}: {msg}; scheduling retry");
            }
            Err(err) => return Err(err),
        }
    }

    Err(CargaisonError::Network(
        "Connexion interrompue après plusieurs tentatives de reconnexion".into(),
    ))
}

async fn connect_with_alpn_fallback(
    endpoint: &Endpoint,
    addr: EndpointAddr,
    prefer_blake3: bool,
    cancel: &CancellationToken,
) -> Result<Connection> {
    // v2 authenticates new blocks in flight and compares resumed data with
    // the source. v3 cannot verify any blocks inherited from a previous run.
    let alpns: &[&[u8]] = if prefer_blake3 {
        &[CARGAISON_ALPN, CARGAISON_ALPN_V2]
    } else {
        &[CARGAISON_ALPN_V2, CARGAISON_ALPN]
    };

    for (idx, alpn) in alpns.iter().enumerate() {
        let start = Instant::now();
        let res = tokio::select! {
            _ = cancel.cancelled() => return Err(CargaisonError::Cancelled),
            res = endpoint.connect(addr.clone(), alpn) => res,
        };

        match res {
            Ok(conn) => return Ok(conn),
            Err(err) => {
                if cancel.is_cancelled() {
                    return Err(CargaisonError::Cancelled);
                }
                let err_str = err.to_string();
                let has_next = idx + 1 < alpns.len();
                if !has_next {
                    return Err(CargaisonError::Network(err_str));
                }
                let elapsed = start.elapsed();
                let lower = err_str.to_lowercase();
                let looks_like_alpn_mismatch = elapsed < Duration::from_secs(4)
                    || lower.contains("alpn")
                    || lower.contains("application")
                    || lower.contains("protocol")
                    || lower.contains("closed")
                    || lower.contains("rejected")
                    || lower.contains("crypto")
                    || lower.contains("handshake");
                if !looks_like_alpn_mismatch {
                    return Err(CargaisonError::Network(err_str));
                }
            }
        }
    }

    Err(CargaisonError::Network("Échec de connexion QUIC".into()))
}

async fn execute_ticket_receive_once(
    inner: Arc<NodeInner>,
    ticket: TransferTicket,
    dest_dir: PathBuf,
    password: Option<String>,
    cancel_token: CancellationToken,
    cancel_reason: Arc<AtomicU8>,
) -> Result<Option<PathBuf>> {
    let prefer_blake3 = inner.config.read().await.verify_blake3_on_disk;
    let conn = connect_with_alpn_fallback(
        &inner.endpoint,
        ticket.endpoint_addr.clone(),
        prefer_blake3,
        &cancel_token,
    )
    .await?;

    let (mut ctrl_send, mut ctrl_recv) = conn
        .open_bi()
        .await
        .map_err(|e| CargaisonError::Network(e.to_string()))?;

    let cfg = inner.config.read().await.clone();
    write_control(
        &mut ctrl_send,
        &ControlMsg::RequestOffer {
            transfer_id: ticket.transfer_id,
            receiver_name: cfg.display_name.clone(),
        },
    )
    .await?;

    let (sender_name, manifest, salt, requires_password, auth_challenge) =
        match read_control(&mut ctrl_recv).await? {
            ControlMsg::OfferMeta {
                sender_name,
                manifest,
                salt,
                requires_password,
                auth_challenge,
                ..
            } => (
                sender_name,
                manifest,
                salt,
                requires_password,
                auth_challenge,
            ),
            ControlMsg::Error { message } => return Err(CargaisonError::Protocol(message)),
            _ => return Err(CargaisonError::Protocol("OfferMeta attendu".into())),
        };

    let key = derive_session_key(&ticket.transfer_secret, &salt, password.as_deref())?;

    if requires_password {
        let proof = compute_auth_proof(&key, &auth_challenge);
        write_control(&mut ctrl_send, &ControlMsg::AuthVerify { password_proof: proof }).await?;
        match read_control(&mut ctrl_recv).await? {
            ControlMsg::AuthResult { ok: true, .. } => {}
            ControlMsg::AuthResult { ok: false, .. } => return Err(CargaisonError::InvalidPassword),
            _ => return Err(CargaisonError::Protocol("AuthResult attendu".into())),
        }
    }

    let tid_str = uuid::Uuid::from_bytes(ticket.transfer_id).to_string();
    let chunk_size = manifest.files.first().map(|f| f.chunk_size).unwrap_or(1_048_576);
    {
        let mut guard = inner.active_transfers.write().await;
        if let Some(ctrl) = guard.get_mut(&tid_str) {
            ctrl.snapshot.peer_name = sender_name.clone();
            ctrl.snapshot.display_name = manifest.display_name.clone();
            ctrl.snapshot.total_files = manifest.total_files;
            ctrl.snapshot.total_bytes = manifest.total_bytes;
            ctrl.snapshot.chunk_size = chunk_size;
        }
    }

    let meter = Arc::new(LiveMeter::new(
        manifest.total_bytes,
        0,
        TransferStatus::Connecting,
        sender_name,
    ));
    let _ticker = spawn_meter_ticker(
        tid_str.clone(),
        meter.clone(),
        inner.active_transfers.clone(),
        inner.event_tx.clone(),
        conn.clone(),
    );

    let cipher = SessionCipher::new(key);
    let res = run_receiver_data_phase(
        conn,
        ctrl_send,
        ctrl_recv,
        ticket.transfer_id,
        &manifest,
        &dest_dir,
        cipher,
        cfg.parallel_streams,
        meter,
        cancel_token,
        cancel_reason.clone(),
    )
    .await;

    if matches!(res, Err(CargaisonError::Cancelled))
        && should_cleanup_partial(
            &inner,
            &cancel_reason,
            &tid_str,
            &manifest.display_name,
            &dest_dir,
        )
        .await
    {
        cleanup_incomplete_files(&manifest, &dest_dir);
    }

    res.map(Some)
}

#[allow(clippy::too_many_arguments)]
async fn execute_friend_send(
    inner: Arc<NodeInner>,
    addr: EndpointAddr,
    transfer_id: [u8; 16],
    transfer_secret: [u8; 32],
    salt: [u8; 16],
    auth_challenge: [u8; 32],
    password_key: [u8; 32],
    requires_password: bool,
    manifest: crate::manifest::TransferManifest,
    source_paths: Vec<PathBuf>,
    cancel_token: CancellationToken,
) -> Result<()> {
    let prefer_blake3 = inner.config.read().await.verify_blake3_on_disk;
    let conn = connect_with_alpn_fallback(&inner.endpoint, addr, prefer_blake3, &cancel_token).await?;

    let (mut ctrl_send, mut ctrl_recv) = conn
        .open_bi()
        .await
        .map_err(|e| CargaisonError::Network(e.to_string()))?;

    let cfg = inner.config.read().await.clone();
    let tid_str = uuid::Uuid::from_bytes(transfer_id).to_string();
    {
        let mut guard = inner.active_transfers.write().await;
        if let Some(ctrl) = guard.get_mut(&tid_str) {
            ctrl.snapshot.status = TransferStatus::WaitingAccept;
            ctrl.snapshot.connection_kind = detect_connection_kind(&conn);
            let _ = inner
                .event_tx
                .send(CoreEvent::TransferUpdated(ctrl.snapshot.clone()));
        }
    }

    write_control(
        &mut ctrl_send,
        &ControlMsg::FriendOffer {
            sender_name: cfg.display_name.clone(),
            transfer_id,
            transfer_secret,
            manifest: manifest.clone(),
            salt,
            requires_password,
            auth_challenge,
        },
    )
    .await?;

    let decision = tokio::select! {
        _ = cancel_token.cancelled() => return Err(CargaisonError::Cancelled),
        res = read_control(&mut ctrl_recv) => res?,
    };

    match decision {
        ControlMsg::FriendDecision {
            accepted: false, ..
        } => return Err(CargaisonError::Rejected),
        ControlMsg::FriendDecision {
            accepted: true,
            password_proof,
            ..
        } => {
            if requires_password {
                let ok = password_proof
                    .is_some_and(|p| verify_auth_proof(&password_key, &auth_challenge, &p));
                write_control(
                    &mut ctrl_send,
                    &ControlMsg::AuthResult {
                        ok,
                        error: if ok {
                            None
                        } else {
                            Some("Mot de passe incorrect".into())
                        },
                    },
                )
                .await?;
                if !ok {
                    return Err(CargaisonError::InvalidPassword);
                }
            }
        }
        _ => return Err(CargaisonError::Protocol("FriendDecision attendu".into())),
    }

    let (stream_count, missing_plan) = match read_control(&mut ctrl_recv).await? {
        ControlMsg::StartTransfer {
            stream_count,
            missing_plan,
        } => (stream_count, missing_plan),
        ControlMsg::Error { message } => return Err(crate::transfer::receiver_error(message)),
        _ => return Err(CargaisonError::Protocol("StartTransfer attendu".into())),
    };

    let peer_name = {
        let guard = inner.active_transfers.read().await;
        guard
            .get(&tid_str)
            .map(|c| c.snapshot.peer_name.clone())
            .unwrap_or_else(|| format_fingerprint(conn.remote_id().as_bytes()))
    };

    let meter = Arc::new(LiveMeter::new(
        manifest.total_bytes,
        0,
        TransferStatus::Transferring,
        peer_name,
    ));
    let _ticker = spawn_meter_ticker(
        tid_str,
        meter.clone(),
        inner.active_transfers.clone(),
        inner.event_tx.clone(),
        conn.clone(),
    );

    let cipher = SessionCipher::new(password_key);
    run_sender_data_phase(
        conn,
        ctrl_send,
        ctrl_recv,
        transfer_id,
        &manifest,
        &source_paths,
        cipher,
        missing_plan,
        stream_count,
        cfg.parallel_streams,
        meter,
        cancel_token,
    )
    .await
}

trait FinalOutcome {
    fn dest_path(&self) -> Option<PathBuf>;
}
impl FinalOutcome for () {
    fn dest_path(&self) -> Option<PathBuf> {
        None
    }
}
impl FinalOutcome for Option<PathBuf> {
    fn dest_path(&self) -> Option<PathBuf> {
        self.clone()
    }
}

async fn finalize_transfer_state<T: FinalOutcome>(
    inner: Arc<NodeInner>,
    id: String,
    res: Result<T>,
) {
    let maybe_record: Option<(TransferSnapshot, Option<HistoryRecord>)> = {
        let mut guard = inner.active_transfers.write().await;
        if let Some(ctrl) = guard.get_mut(&id) {
            match &res {
                Ok(out) => {
                    ctrl.snapshot.status = TransferStatus::Completed;
                    ctrl.snapshot.error = None;
                    ctrl.snapshot.transferred_bytes = ctrl.snapshot.total_bytes;
                    ctrl.snapshot.verified_bytes = ctrl.snapshot.total_bytes;
                    ctrl.snapshot.completed_files = ctrl.snapshot.total_files;
                    ctrl.snapshot.verified_blake3 = true;
                    ctrl.snapshot.eta_seconds = Some(0);
                    if let Some(p) = out.dest_path() {
                        ctrl.snapshot.dest_path = Some(p.to_string_lossy().into_owned());
                    }
                    let rec = HistoryRecord {
                        id: ctrl.snapshot.id.clone(),
                        direction: ctrl.snapshot.direction.clone(),
                        peer_name: ctrl.snapshot.peer_name.clone(),
                        display_name: ctrl.snapshot.display_name.clone(),
                        total_bytes: ctrl.snapshot.total_bytes,
                        total_files: ctrl.snapshot.total_files,
                        avg_speed_bps: ctrl.snapshot.speed_bps,
                        status: "completed".into(),
                        error: None,
                        dest_path: ctrl.snapshot.dest_path.clone(),
                        finished_at_unix: unix_now(),
                    };
                    Some((ctrl.snapshot.clone(), Some(rec)))
                }
                Err(CargaisonError::RetryResume | CargaisonError::Paused)
                    if ctrl.snapshot.direction == TransferDirection::Send => {
                    ctrl.snapshot.status = TransferStatus::WaitingPeer;
                    ctrl.snapshot.speed_bps = 0;
                    ctrl.snapshot.eta_seconds = None;
                    ctrl.snapshot.error = res.as_ref().err().map(ToString::to_string);
                    Some((ctrl.snapshot.clone(), None))
                }
                Err(CargaisonError::Cancelled) if ctrl.pause_requested => {
                    ctrl.snapshot.status = TransferStatus::Paused;
                    ctrl.snapshot.speed_bps = 0;
                    ctrl.snapshot.eta_seconds = None;
                    Some((ctrl.snapshot.clone(), None))
                }
                Err(CargaisonError::Cancelled) => {
                    ctrl.snapshot.status = TransferStatus::Cancelled;
                    ctrl.snapshot.speed_bps = 0;
                    ctrl.snapshot.eta_seconds = None;
                    Some((ctrl.snapshot.clone(), None))
                }
                Err(e) => {
                    ctrl.snapshot.status = TransferStatus::Failed;
                    ctrl.snapshot.speed_bps = 0;
                    ctrl.snapshot.eta_seconds = None;
                    ctrl.snapshot.error = Some(e.to_string());
                    let rec = HistoryRecord {
                        id: ctrl.snapshot.id.clone(),
                        direction: ctrl.snapshot.direction.clone(),
                        peer_name: ctrl.snapshot.peer_name.clone(),
                        display_name: ctrl.snapshot.display_name.clone(),
                        total_bytes: ctrl.snapshot.total_bytes,
                        total_files: ctrl.snapshot.total_files,
                        avg_speed_bps: ctrl.snapshot.speed_bps,
                        status: "failed".into(),
                        error: ctrl.snapshot.error.clone(),
                        dest_path: ctrl.snapshot.dest_path.clone(),
                        finished_at_unix: unix_now(),
                    };
                    Some((ctrl.snapshot.clone(), Some(rec)))
                }
            }
        } else {
            None
        }
    };

    if let Some((snap, maybe_hist)) = maybe_record {
        if snap.status == TransferStatus::Cancelled {
            inner.active_transfers.write().await.remove(&id);
            if let Ok(u) = uuid::Uuid::parse_str(&id) {
                inner.offers.write().await.remove(u.as_bytes());
            }
            let _ = inner.event_tx.send(CoreEvent::TransferRemoved(id));
            return;
        }
        if snap.status == TransferStatus::Completed {
            if let Ok(u) = uuid::Uuid::parse_str(&id) {
                inner.offers.write().await.remove(u.as_bytes());
            }
        }
        let _ = inner.event_tx.send(CoreEvent::TransferUpdated(snap));
        if let Some(hist) = maybe_hist {
            if let Ok(list) = inner.store.push_history(hist) {
                let _ = inner.event_tx.send(CoreEvent::HistoryUpdated(list));
            }
        }
    }
}

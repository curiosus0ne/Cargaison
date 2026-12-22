use std::collections::{HashMap, VecDeque};
use std::fs::File;
use std::io::Read;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, AtomicU8, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use iroh::endpoint::Connection;
use iroh::TransportAddr;
use serde::{Deserialize, Serialize};
use tokio::sync::{mpsc, oneshot, RwLock};
use tokio::task::JoinSet;
use tokio_util::task::AbortOnDropHandle;
use tokio_util::sync::CancellationToken;

use crate::crypto::SessionCipher;
use crate::error::{CargaisonError, Result};
use crate::manifest::{sanitize_relative_path, FileEntry, TransferManifest};
use crate::protocol::{
    read_chunk_frame, read_control, write_control, write_stream_end, ChunkFrame, ControlMsg,
    FileMissingPlan, CARGAISON_ALPN_V2, CARGAISON_ALPN_V3,
};
use crate::resume::{
    preallocate_part_file, read_chunk_at, save_checkpoint_bytes, write_chunk_at, ResumeState,
};
use crate::store::TransferDirection;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum TransferStatus {
    WaitingPeer,
    WaitingAccept,
    Connecting,
    Transferring,
    Verifying,
    Paused,
    Completed,
    Failed,
    Cancelled,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum ConnectionKind {
    #[serde(rename = "unknown")]
    Unknown,
    #[serde(rename = "lan")]
    Lan,
    #[serde(rename = "direct_p2p")]
    DirectP2P,
    #[serde(rename = "relay_e2e")]
    RelayE2E,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct TransferSnapshot {
    pub id: String,
    pub direction: TransferDirection,
    pub status: TransferStatus,
    pub peer_name: String,
    pub display_name: String,
    pub total_files: usize,
    pub completed_files: usize,
    pub total_bytes: u64,
    pub transferred_bytes: u64,
    pub verified_bytes: u64,
    pub speed_bps: u64,
    pub speed_history: Vec<u64>,
    pub eta_seconds: Option<u64>,
    pub connection_kind: ConnectionKind,
    pub chunk_size: u32,
    pub active_streams: u8,
    pub encrypted_password: bool,
    pub verified_blake3: bool,
    pub resumable: bool,
    pub dest_path: Option<String>,
    pub ticket: Option<String>,
    pub error: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct OfferCreated {
    pub transfer_id: String,
    pub ticket: String,
    pub manifest: TransferManifest,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct IncomingFriendOffer {
    pub offer_id: String,
    pub sender_id: String,
    pub sender_fingerprint: String,
    pub sender_name: String,
    pub manifest: TransferManifest,
    pub requires_password: bool,
    pub received_at_unix: u64,
}

pub struct OutgoingTicketOffer {
    pub transfer_id: [u8; 16],
    pub transfer_id_str: String,
    pub transfer_secret: [u8; 32],
    pub salt: [u8; 16],
    pub auth_challenge: [u8; 32],
    pub password_key: [u8; 32],
    pub requires_password: bool,
    pub manifest: TransferManifest,
    pub source_paths: Vec<PathBuf>,
    pub ticket_str: String,
    pub cancel_token: CancellationToken,
}

pub struct PendingFriendDecision {
    pub accepted: bool,
    pub dest_dir: Option<PathBuf>,
    pub password: Option<String>,
}

pub struct PendingFriendOffer {
    pub info: IncomingFriendOffer,
    pub transfer_id: [u8; 16],
    pub transfer_secret: [u8; 32],
    pub salt: [u8; 16],
    pub auth_challenge: [u8; 32],
    pub decision_tx: oneshot::Sender<PendingFriendDecision>,
}

pub const CANCEL_REASON_NONE: u8 = 0;
pub const CANCEL_REASON_KEEP_PARTIAL: u8 = 1;
pub const CANCEL_REASON_DELETE_PARTIAL: u8 = 2;

pub struct ActiveTransferControl {
    pub snapshot: TransferSnapshot,
    pub cancel_token: CancellationToken,
    pub cancel_reason: Arc<AtomicU8>,
    pub pause_requested: bool,
    pub resume_ticket: Option<String>,
    pub resume_dest_dir: Option<PathBuf>,
    pub resume_password: Option<String>,
    pub resume_friend_id: Option<String>,
    pub resume_paths: Option<Vec<PathBuf>>,
    pub is_ticket_offer: bool,
}

pub struct LiveMeter {
    transferred: AtomicU64,
    verified_bytes: AtomicU64,
    total_bytes: u64,
    speed_bps: AtomicU64,
    completed_files: AtomicU64,
    connection_kind: RwLock<ConnectionKind>,
    status: RwLock<TransferStatus>,
    speed_history: Mutex<VecDeque<u64>>,
    peer_name: RwLock<String>,
    active_streams: AtomicU64,
}

impl LiveMeter {
    pub fn new(
        total_bytes: u64,
        initial_bytes: u64,
        status: TransferStatus,
        peer_name: String,
    ) -> Self {
        Self {
            transferred: AtomicU64::new(initial_bytes),
            verified_bytes: AtomicU64::new(0),
            total_bytes,
            speed_bps: AtomicU64::new(0),
            completed_files: AtomicU64::new(0),
            connection_kind: RwLock::new(ConnectionKind::Unknown),
            status: RwLock::new(status),
            speed_history: Mutex::new(VecDeque::with_capacity(60)),
            peer_name: RwLock::new(peer_name),
            active_streams: AtomicU64::new(0),
        }
    }

    pub fn add_bytes(&self, delta: u64) {
        self.transferred.fetch_add(delta, Ordering::Relaxed);
    }

    pub fn set_bytes(&self, val: u64) {
        self.transferred.store(val, Ordering::Relaxed);
    }

    pub fn add_verified_bytes(&self, delta: u64) {
        self.verified_bytes.fetch_add(delta, Ordering::Relaxed);
    }

    pub fn set_verified_bytes(&self, val: u64) {
        self.verified_bytes.store(val, Ordering::Relaxed);
    }

    pub fn inc_completed_files(&self) {
        self.completed_files.fetch_add(1, Ordering::Relaxed);
    }

    pub fn set_completed_files(&self, v: u64) {
        self.completed_files.store(v, Ordering::Relaxed);
    }

    pub async fn set_status(&self, s: TransferStatus) {
        *self.status.write().await = s;
    }

    pub async fn set_peer_name(&self, name: String) {
        *self.peer_name.write().await = name;
    }

    pub async fn set_connection_kind(&self, kind: ConnectionKind) {
        *self.connection_kind.write().await = kind;
    }

    pub fn set_active_streams(&self, count: u8) {
        self.active_streams.store(count as u64, Ordering::Relaxed);
    }

    pub fn sample_tick(
        &self,
        prev_bytes: &mut u64,
        elapsed_secs: f64,
    ) -> (u64, u64, Vec<u64>, Option<u64>) {
        let now_bytes = self.transferred.load(Ordering::Relaxed);
        let delta = now_bytes.saturating_sub(*prev_bytes);
        *prev_bytes = now_bytes;

        let inst = if elapsed_secs > 0.001 {
            (delta as f64 / elapsed_secs) as u64
        } else {
            0
        };
        let old_ewma = self.speed_bps.load(Ordering::Relaxed);
        let ewma = if old_ewma == 0 {
            inst
        } else {
            ((old_ewma as f64 * 0.65) + (inst as f64 * 0.35)) as u64
        };
        self.speed_bps.store(ewma, Ordering::Relaxed);

        let mut hist = self.speed_history.lock().unwrap();
        if hist.len() >= 60 {
            hist.pop_front();
        }
        hist.push_back(ewma);
        let history_vec: Vec<u64> = hist.iter().copied().collect();

        let eta = if ewma > 0 && now_bytes < self.total_bytes {
            Some((self.total_bytes - now_bytes) / ewma)
        } else {
            None
        };

        (now_bytes, ewma, history_vec, eta)
    }
}

pub fn detect_connection_kind(conn: &Connection) -> ConnectionKind {
    let paths = conn.paths();
    let mut best = ConnectionKind::Unknown;
    for path in paths.iter() {
        if !path.is_selected() {
            continue;
        }
        match path.remote_addr() {
            TransportAddr::Ip(sock) => {
                let ip = sock.ip();
                let is_lan = match ip {
                    std::net::IpAddr::V4(v4) => {
                        v4.is_private() || v4.is_loopback() || v4.is_link_local()
                    }
                    std::net::IpAddr::V6(v6) => v6.is_loopback() || v6.is_unique_local(),
                };
                return if is_lan {
                    ConnectionKind::Lan
                } else {
                    ConnectionKind::DirectP2P
                };
            }
            TransportAddr::Relay(_) => {
                best = ConnectionKind::RelayE2E;
            }
            _ => {}
        }
    }
    best
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum VerifyMode {
    /// Legacy ALPN v1: full-file linear BLAKE3 over disk contents.
    FullFileDisk,
    /// ALPN v2: 2-level BLAKE3 chunk-Merkle root (`blake3(chunk_0_hash || ... || chunk_n_hash)`),
    /// computed in-flight in RAM during transfer (disk fallback on resumed chunks).
    StreamingChunkTree,
    /// Legacy v3 authenticates only newly received chunks.
    InstantAead,
}

type ChunkHashTable = Vec<Mutex<Vec<Option<[u8; 32]>>>>;

pub fn detect_verify_mode(conn: &Connection) -> VerifyMode {
    let alpn = conn.alpn();
    if alpn == CARGAISON_ALPN_V3 {
        VerifyMode::InstantAead
    } else if alpn == CARGAISON_ALPN_V2 {
        VerifyMode::StreamingChunkTree
    } else {
        VerifyMode::FullFileDisk
    }
}

fn allocate_chunk_hash_table(manifest: &TransferManifest) -> Arc<ChunkHashTable> {
    Arc::new(
        manifest
            .files
            .iter()
            .map(|f| Mutex::new(vec![None; f.total_chunks as usize]))
            .collect(),
    )
}

/// Fast multi-threaded BLAKE3 file hashing using 16 MiB buffered rayon updates.
pub fn hash_file_fast(path: &Path) -> Result<[u8; 32]> {
    hash_file_with_progress(path, None, None)
}

/// Multi-threaded BLAKE3 file hashing reporting live byte progress and honouring cancellation.
pub fn hash_file_with_progress(
    path: &Path,
    meter: Option<&LiveMeter>,
    cancel: Option<&CancellationToken>,
) -> Result<[u8; 32]> {
    let mut f = File::open(path)?;
    let mut hasher = blake3::Hasher::new();
    let mut buf = vec![0u8; 16 * 1024 * 1024];
    loop {
        if cancel.is_some_and(CancellationToken::is_cancelled) {
            return Err(CargaisonError::Cancelled);
        }
        let n = f.read(&mut buf)?;
        if n == 0 {
            break;
        }
        hasher.update_rayon(&buf[..n]);
        if let Some(m) = meter {
            m.add_verified_bytes(n as u64);
        }
    }
    Ok(*hasher.finalize().as_bytes())
}

/// Combines per-chunk BLAKE3 digests captured in-flight into a 2-level Merkle root.
/// Any chunk loaded from a prior `.cargaison.resume` session (`None` slot) is hashed from disk on demand.
fn finalize_chunk_tree_hash(
    entry: &FileEntry,
    file: &File,
    slots: &[Option<[u8; 32]>],
    meter: &LiveMeter,
    cancel: &CancellationToken,
) -> Result<[u8; 32]> {
    if entry.total_chunks == 0 {
        return Ok(*blake3::hash(&[]).as_bytes());
    }

    let mut root = blake3::Hasher::new();
    let mut fallback_buf: Vec<u8> = Vec::new();

    for chunk_idx in 0..entry.total_chunks {
        if cancel.is_cancelled() {
            return Err(CargaisonError::Cancelled);
        }
        let offset = chunk_idx * (entry.chunk_size as u64);
        let plain_len = entry
            .size_bytes
            .saturating_sub(offset)
            .min(entry.chunk_size as u64) as usize;

        if let Some(digest) = slots.get(chunk_idx as usize).copied().flatten() {
            root.update(&digest);
        } else {
            if fallback_buf.len() < plain_len {
                fallback_buf.resize(entry.chunk_size as usize, 0);
            }
            read_chunk_at(file, offset, &mut fallback_buf[..plain_len])?;
            let mut ch = blake3::Hasher::new();
            ch.update_rayon(&fallback_buf[..plain_len]);
            root.update(ch.finalize().as_bytes());
        }
        meter.add_verified_bytes(plain_len as u64);
    }

    Ok(*root.finalize().as_bytes())
}

fn is_transient_fs_lock(e: &std::io::Error) -> bool {
    matches!(
        e.kind(),
        std::io::ErrorKind::PermissionDenied | std::io::ErrorKind::WouldBlock
    ) || matches!(e.raw_os_error(), Some(5 | 32 | 33))
}

/// Renames a `.cargaison.part` file to its final name, retrying up to ~13.5s on
/// transient Windows locks (e.g. Windows Defender / SearchIndexer scanning large files).
fn rename_with_retry(from: &Path, to: &Path) -> Result<()> {
    // Keep an existing destination intact if replacement fails.
    for attempt in 0..40 {
        match std::fs::rename(from, to) {
            Ok(()) => return Ok(()),
            Err(e) if attempt < 39 && is_transient_fs_lock(&e) => {
                let wait_ms = if attempt < 10 {
                    100
                } else if attempt < 20 {
                    250
                } else {
                    500
                };
                std::thread::sleep(Duration::from_millis(wait_ms));
            }
            Err(e) => return Err(CargaisonError::Io(e)),
        }
    }
    Ok(())
}

#[derive(Clone)]
struct ChunkJob {
    file_index: u32,
    chunk_index: u64,
    offset: u64,
    plain_len: u32,
}

struct PreparedSendFrame {
    bytes: Vec<u8>,
    plain_len: u32,
}

fn record_worker_result(
    res: std::result::Result<Result<()>, tokio::task::JoinError>,
    worker_err: &mut Option<CargaisonError>,
    worker_cancel: &CancellationToken,
) {
    let err = match res {
        Ok(Ok(())) => return,
        Ok(Err(e)) => e,
        Err(e) => CargaisonError::Protocol(format!("Join error: {e}")),
    };
    worker_cancel.cancel();
    if worker_err.is_none()
        || (matches!(worker_err, Some(CargaisonError::Cancelled))
            && !matches!(err, CargaisonError::Cancelled))
    {
        *worker_err = Some(err);
    }
}

// Keep Error frames readable by previous versions of the protocol.
pub(crate) fn receiver_error(message: String) -> CargaisonError {
    if message == CargaisonError::Paused.to_string() {
        CargaisonError::Paused
    } else if message == CargaisonError::Cancelled.to_string() {
        CargaisonError::Cancelled
    } else {
        CargaisonError::Protocol(message)
    }
}

/// Executes the sender-side parallel transfer loop after control negotiation (`StartTransfer`).
#[allow(clippy::too_many_arguments)]
pub async fn run_sender_data_phase(
    conn: Connection,
    mut ctrl_send: iroh::endpoint::SendStream,
    mut ctrl_recv: iroh::endpoint::RecvStream,
    transfer_id: [u8; 16],
    manifest: &TransferManifest,
    source_paths: &[PathBuf],
    cipher: SessionCipher,
    missing_plan: Vec<FileMissingPlan>,
    stream_count: u8,
    sender_limit: u8,
    meter: Arc<LiveMeter>,
    cancel: CancellationToken,
) -> Result<()> {
    meter.set_status(TransferStatus::Transferring).await;
    meter.set_connection_kind(detect_connection_kind(&conn)).await;

    let mut jobs = VecDeque::new();
    let mut requested_bytes = 0u64;
    let plan_map: HashMap<u32, Vec<(u64, u64)>> = missing_plan
        .into_iter()
        .map(|p| (p.file_index, p.ranges))
        .collect();

    for entry in &manifest.files {
        let Some(ranges) = plan_map.get(&entry.index) else {
            continue;
        };
        for &(start, end) in ranges {
            let clamped_end = end.min(entry.total_chunks);
            for c_idx in start..clamped_end {
                let offset = c_idx * (entry.chunk_size as u64);
                let plain_len = entry
                    .size_bytes
                    .saturating_sub(offset)
                    .min(entry.chunk_size as u64) as u32;
                requested_bytes = requested_bytes.saturating_add(plain_len as u64);
                jobs.push_back(ChunkJob {
                    file_index: entry.index,
                    chunk_index: c_idx,
                    offset,
                    plain_len,
                });
            }
        }
    }

    let already_done = manifest.total_bytes.saturating_sub(requested_bytes);
    meter.set_bytes(already_done);

    let requested_streams = usize::from(stream_count.clamp(1, 16));
    let effective_streams = requested_streams
        .min(usize::from(sender_limit.max(1)))
        .min(jobs.len().max(1));
    meter.set_active_streams(effective_streams as u8);

    let paths = source_paths.to_vec();
    let entries = manifest.files.clone();
    let sources = tokio::task::spawn_blocking(move || {
        let mut files = Vec::with_capacity(paths.len());
        let mut modified = Vec::with_capacity(paths.len());
        for (path, entry) in paths.iter().zip(entries) {
            let (file, meta) = File::open(path)
                .and_then(|f| f.metadata().map(|m| (f, m)))
                .map_err(|e| format!("Source inaccessible « {} » ({e})", entry.rel_path))?;
            if !meta.is_file() || meta.len() != entry.size_bytes {
                return Err(format!("Source modifiée « {} ». Relancez l'envoi.", entry.rel_path));
            }
            files.push(Arc::new(file));
            modified.push(meta.modified().ok());
        }
        Ok((Arc::new(files), modified))
    }).await.map_err(|e| CargaisonError::Protocol(e.to_string()))?;
    let (opened_files, modified) = match sources {
        Ok(value) => value,
        Err(message) => {
            notify_peer_error(&conn, &mut ctrl_send, &message).await;
            return Err(CargaisonError::Protocol(message));
        }
    };

    let verify_mode = detect_verify_mode(&conn);
    let chunk_hashes: Option<Arc<ChunkHashTable>> = match verify_mode {
        VerifyMode::StreamingChunkTree => Some(allocate_chunk_hash_table(manifest)),
        VerifyMode::FullFileDisk | VerifyMode::InstantAead => None,
    };

    let queue = Arc::new(tokio::sync::Mutex::new(jobs));
    let worker_cancel = cancel.child_token();
    let frame_cap = (effective_streams * 2).clamp(4, 24);
    let (frame_tx, frame_rx) = mpsc::channel::<PreparedSendFrame>(frame_cap);
    let frame_rx = Arc::new(tokio::sync::Mutex::new(frame_rx));

    let prep_workers = effective_streams.clamp(1, 8);
    let mut workers = JoinSet::new();
    for _ in 0..prep_workers {
        let queue_c = queue.clone();
        let files_c = opened_files.clone();
        let cipher_c = cipher.clone();
        let cancel_c = worker_cancel.clone();
        let chunk_hashes_c = chunk_hashes.clone();
        let tx_c = frame_tx.clone();
        let compute_chunk_hash = verify_mode == VerifyMode::StreamingChunkTree;

        workers.spawn(async move {
            loop {
                if cancel_c.is_cancelled() {
                    return Err(CargaisonError::Cancelled);
                }
                let next_job = {
                    let mut guard = queue_c.lock().await;
                    guard.pop_front()
                };
                let Some(job) = next_job else {
                    break;
                };

                let file_handle = files_c
                    .get(job.file_index as usize)
                    .ok_or_else(|| CargaisonError::Protocol("Index de fichier invalide".into()))?
                    .clone();
                let cipher_task = cipher_c.clone();

                let (frame_bytes, maybe_digest) =
                    tokio::task::spawn_blocking(move || -> Result<(Vec<u8>, Option<[u8; 32]>)> {
                        let plen = job.plain_len as usize;
                        let mut frame = vec![0u8; 20 + plen + 16];
                        read_chunk_at(&file_handle, job.offset, &mut frame[20..20 + plen])?;
                        let digest = if compute_chunk_hash {
                            Some(*blake3::hash(&frame[20..20 + plen]).as_bytes())
                        } else {
                            None
                        };
                        let tag = cipher_task.encrypt_chunk_in_place(
                            &transfer_id,
                            job.file_index,
                            job.chunk_index,
                            &mut frame[20..20 + plen],
                        )?;
                        frame[20 + plen..].copy_from_slice(&tag);
                        frame[0..4].copy_from_slice(&job.file_index.to_le_bytes());
                        frame[4..12].copy_from_slice(&job.chunk_index.to_le_bytes());
                        frame[12..16].copy_from_slice(&job.plain_len.to_le_bytes());
                        frame[16..20].copy_from_slice(&((plen + 16) as u32).to_le_bytes());
                        Ok((frame, digest))
                    })
                    .await
                    .map_err(|e| CargaisonError::Protocol(format!("Worker panic: {e}")))??;

                if let (Some(digest), Some(table)) = (maybe_digest, chunk_hashes_c.as_ref()) {
                    if let Some(slot_mutex) = table.get(job.file_index as usize) {
                        let mut guard = slot_mutex.lock().unwrap();
                        if let Some(slot) = guard.get_mut(job.chunk_index as usize) {
                            *slot = Some(digest);
                        }
                    }
                }

                tokio::select! {
                    _ = cancel_c.cancelled() => return Err(CargaisonError::Cancelled),
                    res = tx_c.send(PreparedSendFrame { bytes: frame_bytes, plain_len: job.plain_len }) => {
                        if res.is_err() {
                            return Err(CargaisonError::Cancelled);
                        }
                    }
                }
            }
            Ok::<(), CargaisonError>(())
        });
    }
    drop(frame_tx);

    // Older receivers wait for exactly the requested number of end markers.
    // Only the locally configured number of streams may carry payload.
    for index in 0..requested_streams {
        let conn_c = conn.clone();
        let rx_c = frame_rx.clone();
        let meter_c = meter.clone();
        let cancel_c = worker_cancel.clone();

        workers.spawn(async move {
            let mut stream = tokio::select! {
                _ = cancel_c.cancelled() => return Err(CargaisonError::Cancelled),
                res = conn_c.open_uni() => res.map_err(|e| CargaisonError::Network(e.to_string()))?,
            };

            if index >= effective_streams {
                write_stream_end(&mut stream).await?;
                return stream.finish().map_err(|e| CargaisonError::Network(e.to_string()));
            }

            loop {
                if cancel_c.is_cancelled() {
                    return Err(CargaisonError::Cancelled);
                }
                let next_frame = tokio::select! {
                    _ = cancel_c.cancelled() => return Err(CargaisonError::Cancelled),
                    res = async {
                        let mut guard = rx_c.lock().await;
                        guard.recv().await
                    } => res,
                };
                let Some(frame) = next_frame else {
                    break;
                };

                tokio::select! {
                    _ = cancel_c.cancelled() => return Err(CargaisonError::Cancelled),
                    res = stream.write_all(&frame.bytes) => {
                        res.map_err(|e| CargaisonError::Network(e.to_string()))?;
                    }
                }

                meter_c.add_bytes(frame.plain_len as u64);
            }

            write_stream_end(&mut stream).await?;
            stream
                .finish()
                .map_err(|e| CargaisonError::Network(e.to_string()))?;
            Ok::<(), CargaisonError>(())
        });
    }

    let mut worker_err: Option<CargaisonError> = None;
    while let Some(result) = workers.join_next().await {
        record_worker_result(result, &mut worker_err, &worker_cancel);
    }

    if let Some(err) = worker_err {
        if cancel.is_cancelled() {
            return Err(CargaisonError::Cancelled);
        }
        if let CargaisonError::Network(ref msg) = err {
            if let Ok(Ok(ControlMsg::Error { message })) =
                tokio::time::timeout(Duration::from_secs(3), read_control(&mut ctrl_recv)).await
            {
                conn.close(0u32.into(), b"interrupted");
                return Err(receiver_error(message));
            }
            if msg.contains("stopped by peer") {
                return Err(CargaisonError::Network(
                    "Le destinataire a interrompu la réception (pause, mise en veille, erreur disque ou coupure réseau). La reprise conservera les blocs déjà reçus.".into(),
                ));
            }
        }
        if matches!(err, CargaisonError::Io(_)) {
            notify_peer_error(&conn, &mut ctrl_send, &format!("Lecture source impossible ({err})")).await;
        }
        return Err(err);
    }

    if cancel.is_cancelled() {
        return Err(CargaisonError::Cancelled);
    }

    meter.set_status(TransferStatus::Verifying).await;
    meter.set_verified_bytes(0);
    meter.set_completed_files(0);

    let hashes = match verify_mode {
        VerifyMode::InstantAead => {
            meter.set_verified_bytes(manifest.total_bytes);
            meter.set_completed_files(manifest.total_files as u64);
            Vec::new()
        }
        VerifyMode::StreamingChunkTree => {
            let manifest_files = manifest.files.clone();
            let files_h = opened_files.clone();
            let table_h = chunk_hashes.clone().expect("chunk_hashes present in v2");
            let meter_h = meter.clone();
            let cancel_h = cancel.clone();
            tokio::task::spawn_blocking(move || -> Result<Vec<(u32, [u8; 32])>> {
                let mut out = Vec::with_capacity(manifest_files.len());
                for (idx, entry) in manifest_files.iter().enumerate() {
                    let digest = {
                        let slots = table_h[idx].lock().unwrap();
                        finalize_chunk_tree_hash(entry, &files_h[idx], &slots, &meter_h, &cancel_h)?
                    };
                    meter_h.inc_completed_files();
                    out.push((entry.index, digest));
                }
                Ok(out)
            })
            .await
            .map_err(|e| CargaisonError::Protocol(format!("Hash panic: {e}")))??
        }
        VerifyMode::FullFileDisk => {
            let paths_owned = source_paths.to_vec();
            let meter_h = meter.clone();
            let cancel_h = cancel.clone();
            tokio::task::spawn_blocking(move || -> Result<Vec<(u32, [u8; 32])>> {
                let mut out = Vec::with_capacity(paths_owned.len());
                for (idx, p) in paths_owned.iter().enumerate() {
                    let digest = hash_file_with_progress(p, Some(&meter_h), Some(&cancel_h))?;
                    meter_h.inc_completed_files();
                    out.push((idx as u32, digest));
                }
                Ok(out)
            })
            .await
            .map_err(|e| CargaisonError::Protocol(format!("Hash panic: {e}")))??
        }
    };

    for (idx, file) in opened_files.iter().enumerate() {
        let entry = &manifest.files[idx];
        let unchanged = file.metadata().is_ok_and(|m| {
            m.len() == entry.size_bytes && m.modified().ok() == modified[idx]
        });
        if !unchanged {
            let message = format!("Source modifiée « {} ». Relancez l'envoi.", entry.rel_path);
            notify_peer_error(&conn, &mut ctrl_send, &message).await;
            return Err(CargaisonError::Protocol(message));
        }
    }
    write_control(&mut ctrl_send, &ControlMsg::FileHashes { hashes }).await?;
    ctrl_send
        .finish()
        .map_err(|e| CargaisonError::Network(e.to_string()))?;

    let final_msg = tokio::select! {
        _ = cancel.cancelled() => return Err(CargaisonError::Cancelled),
        res = read_control(&mut ctrl_recv) => res?,
    };
    match final_msg {
        ControlMsg::TransferComplete { verified: true, .. } => {
            meter.set_verified_bytes(manifest.total_bytes);
            meter.set_completed_files(manifest.total_files as u64);
            meter.set_status(TransferStatus::Completed).await;
            conn.close(0u32.into(), b"done");
            Ok(())
        }
        ControlMsg::TransferComplete { verified: false, error: Some(reason) }
            if reason == CargaisonError::RetryResume.to_string() =>
        {
            conn.close(0u32.into(), b"retry");
            Err(CargaisonError::RetryResume)
        }
        ControlMsg::Error { message } => {
            conn.close(0u32.into(), b"interrupted");
            Err(receiver_error(message))
        }
        ControlMsg::TransferComplete {
            verified: false,
            error,
        } => Err(CargaisonError::Protocol(error.unwrap_or_else(|| {
            "Vérification d'intégrité échouée chez le destinataire".into()
        }))),
        _ => Err(CargaisonError::Protocol(
            "Réponse finale inattendue du destinataire".into(),
        )),
    }
}

async fn notify_peer_error(conn: &Connection, send: &mut iroh::endpoint::SendStream, message: &str) {
    let frame = ControlMsg::Error { message: message.to_owned() };
    let _ = tokio::time::timeout(Duration::from_secs(2), write_control(send, &frame)).await;
    let _ = send.finish();
    let _ = tokio::time::timeout(Duration::from_secs(2), conn.closed()).await;
}

struct ReceiverFileTarget {
    final_path: PathBuf,
    part_path: PathBuf,
    part_file: Arc<File>,
    resume: Mutex<ResumeState>,
    remaining_chunks: AtomicU64,
}

fn prepare_receiver_targets(
    transfer_id: [u8; 16],
    manifest: &TransferManifest,
    dest_dir: &Path,
    verify_mode: VerifyMode,
) -> Result<(Vec<ReceiverFileTarget>, Vec<FileMissingPlan>, u64, u64)> {
    std::fs::create_dir_all(dest_dir)?;

    for dir_rel in &manifest.directories {
        let clean = sanitize_relative_path(dir_rel)?;
        std::fs::create_dir_all(dest_dir.join(clean))?;
    }

    let mut targets = Vec::with_capacity(manifest.files.len());
    let mut missing_plan = Vec::new();
    let mut already_bytes = 0u64;
    let mut total_missing_chunks = 0u64;

    for entry in &manifest.files {
        let clean = sanitize_relative_path(&entry.rel_path)?;
        let final_path = dest_dir.join(clean);
        if let Some(parent) = final_path.parent() {
            std::fs::create_dir_all(parent)?;
        }

        let part_path = ResumeState::part_path(&final_path);
        let mut resume = ResumeState::load_or_new(
            &final_path,
            transfer_id,
            &entry.rel_path,
            entry.index,
            entry.size_bytes,
            entry.chunk_size,
            entry.total_chunks,
        )?;
        if verify_mode == VerifyMode::InstantAead {
            resume.bitmap.fill(0);
        }
        already_bytes = already_bytes.saturating_add(resume.completed_bytes());

        let ranges = resume.missing_ranges();
        let missing_count: u64 = ranges.iter().map(|(a, b)| b - a).sum();
        total_missing_chunks = total_missing_chunks.saturating_add(missing_count);
        if !ranges.is_empty() {
            missing_plan.push(FileMissingPlan {
                file_index: entry.index,
                ranges,
            });
        }

        let part_file = Arc::new(preallocate_part_file(&part_path, entry.size_bytes)?);
        targets.push(ReceiverFileTarget {
            final_path,
            part_path,
            part_file,
            resume: Mutex::new(resume),
            remaining_chunks: AtomicU64::new(missing_count),
        });
    }

    Ok((targets, missing_plan, already_bytes, total_missing_chunks))
}

/// Executes the receiver-side parallel reception, decryption, positional write, resume tracking, and BLAKE3 verification.
#[allow(clippy::too_many_arguments)]
pub async fn run_receiver_data_phase(
    conn: Connection,
    mut ctrl_send: iroh::endpoint::SendStream,
    mut ctrl_recv: iroh::endpoint::RecvStream,
    transfer_id: [u8; 16],
    manifest: &TransferManifest,
    dest_dir: &Path,
    cipher: SessionCipher,
    stream_count: u8,
    meter: Arc<LiveMeter>,
    cancel: CancellationToken,
    cancel_reason: Arc<AtomicU8>,
) -> Result<PathBuf> {
    let verify_mode = detect_verify_mode(&conn);
    meter.set_status(TransferStatus::Connecting).await;
    meter.set_connection_kind(detect_connection_kind(&conn)).await;

    let manifest_prep = manifest.clone();
    let dest_prep = dest_dir.to_path_buf();
    let prep_res = tokio::task::spawn_blocking(move || {
        prepare_receiver_targets(transfer_id, &manifest_prep, &dest_prep, verify_mode)
    })
    .await
    .map_err(|e| CargaisonError::Protocol(format!("Prep panic: {e}")))?;

    let (targets, missing_plan, already_bytes, total_missing_chunks) = match prep_res {
        Ok(prepared) => prepared,
        Err(e) => {
            let reason = format!("Préparation impossible chez le destinataire ({e})");
            notify_peer_error(&conn, &mut ctrl_send, &reason).await;
            return Err(e);
        }
    };

    let chunk_hashes: Option<Arc<ChunkHashTable>> = match verify_mode {
        VerifyMode::StreamingChunkTree => Some(allocate_chunk_hash_table(manifest)),
        VerifyMode::FullFileDisk | VerifyMode::InstantAead => None,
    };

    let targets = Arc::new(targets);
    meter.set_bytes(already_bytes);

    let effective_streams = if total_missing_chunks == 0 {
        1
    } else {
        (stream_count as usize)
            .clamp(1, 16)
            .min(total_missing_chunks as usize) as u8
    };
    meter.set_active_streams(effective_streams);
    meter.set_status(TransferStatus::Transferring).await;
    meter.set_connection_kind(detect_connection_kind(&conn)).await;

    write_control(
        &mut ctrl_send,
        &ControlMsg::StartTransfer {
            stream_count: effective_streams,
            missing_plan,
        },
    )
    .await?;

    let worker_cancel = cancel.child_token();

    let (ckpt_tx, mut ckpt_rx) = mpsc::channel::<(PathBuf, Vec<u8>)>(64);
    let ckpt_handle = tokio::spawn(async move {
        while let Some((first_fp, first_bytes)) = ckpt_rx.recv().await {
            let mut batch: HashMap<PathBuf, Vec<u8>> = HashMap::new();
            batch.insert(first_fp, first_bytes);
            while let Ok((fp, bytes)) = ckpt_rx.try_recv() {
                batch.insert(fp, bytes);
            }
            let _ = tokio::task::spawn_blocking(move || {
                for (fp, bytes) in batch {
                    let _ = save_checkpoint_bytes(&fp, &bytes, false);
                }
            })
            .await;
        }
    });

    let frame_cap = (effective_streams as usize * 2).clamp(4, 24);
    let (frame_tx, frame_rx) = mpsc::channel::<(u32, u64, u32, Vec<u8>)>(frame_cap);
    let frame_rx = Arc::new(tokio::sync::Mutex::new(frame_rx));

    let mut workers = JoinSet::new();
    let remaining = Arc::new(AtomicU64::new(total_missing_chunks));
    let all_received = CancellationToken::new();
    let files = Arc::new(manifest.files.clone());
    for _ in 0..effective_streams {
        let conn_c = conn.clone();
        let cancel_c = worker_cancel.clone();
        let manifest_files = files.clone();
        let remaining = remaining.clone();
        let all_received = all_received.clone();
        let tx_c = frame_tx.clone();

        workers.spawn(async move {
            let mut recv = tokio::select! {
                // Older senders may open fewer streams than requested.
                _ = all_received.cancelled() => return Ok(()),
                _ = cancel_c.cancelled() => return Err(CargaisonError::Cancelled),
                res = conn_c.accept_uni() => res.map_err(|e| CargaisonError::Network(e.to_string()))?,
            };

            loop {
                if cancel_c.is_cancelled() {
                    return Err(CargaisonError::Cancelled);
                }
                let frame = tokio::select! {
                    _ = cancel_c.cancelled() => return Err(CargaisonError::Cancelled),
                    res = read_chunk_frame(&mut recv) => res?,
                };

                match frame {
                    ChunkFrame::End => break,
                    ChunkFrame::Data {
                        file_index,
                        chunk_index,
                        plain_len,
                        ciphertext,
                    } => {
                        let entry = manifest_files.get(file_index as usize).ok_or_else(|| {
                            CargaisonError::Protocol("Index de fichier invalide reçu".into())
                        })?;
                        if chunk_index >= entry.total_chunks {
                            return Err(CargaisonError::Protocol("Index de bloc hors limites".into()));
                        }
                        let offset = chunk_index * (entry.chunk_size as u64);
                        let expected_len = entry
                            .size_bytes
                            .saturating_sub(offset)
                            .min(entry.chunk_size as u64) as u32;
                        if plain_len != expected_len {
                            return Err(CargaisonError::Protocol(
                                "Longueur de bloc incohérente".into(),
                            ));
                        }

                        tokio::select! {
                            _ = cancel_c.cancelled() => return Err(CargaisonError::Cancelled),
                            res = tx_c.send((file_index, chunk_index, plain_len, ciphertext)) => {
                                if res.is_err() {
                                    return Err(CargaisonError::Cancelled);
                                }
                                if remaining.fetch_sub(1, Ordering::Relaxed) == 1 {
                                    all_received.cancel();
                                }
                            }
                        }
                    }
                }
            }
            Ok::<(), CargaisonError>(())
        });
    }
    drop(frame_tx);

    let write_workers = (effective_streams as usize).clamp(2, 8);
    for _ in 0..write_workers {
        let rx_c = frame_rx.clone();
        let targets_c = targets.clone();
        let cipher_c = cipher.clone();
        let meter_c = meter.clone();
        let cancel_c = worker_cancel.clone();
        let manifest_files = files.clone();
        let chunk_hashes_c = chunk_hashes.clone();
        let ckpt_tx_c = ckpt_tx.clone();
        let compute_chunk_hash = verify_mode == VerifyMode::StreamingChunkTree;

        workers.spawn(async move {
            loop {
                if cancel_c.is_cancelled() {
                    return Err(CargaisonError::Cancelled);
                }
                let item = tokio::select! {
                    _ = cancel_c.cancelled() => return Err(CargaisonError::Cancelled),
                    res = async {
                        let mut guard = rx_c.lock().await;
                        guard.recv().await
                    } => res,
                };
                let Some((file_index, chunk_index, plain_len, mut ciphertext)) = item else {
                    break;
                };

                let entry = &manifest_files[file_index as usize];
                let offset = chunk_index * (entry.chunk_size as u64);
                let target = &targets_c[file_index as usize];
                let part_file = target.part_file.clone();
                let cipher_task = cipher_c.clone();

                let maybe_digest =
                    tokio::task::spawn_blocking(move || -> Result<Option<[u8; 32]>> {
                        cipher_task.decrypt_chunk_in_place(
                            &transfer_id,
                            file_index,
                            chunk_index,
                            plain_len,
                            &mut ciphertext,
                        )?;
                        let digest = if compute_chunk_hash {
                            Some(*blake3::hash(&ciphertext).as_bytes())
                        } else {
                            None
                        };
                        write_chunk_at(&part_file, offset, &ciphertext)?;
                        Ok(digest)
                    })
                    .await
                    .map_err(|e| CargaisonError::Protocol(format!("Worker panic: {e}")))??;

                if let (Some(digest), Some(table)) = (maybe_digest, chunk_hashes_c.as_ref()) {
                    if let Some(slot_mutex) = table.get(file_index as usize) {
                        let mut guard = slot_mutex.lock().unwrap();
                        if let Some(slot) = guard.get_mut(chunk_index as usize) {
                            *slot = Some(digest);
                        }
                    }
                }

                {
                    let mut rs = target.resume.lock().unwrap();
                    if rs.is_done(chunk_index) {
                        return Err(CargaisonError::Protocol("Bloc reçu en double".into()));
                    }
                    rs.mark_done(chunk_index);
                    let left = target.remaining_chunks.fetch_sub(1, Ordering::Relaxed) - 1;
                    if left.is_multiple_of(32) {
                        if let Ok(bytes) = rs.to_bytes() {
                            let _ = ckpt_tx_c.try_send((target.final_path.clone(), bytes));
                        }
                    }
                }

                meter_c.add_bytes(plain_len as u64);
            }
            Ok::<(), CargaisonError>(())
        });
    }

    // The control stream can report a source error before the first data
    // stream opens. Keep a single read alive across all worker completions.
    let mut control = Box::pin(read_control(&mut ctrl_recv));
    let mut early_hashes = None;
    let mut worker_err = None;
    while !workers.is_empty() {
        tokio::select! {
            result = workers.join_next() => {
                if let Some(result) = result {
                    record_worker_result(result, &mut worker_err, &worker_cancel);
                }
            }
            msg = &mut control, if early_hashes.is_none() && worker_err.is_none() => {
                match msg {
                    Ok(ControlMsg::FileHashes { hashes }) => early_hashes = Some(hashes),
                    Ok(ControlMsg::Error { message }) => {
                        worker_err = Some(CargaisonError::Protocol(message));
                        conn.close(0u32.into(), b"source error");
                    }
                    Ok(_) => worker_err = Some(CargaisonError::Protocol("FileHashes attendu".into())),
                    Err(e) => worker_err = Some(e),
                }
                if worker_err.is_some() {
                    worker_cancel.cancel();
                }
            }
        }
    }
    if worker_err.is_none() && targets.iter().any(|t| !t.resume.lock().unwrap().is_complete()) {
        worker_err = Some(CargaisonError::Network("Réception incomplète, blocs manquants".into()));
    }
    drop(ckpt_tx);
    let _ = ckpt_handle.await;

    if let Some(err) = worker_err {
        let reason = if cancel.is_cancelled() {
            if cancel_reason.load(Ordering::SeqCst) == CANCEL_REASON_KEEP_PARTIAL {
                CargaisonError::Paused.to_string()
            } else {
                CargaisonError::Cancelled.to_string()
            }
        } else {
            err.to_string()
        };
        // Notify the sender before slow checkpoint I/O can mask a user pause.
        let _ = tokio::time::timeout(
            Duration::from_secs(2),
            write_control(&mut ctrl_send, &ControlMsg::Error { message: reason }),
        )
        .await;
        let _ = ctrl_send.finish();
        let snapshots: Vec<(PathBuf, Vec<u8>)> = targets
            .iter()
            .filter_map(|t| {
                let rs = t.resume.lock().unwrap();
                rs.to_bytes().ok().map(|b| (t.final_path.clone(), b))
            })
            .collect();
        let _ = tokio::task::spawn_blocking(move || {
            for (fp, bytes) in snapshots {
                let _ = save_checkpoint_bytes(&fp, &bytes, true);
            }
        })
        .await;

        let _ = tokio::time::timeout(Duration::from_secs(2), conn.closed()).await;

        return if cancel.is_cancelled() {
            Err(CargaisonError::Cancelled)
        } else {
            Err(err)
        };
    }

    meter.set_status(TransferStatus::Verifying).await;
    meter.set_verified_bytes(0);
    meter.set_completed_files(0);

    let remote_hashes_fut = async {
        if let Some(hashes) = early_hashes {
            return Ok(hashes);
        }
        let msg = tokio::select! {
            _ = cancel.cancelled() => return Err(CargaisonError::Cancelled),
            res = control => res?,
        };
        match msg {
            ControlMsg::FileHashes { hashes } => Ok(hashes),
            ControlMsg::Error { message } => Err(CargaisonError::Protocol(message)),
            _ => Err(CargaisonError::Protocol("Trame FileHashes attendue".into())),
        }
    };
    if verify_mode == VerifyMode::InstantAead {
        remote_hashes_fut.await?;
        meter.set_verified_bytes(manifest.total_bytes);
        meter.set_completed_files(manifest.total_files as u64);
    } else {
        let targets_verify = targets.clone();
        let files_verify = manifest.files.clone();
        let table_verify = chunk_hashes.clone();
        let meter_verify = meter.clone();
        let cancel_verify = cancel.clone();

        let local_hashes_fut = async move {
            tokio::task::spawn_blocking(move || -> Result<Vec<(u32, [u8; 32])>> {
                let mut out = Vec::with_capacity(files_verify.len());
                for (idx, entry) in files_verify.iter().enumerate() {
                    if cancel_verify.is_cancelled() {
                        return Err(CargaisonError::Cancelled);
                    }
                    let target = &targets_verify[idx];
                    let actual = match verify_mode {
                        VerifyMode::StreamingChunkTree => {
                            let table = table_verify.as_ref().expect("chunk_hashes present in v2");
                            let slots = table[idx].lock().unwrap();
                            finalize_chunk_tree_hash(
                                entry,
                                &target.part_file,
                                &slots,
                                &meter_verify,
                                &cancel_verify,
                            )?
                        }
                        VerifyMode::FullFileDisk => hash_file_with_progress(
                            &target.part_path,
                            Some(&meter_verify),
                            Some(&cancel_verify),
                        )?,
                        VerifyMode::InstantAead => unreachable!(),
                    };
                    meter_verify.inc_completed_files();
                    out.push((entry.index, actual));
                }
                Ok(out)
            })
            .await
            .map_err(|e| CargaisonError::Protocol(format!("Verify panic: {e}")))?
        };

        let verify_pair = tokio::try_join!(remote_hashes_fut, local_hashes_fut);
        let (remote_hashes, local_hashes) = match verify_pair {
            Ok(pair) => pair,
            Err(e) => {
                if !matches!(e, CargaisonError::Cancelled) {
                    let _ = tokio::time::timeout(
                        Duration::from_millis(800),
                        write_control(
                            &mut ctrl_send,
                            &ControlMsg::TransferComplete {
                                verified: false,
                                error: Some(e.to_string()),
                            },
                        ),
                    )
                    .await;
                    let _ = ctrl_send.finish();
                    let _ = tokio::time::timeout(Duration::from_millis(400), conn.closed()).await;
                }
                return Err(e);
            }
        };

        let verify_cmp_res: Result<()> = (|| {
            let hash_map: HashMap<u32, [u8; 32]> = remote_hashes.into_iter().collect();
            let local_map: HashMap<u32, [u8; 32]> = local_hashes.into_iter().collect();
            let mut repair = false;
            for (index, entry) in manifest.files.iter().enumerate() {
                let expected = hash_map.get(&entry.index).ok_or_else(|| {
                    CargaisonError::Protocol(format!("Hash manquant pour {}", entry.rel_path))
                })?;
                let actual = local_map.get(&entry.index).ok_or_else(|| {
                    CargaisonError::Protocol(format!("Hash local manquant pour {}", entry.rel_path))
                })?;
                if actual != expected {
                    // Never let a failed bitmap poison subsequent attempts.
                    let checkpoint = ResumeState::resume_path(&targets[index].final_path);
                    match std::fs::remove_file(checkpoint) {
                        Ok(()) => {}
                        Err(e) if e.kind() == std::io::ErrorKind::NotFound => {}
                        Err(e) => return Err(e.into()),
                    }
                    if already_bytes == 0 {
                        return Err(CargaisonError::IntegrityMismatch(entry.rel_path.clone()));
                    }
                    repair = true;
                }
            }
            if repair {
                return Err(CargaisonError::RetryResume);
            }
            Ok(())
        })();

        if let Err(e) = verify_cmp_res {
            let _ = tokio::time::timeout(
                Duration::from_millis(800),
                write_control(
                    &mut ctrl_send,
                    &ControlMsg::TransferComplete {
                        verified: false,
                        error: Some(e.to_string()),
                    },
                ),
            )
            .await;
            let _ = ctrl_send.finish();
            let _ = tokio::time::timeout(Duration::from_millis(400), conn.closed()).await;
            return Err(e);
        }
    }

    let final_targets = Arc::try_unwrap(targets).map_err(|_| {
        CargaisonError::Protocol("Des descripteurs de fichiers sont encore ouverts".into())
    })?;

    let finalized = tokio::task::spawn_blocking(move || -> Result<()> {
        for target in final_targets {
            drop(target.part_file);
            rename_with_retry(&target.part_path, &target.final_path)?;
            let rpath = ResumeState::resume_path(&target.final_path);
            if rpath.exists() {
                let _ = std::fs::remove_file(rpath);
            }
        }
        Ok(())
    })
    .await
    .map_err(|e| CargaisonError::Protocol(format!("Rename panic: {e}")))?;
    if let Err(e) = finalized {
        notify_peer_error(&conn, &mut ctrl_send, &format!("Finalisation impossible chez le destinataire ({e})")).await;
        return Err(e);
    }

    // At this point the verified files are already at their final paths.
    // Losing the acknowledgement must not trigger a second download.
    let ack = write_control(
        &mut ctrl_send,
        &ControlMsg::TransferComplete {
            verified: true,
            error: None,
        },
    )
    .await;
    if ack.is_ok() && ctrl_send.finish().is_ok() {
        let _ = tokio::time::timeout(Duration::from_secs(3), conn.closed()).await;
    } else {
        tracing::warn!("Final acknowledgement lost after successful local verification");
    }

    meter.set_verified_bytes(manifest.total_bytes);
    meter.set_status(TransferStatus::Completed).await;

    let top_name = manifest
        .display_name
        .split(" et ")
        .next()
        .unwrap_or(&manifest.display_name);
    let candidate = dest_dir.join(top_name);
    if candidate.exists() {
        Ok(candidate)
    } else {
        Ok(dest_dir.to_path_buf())
    }
}

pub fn cleanup_incomplete_files(manifest: &TransferManifest, dest_dir: &Path) {
    for entry in &manifest.files {
        if let Ok(clean) = sanitize_relative_path(&entry.rel_path) {
            let final_path = dest_dir.join(clean);
            let ppath = ResumeState::part_path(&final_path);
            let rpath = ResumeState::resume_path(&final_path);
            let _ = std::fs::remove_file(ppath);
            let _ = std::fs::remove_file(rpath);
        }
    }
}

pub fn spawn_meter_ticker(
    transfer_id: String,
    meter: Arc<LiveMeter>,
    active_map: Arc<RwLock<HashMap<String, ActiveTransferControl>>>,
    event_tx: mpsc::UnboundedSender<crate::node::CoreEvent>,
    conn: Connection,
) -> AbortOnDropHandle<()> {
    AbortOnDropHandle::new(tokio::spawn(async move {
        let mut prev_bytes = meter.transferred.load(Ordering::Relaxed);
        let mut last = Instant::now();
        let mut ticker = tokio::time::interval(Duration::from_millis(150));
        let mut tick_idx: u64 = 0;
        loop {
            ticker.tick().await;
            let now = Instant::now();
            let elapsed = now.duration_since(last).as_secs_f64();
            last = now;

            if tick_idx == 0 || tick_idx.is_multiple_of(10) {
                meter
                    .set_connection_kind(detect_connection_kind(&conn))
                    .await;
            }
            tick_idx = tick_idx.wrapping_add(1);

            let (transferred_bytes, speed_bps, speed_history, eta_seconds) =
                meter.sample_tick(&mut prev_bytes, elapsed);
            let status = *meter.status.read().await;
            let conn_kind = *meter.connection_kind.read().await;
            let peer_name = meter.peer_name.read().await.clone();
            let completed_files = meter.completed_files.load(Ordering::Relaxed) as usize;
            let verified_bytes = meter.verified_bytes.load(Ordering::Relaxed);
            let active_streams = meter.active_streams.load(Ordering::Relaxed) as u8;

            let maybe_snap = {
                let mut guard = active_map.write().await;
                if let Some(ctrl) = guard.get_mut(&transfer_id) {
                    if !matches!(
                        ctrl.snapshot.status,
                        TransferStatus::Completed
                            | TransferStatus::Failed
                            | TransferStatus::Cancelled
                            | TransferStatus::Paused
                    ) {
                        ctrl.snapshot.status = status;
                        ctrl.snapshot.peer_name = peer_name;
                        ctrl.snapshot.transferred_bytes = transferred_bytes;
                        ctrl.snapshot.verified_bytes = verified_bytes;
                        ctrl.snapshot.speed_bps = speed_bps;
                        ctrl.snapshot.speed_history = speed_history;
                        ctrl.snapshot.eta_seconds = eta_seconds;
                        ctrl.snapshot.connection_kind = conn_kind;
                        ctrl.snapshot.completed_files = completed_files;
                        ctrl.snapshot.active_streams = active_streams;
                    }
                    Some(ctrl.snapshot.clone())
                } else {
                    None
                }
            };

            if let Some(snap) = maybe_snap {
                let is_terminal = matches!(
                    snap.status,
                    TransferStatus::Completed
                        | TransferStatus::Failed
                        | TransferStatus::Cancelled
                        | TransferStatus::Paused
                );
                let _ = event_tx.send(crate::node::CoreEvent::TransferUpdated(snap));
                if is_terminal {
                    break;
                }
            } else {
                break;
            }
        }
    }))
}

#[cfg(test)]
mod tests {
    use super::ConnectionKind;

    #[test]
    fn failed_rename_preserves_existing_file() {
        let dir = tempfile::tempdir().unwrap();
        let dest = dir.path().join("report.txt");
        std::fs::write(&dest, "previous").unwrap();
        assert!(super::rename_with_retry(&dir.path().join("missing.part"), &dest).is_err());
        assert_eq!(std::fs::read(dest).unwrap(), b"previous");
    }

    #[test]
    fn connection_kind_serializes_with_expected_ui_keys() {
        assert_eq!(
            serde_json::to_string(&ConnectionKind::Unknown).unwrap(),
            "\"unknown\""
        );
        assert_eq!(
            serde_json::to_string(&ConnectionKind::Lan).unwrap(),
            "\"lan\""
        );
        assert_eq!(
            serde_json::to_string(&ConnectionKind::DirectP2P).unwrap(),
            "\"direct_p2p\""
        );
        assert_eq!(
            serde_json::to_string(&ConnectionKind::RelayE2E).unwrap(),
            "\"relay_e2e\""
        );
    }
}

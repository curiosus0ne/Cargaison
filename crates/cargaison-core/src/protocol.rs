use iroh::endpoint::{RecvStream, SendStream};
use serde::{Deserialize, Serialize};

use crate::error::{CargaisonError, Result};
use crate::manifest::TransferManifest;

pub const CARGAISON_ALPN: &[u8] = b"/cargaison/transfer/1";
pub const CARGAISON_ALPN_V2: &[u8] = b"/cargaison/transfer/2";
pub const CARGAISON_ALPN_V3: &[u8] = b"/cargaison/transfer/3";
const MAX_CONTROL_FRAME_BYTES: usize = 16 * 1024 * 1024;
const MAX_CHUNK_CIPHERTEXT_BYTES: usize = 16 * 1024 * 1024;
pub const STREAM_END_SENTINEL: u32 = u32::MAX;

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct FileMissingPlan {
    pub file_index: u32,
    /// Half-open chunk ranges `[start, end)` still missing on receiver.
    pub ranges: Vec<(u64, u64)>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub enum ControlMsg {
    RequestOffer {
        transfer_id: [u8; 16],
        receiver_name: String,
    },
    OfferMeta {
        transfer_id: [u8; 16],
        sender_name: String,
        manifest: TransferManifest,
        salt: [u8; 16],
        requires_password: bool,
        auth_challenge: [u8; 32],
    },
    AuthVerify {
        password_proof: [u8; 32],
    },
    AuthResult {
        ok: bool,
        error: Option<String>,
    },
    FriendOffer {
        sender_name: String,
        transfer_id: [u8; 16],
        transfer_secret: [u8; 32],
        manifest: TransferManifest,
        salt: [u8; 16],
        requires_password: bool,
        auth_challenge: [u8; 32],
    },
    FriendDecision {
        accepted: bool,
        password_proof: Option<[u8; 32]>,
        error: Option<String>,
    },
    StartTransfer {
        stream_count: u8,
        missing_plan: Vec<FileMissingPlan>,
    },
    FileHashes {
        hashes: Vec<(u32, [u8; 32])>,
    },
    TransferComplete {
        verified: bool,
        error: Option<String>,
    },
    Ping {
        sender_name: String,
    },
    Pong {
        display_name: String,
    },
    Error {
        message: String,
    },
    FriendRequest {
        sender_name: String,
        relay_url: Option<String>,
    },
    FriendRequestAck {
        already_friends: bool,
        display_name: String,
    },
    FriendRequestAccepted {
        display_name: String,
        relay_url: Option<String>,
    },
}

pub async fn write_control(send: &mut SendStream, msg: &ControlMsg) -> Result<()> {
    let bytes =
        postcard::to_stdvec(msg).map_err(|e| CargaisonError::Serialization(e.to_string()))?;
    if bytes.len() > MAX_CONTROL_FRAME_BYTES {
        return Err(CargaisonError::Protocol(
            "Trame de contrôle trop volumineuse".into(),
        ));
    }
    let len = (bytes.len() as u32).to_le_bytes();
    send.write_all(&len)
        .await
        .map_err(|e| CargaisonError::Network(e.to_string()))?;
    send.write_all(&bytes)
        .await
        .map_err(|e| CargaisonError::Network(e.to_string()))?;
    Ok(())
}

pub async fn read_control(recv: &mut RecvStream) -> Result<ControlMsg> {
    let mut len_buf = [0u8; 4];
    recv.read_exact(&mut len_buf)
        .await
        .map_err(|e| CargaisonError::Network(e.to_string()))?;
    let len = u32::from_le_bytes(len_buf) as usize;
    if len == 0 || len > MAX_CONTROL_FRAME_BYTES {
        return Err(CargaisonError::Protocol(format!(
            "Taille de trame invalide : {len}"
        )));
    }
    let mut buf = vec![0u8; len];
    recv.read_exact(&mut buf)
        .await
        .map_err(|e| CargaisonError::Network(e.to_string()))?;
    postcard::from_bytes(&buf).map_err(|e| CargaisonError::Serialization(e.to_string()))
}

pub async fn write_chunk_frame(
    send: &mut SendStream,
    file_index: u32,
    chunk_index: u64,
    plain_len: u32,
    ciphertext: &[u8],
) -> Result<()> {
    let mut header = [0u8; 20];
    header[0..4].copy_from_slice(&file_index.to_le_bytes());
    header[4..12].copy_from_slice(&chunk_index.to_le_bytes());
    header[12..16].copy_from_slice(&plain_len.to_le_bytes());
    header[16..20].copy_from_slice(&(ciphertext.len() as u32).to_le_bytes());
    send.write_all(&header)
        .await
        .map_err(|e| CargaisonError::Network(e.to_string()))?;
    send.write_all(ciphertext)
        .await
        .map_err(|e| CargaisonError::Network(e.to_string()))?;
    Ok(())
}

pub async fn write_stream_end(send: &mut SendStream) -> Result<()> {
    let sentinel = STREAM_END_SENTINEL.to_le_bytes();
    send.write_all(&sentinel)
        .await
        .map_err(|e| CargaisonError::Network(e.to_string()))?;
    Ok(())
}

pub enum ChunkFrame {
    Data {
        file_index: u32,
        chunk_index: u64,
        plain_len: u32,
        ciphertext: Vec<u8>,
    },
    End,
}

pub async fn read_chunk_frame(recv: &mut RecvStream) -> Result<ChunkFrame> {
    let mut first4 = [0u8; 4];
    recv.read_exact(&mut first4)
        .await
        .map_err(|e| CargaisonError::Network(e.to_string()))?;
    let file_index = u32::from_le_bytes(first4);
    if file_index == STREAM_END_SENTINEL {
        return Ok(ChunkFrame::End);
    }

    let mut rest = [0u8; 16];
    recv.read_exact(&mut rest)
        .await
        .map_err(|e| CargaisonError::Network(e.to_string()))?;
    let chunk_index = u64::from_le_bytes(rest[0..8].try_into().unwrap());
    let plain_len = u32::from_le_bytes(rest[8..12].try_into().unwrap());
    let cipher_len = u32::from_le_bytes(rest[12..16].try_into().unwrap()) as usize;

    if cipher_len == 0 || cipher_len > MAX_CHUNK_CIPHERTEXT_BYTES {
        return Err(CargaisonError::Protocol(format!(
            "Taille de bloc chiffré invalide : {cipher_len}"
        )));
    }

    let mut ciphertext = vec![0u8; cipher_len];
    recv.read_exact(&mut ciphertext)
        .await
        .map_err(|e| CargaisonError::Network(e.to_string()))?;

    Ok(ChunkFrame::Data {
        file_index,
        chunk_index,
        plain_len,
        ciphertext,
    })
}

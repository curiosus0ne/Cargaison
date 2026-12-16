use argon2::{Algorithm, Argon2, Params, Version};
use chacha20poly1305::{
    aead::{Aead, AeadInPlace, KeyInit, Payload},
    XChaCha20Poly1305, XNonce,
};
use zeroize::{Zeroize, ZeroizeOnDrop};

use crate::error::{CargaisonError, Result};

const KEY_CONTEXT: &str = "cargaison v1 session chunk key";
const NONCE_CONTEXT: &str = "cargaison v1 chunk nonce";
const AUTH_CONTEXT: &str = "cargaison v1 auth proof";

#[derive(Clone, Zeroize, ZeroizeOnDrop)]
pub struct SessionCipher {
    key: [u8; 32],
}

impl SessionCipher {
    pub fn new(key: [u8; 32]) -> Self {
        Self { key }
    }

    pub fn key(&self) -> &[u8; 32] {
        &self.key
    }

    pub fn encrypt_chunk(
        &self,
        transfer_id: &[u8; 16],
        file_index: u32,
        chunk_index: u64,
        plaintext: &[u8],
    ) -> Result<Vec<u8>> {
        let cipher = XChaCha20Poly1305::new((&self.key).into());
        let nonce_bytes = chunk_nonce(transfer_id, file_index, chunk_index);
        let nonce = XNonce::from_slice(&nonce_bytes);
        let aad = chunk_aad(transfer_id, file_index, chunk_index, plaintext.len() as u32);
        cipher
            .encrypt(
                nonce,
                Payload {
                    msg: plaintext,
                    aad: &aad,
                },
            )
            .map_err(|_| CargaisonError::Protocol("Échec de chiffrement de bloc".into()))
    }

    pub fn decrypt_chunk(
        &self,
        transfer_id: &[u8; 16],
        file_index: u32,
        chunk_index: u64,
        plain_len: u32,
        ciphertext: &[u8],
    ) -> Result<Vec<u8>> {
        let cipher = XChaCha20Poly1305::new((&self.key).into());
        let nonce_bytes = chunk_nonce(transfer_id, file_index, chunk_index);
        let nonce = XNonce::from_slice(&nonce_bytes);
        let aad = chunk_aad(transfer_id, file_index, chunk_index, plain_len);
        cipher
            .decrypt(
                nonce,
                Payload {
                    msg: ciphertext,
                    aad: &aad,
                },
            )
            .map_err(|_| {
                CargaisonError::Protocol(
                    "Échec d'authentification cryptographique du bloc (AEAD)".into(),
                )
            })
    }

    pub fn encrypt_chunk_in_place(
        &self,
        transfer_id: &[u8; 16],
        file_index: u32,
        chunk_index: u64,
        buf: &mut [u8],
    ) -> Result<[u8; 16]> {
        let cipher = XChaCha20Poly1305::new((&self.key).into());
        let nonce_bytes = chunk_nonce(transfer_id, file_index, chunk_index);
        let nonce = XNonce::from_slice(&nonce_bytes);
        let aad = chunk_aad(transfer_id, file_index, chunk_index, buf.len() as u32);
        let tag = cipher
            .encrypt_in_place_detached(nonce, &aad, buf)
            .map_err(|_| CargaisonError::Protocol("Échec de chiffrement de bloc".into()))?;
        let mut out = [0u8; 16];
        out.copy_from_slice(tag.as_slice());
        Ok(out)
    }

    pub fn decrypt_chunk_in_place(
        &self,
        transfer_id: &[u8; 16],
        file_index: u32,
        chunk_index: u64,
        plain_len: u32,
        buf: &mut Vec<u8>,
    ) -> Result<()> {
        let plen = plain_len as usize;
        if buf.len() != plen + 16 {
            return Err(CargaisonError::Protocol(
                "Longueur de bloc chiffré invalide (AEAD)".into(),
            ));
        }
        let cipher = XChaCha20Poly1305::new((&self.key).into());
        let nonce_bytes = chunk_nonce(transfer_id, file_index, chunk_index);
        let nonce = XNonce::from_slice(&nonce_bytes);
        let aad = chunk_aad(transfer_id, file_index, chunk_index, plain_len);
        let (ct_slice, tag_slice) = buf.split_at_mut(plen);
        let tag = chacha20poly1305::Tag::from_slice(tag_slice);
        cipher
            .decrypt_in_place_detached(nonce, &aad, ct_slice, tag)
            .map_err(|_| {
                CargaisonError::Protocol(
                    "Échec d'authentification cryptographique du bloc (AEAD)".into(),
                )
            })?;
        buf.truncate(plen);
        Ok(())
    }
}

pub fn derive_session_key(
    transfer_secret: &[u8; 32],
    salt: &[u8; 16],
    password: Option<&str>,
) -> Result<[u8; 32]> {
    let mut hasher = blake3::Hasher::new_derive_key(KEY_CONTEXT);
    hasher.update(transfer_secret);
    hasher.update(salt);

    if let Some(pwd) = password {
        if pwd.is_empty() {
            return Err(CargaisonError::InvalidPassword);
        }
        let params = Params::new(65_536, 3, 1, Some(32))
            .map_err(|e| CargaisonError::Protocol(format!("Argon2 params invalides: {e}")))?;
        let argon2 = Argon2::new(Algorithm::Argon2id, Version::V0x13, params);
        let mut pwd_key = [0u8; 32];
        argon2
            .hash_password_into(pwd.as_bytes(), salt, &mut pwd_key)
            .map_err(|e| CargaisonError::Protocol(format!("Erreur Argon2id: {e}")))?;
        hasher.update(&pwd_key);
        pwd_key.zeroize();
    }

    let mut out = [0u8; 32];
    hasher.finalize_xof().fill(&mut out);
    Ok(out)
}

pub fn compute_auth_proof(key: &[u8; 32], challenge: &[u8; 32]) -> [u8; 32] {
    let mut hasher = blake3::Hasher::new_derive_key(AUTH_CONTEXT);
    hasher.update(key);
    hasher.update(challenge);
    *hasher.finalize().as_bytes()
}

pub fn verify_auth_proof(key: &[u8; 32], challenge: &[u8; 32], proof: &[u8; 32]) -> bool {
    let expected = compute_auth_proof(key, challenge);
    let mut diff = 0u8;
    for (a, b) in expected.iter().zip(proof.iter()) {
        diff |= a ^ b;
    }
    diff == 0
}

pub fn chunk_nonce(transfer_id: &[u8; 16], file_index: u32, chunk_index: u64) -> [u8; 24] {
    let mut hasher = blake3::Hasher::new_derive_key(NONCE_CONTEXT);
    hasher.update(transfer_id);
    hasher.update(&file_index.to_le_bytes());
    hasher.update(&chunk_index.to_le_bytes());
    let mut nonce = [0u8; 24];
    hasher.finalize_xof().fill(&mut nonce);
    nonce
}

pub fn chunk_aad(
    transfer_id: &[u8; 16],
    file_index: u32,
    chunk_index: u64,
    plain_len: u32,
) -> [u8; 32] {
    let mut aad = [0u8; 32];
    aad[0..16].copy_from_slice(transfer_id);
    aad[16..20].copy_from_slice(&file_index.to_le_bytes());
    aad[20..28].copy_from_slice(&chunk_index.to_le_bytes());
    aad[28..32].copy_from_slice(&plain_len.to_le_bytes());
    aad
}

pub fn format_fingerprint(endpoint_id_bytes: &[u8; 32]) -> String {
    let hash = blake3::hash(endpoint_id_bytes);
    let b = hash.as_bytes();
    format!(
        "{:02X}{:02X}-{:02X}{:02X}-{:02X}{:02X}-{:02X}{:02X}",
        b[0], b[1], b[2], b[3], b[4], b[5], b[6], b[7]
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn roundtrip_and_tamper_detection() {
        let secret = [7u8; 32];
        let salt = [3u8; 16];
        let transfer_id = [9u8; 16];
        let key = derive_session_key(&secret, &salt, None).unwrap();
        let cipher = SessionCipher::new(key);

        let data = b"Cargaison encrypted chunk payload 123456";
        let mut ct = cipher.encrypt_chunk(&transfer_id, 0, 42, data).unwrap();
        let pt = cipher
            .decrypt_chunk(&transfer_id, 0, 42, data.len() as u32, &ct)
            .unwrap();
        assert_eq!(pt, data);

        // Wrong chunk index must fail AEAD check
        assert!(cipher
            .decrypt_chunk(&transfer_id, 0, 43, data.len() as u32, &ct)
            .is_err());

        // Bit flip in ciphertext must fail AEAD check
        ct[0] ^= 0x01;
        assert!(cipher
            .decrypt_chunk(&transfer_id, 0, 42, data.len() as u32, &ct)
            .is_err());
    }

    #[test]
    fn argon2_password_proof_verification() {
        let secret = [11u8; 32];
        let salt = [22u8; 16];
        let challenge = [44u8; 32];

        let key_ok = derive_session_key(&secret, &salt, Some("MonSuperMotDePasse!")).unwrap();
        let key_bad = derive_session_key(&secret, &salt, Some("MauvaisMotDePasse")).unwrap();

        let proof_ok = compute_auth_proof(&key_ok, &challenge);
        let proof_bad = compute_auth_proof(&key_bad, &challenge);

        assert!(verify_auth_proof(&key_ok, &challenge, &proof_ok));
        assert!(!verify_auth_proof(&key_ok, &challenge, &proof_bad));
    }

    #[test]
    fn in_place_crypto_matches_allocating_roundtrip() {
        let secret = [5u8; 32];
        let salt = [8u8; 16];
        let transfer_id = [12u8; 16];
        let key = derive_session_key(&secret, &salt, None).unwrap();
        let cipher = SessionCipher::new(key);

        let data = b"Zero-copy XChaCha20-Poly1305 in-place payload verification!";
        let expected_ct = cipher.encrypt_chunk(&transfer_id, 2, 99, data).unwrap();

        let mut buf = data.to_vec();
        let tag = cipher
            .encrypt_chunk_in_place(&transfer_id, 2, 99, &mut buf)
            .unwrap();
        buf.extend_from_slice(&tag);
        assert_eq!(buf, expected_ct);

        let mut bad = buf.clone();
        *bad.last_mut().unwrap() ^= 0x80;
        assert!(cipher
            .decrypt_chunk_in_place(&transfer_id, 2, 99, data.len() as u32, &mut bad)
            .is_err());

        cipher
            .decrypt_chunk_in_place(&transfer_id, 2, 99, data.len() as u32, &mut buf)
            .unwrap();
        assert_eq!(buf, data);
    }
}

use data_encoding::BASE64URL_NOPAD;
use iroh::{EndpointAddr, EndpointId};
use serde::{Deserialize, Serialize};

use crate::error::{CargaisonError, Result};

const TICKET_PREFIX: &str = "CARG1-";
const FRIEND_PREFIX: &str = "CARG-AMI1-";

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct TransferTicket {
    pub endpoint_addr: EndpointAddr,
    pub transfer_id: [u8; 16],
    pub transfer_secret: [u8; 32],
    pub has_password: bool,
    pub display_name: String,
    pub total_bytes: u64,
    pub total_files: usize,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct TicketPreview {
    pub transfer_id: String,
    pub sender_id: String,
    pub display_name: String,
    pub total_bytes: u64,
    pub total_files: usize,
    pub has_password: bool,
}

impl TransferTicket {
    pub fn encode(&self) -> Result<String> {
        let bytes = postcard::to_stdvec(self)
            .map_err(|e| CargaisonError::Serialization(e.to_string()))?;
        Ok(format!("{TICKET_PREFIX}{}", BASE64URL_NOPAD.encode(&bytes)))
    }

    pub fn decode(raw: &str) -> Result<Self> {
        let trimmed = raw.trim();
        let payload = trimmed.strip_prefix(TICKET_PREFIX).ok_or_else(|| {
            CargaisonError::InvalidTicket(
                "Le ticket doit commencer par CARG1-".into(),
            )
        })?;
        let bytes = BASE64URL_NOPAD.decode(payload.as_bytes()).map_err(|_| {
            CargaisonError::InvalidTicket("Encodage Base64url invalide".into())
        })?;
        postcard::from_bytes(&bytes).map_err(|_| {
            CargaisonError::InvalidTicket("Ticket corrompu ou tronqué".into())
        })
    }

    pub fn preview(&self) -> TicketPreview {
        TicketPreview {
            transfer_id: uuid::Uuid::from_bytes(self.transfer_id).to_string(),
            sender_id: self.endpoint_addr.id.to_string(),
            display_name: self.display_name.clone(),
            total_bytes: self.total_bytes,
            total_files: self.total_files,
            has_password: self.has_password,
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct FriendCode {
    pub endpoint_id: EndpointId,
    pub display_name: String,
    pub relay_url: Option<String>,
}

impl FriendCode {
    pub fn encode(&self) -> Result<String> {
        let bytes = postcard::to_stdvec(self)
            .map_err(|e| CargaisonError::Serialization(e.to_string()))?;
        Ok(format!("{FRIEND_PREFIX}{}", BASE64URL_NOPAD.encode(&bytes)))
    }

    pub fn decode(raw: &str) -> Result<Self> {
        let trimmed = raw.trim();
        let payload = trimmed.strip_prefix(FRIEND_PREFIX).ok_or_else(|| {
            CargaisonError::InvalidTicket(
                "Le code ami doit commencer par CARG-AMI1-".into(),
            )
        })?;
        let bytes = BASE64URL_NOPAD.decode(payload.as_bytes()).map_err(|_| {
            CargaisonError::InvalidTicket("Encodage Base64url invalide".into())
        })?;
        postcard::from_bytes(&bytes).map_err(|_| {
            CargaisonError::InvalidTicket("Code ami corrompu ou tronqué".into())
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use iroh::SecretKey;

    #[test]
    fn ticket_and_friend_code_roundtrip() {
        let sk = SecretKey::from_bytes(&[5u8; 32]);
        let eid = sk.public();
        let addr = EndpointAddr::new(eid);

        let ticket = TransferTicket {
            endpoint_addr: addr,
            transfer_id: [1u8; 16],
            transfer_secret: [2u8; 32],
            has_password: true,
            display_name: "ArchiveJeu".into(),
            total_bytes: 9_876_543_210,
            total_files: 42,
        };

        let encoded = ticket.encode().unwrap();
        assert!(encoded.starts_with("CARG1-"));
        let decoded = TransferTicket::decode(&encoded).unwrap();
        assert_eq!(decoded.endpoint_addr.id, eid);
        assert_eq!(decoded.total_bytes, 9_876_543_210);
        assert!(decoded.has_password);

        let fc = FriendCode {
            endpoint_id: eid,
            display_name: "Julien".into(),
            relay_url: Some("https://euw1-1.relay.iroh.network./".into()),
        };
        let fc_str = fc.encode().unwrap();
        assert!(fc_str.starts_with("CARG-AMI1-"));
        let fc_dec = FriendCode::decode(&fc_str).unwrap();
        assert_eq!(fc_dec.endpoint_id, eid);
        assert_eq!(fc_dec.display_name, "Julien");

        assert!(TransferTicket::decode("INVALID-123").is_err());
        assert!(FriendCode::decode("CARG1-abc").is_err());
    }
}

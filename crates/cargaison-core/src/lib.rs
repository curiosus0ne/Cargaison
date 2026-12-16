pub mod crypto;
pub mod error;
pub mod manifest;
pub mod node;
pub mod protocol;
pub mod resume;
pub mod store;
pub mod ticket;
pub mod transfer;

pub use error::{CargaisonError, Result};
pub use manifest::{LocalPathSummary, TransferManifest};
pub use node::{CargaisonNode, CoreEvent, IdentityInfo, NodeStatus};
pub use protocol::{CARGAISON_ALPN, CARGAISON_ALPN_V2, CARGAISON_ALPN_V3};
pub use store::{AppConfig, FriendEntry, HistoryRecord, IncomingFriendRequest, TransferDirection};
pub use ticket::{FriendCode, TicketPreview, TransferTicket};
pub use transfer::{
    ConnectionKind, IncomingFriendOffer, OfferCreated, TransferSnapshot, TransferStatus,
};

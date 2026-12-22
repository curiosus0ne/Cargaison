use thiserror::Error;

pub type Result<T> = std::result::Result<T, CargaisonError>;

#[derive(Debug, Error)]
pub enum CargaisonError {
    #[error("Erreur d'entrée/sortie : {0}")]
    Io(#[from] std::io::Error),

    #[error("Erreur réseau P2P : {0}")]
    Network(String),

    #[error("Erreur de protocole : {0}")]
    Protocol(String),

    #[error("Ticket ou code ami invalide : {0}")]
    InvalidTicket(String),

    #[error("Mot de passe requis ou incorrect")]
    InvalidPassword,

    #[error("Échec de vérification d'intégrité BLAKE3 pour {0}")]
    IntegrityMismatch(String),

    #[error("Reprise invalide, nouvelle réception des fichiers concernés")]
    RetryResume,

    #[error("Chemin de fichier invalide ou dangereux : {0}")]
    InvalidPath(String),

    #[error("Transfert refusé par le destinataire")]
    Rejected,

    #[error("Transfert annulé")]
    Cancelled,

    #[error("Transfert mis en pause")]
    Paused,

    #[error("Offre introuvable ou expirée")]
    OfferNotFound,

    #[error("Erreur de sérialisation : {0}")]
    Serialization(String),
}

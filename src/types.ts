export type TransferDirection = "send" | "receive";

export type TransferStatus =
  | "waiting_peer"
  | "waiting_accept"
  | "connecting"
  | "transferring"
  | "verifying"
  | "paused"
  | "completed"
  | "failed"
  | "cancelled";

export type ConnectionKind = "unknown" | "lan" | "direct_p2p" | "relay_e2e";

export interface IdentityInfo {
  endpoint_id: string;
  fingerprint: string;
  display_name: string;
  friend_code: string;
  relay_url: string | null;
}

export interface NodeStatus {
  online: boolean;
  relay_connected: boolean;
  relay_url: string | null;
  direct_addrs_count: number;
  mdns_enabled: boolean;
}

export interface AppConfig {
  display_name: string;
  download_dir: string;
  parallel_streams: number;
  enable_mdns: boolean;
  minimize_to_tray: boolean;
  auto_check_updates: boolean;
  auto_install_updates: boolean;
  verify_blake3_on_disk: boolean;
}

export interface LocalPathSummary {
  path: string;
  name: string;
  is_dir: boolean;
  size_bytes: number;
  file_count: number;
}

export interface FileEntry {
  index: number;
  rel_path: string;
  size_bytes: number;
  chunk_size: number;
  total_chunks: number;
}

export interface TransferManifest {
  files: FileEntry[];
  directories: string[];
  total_bytes: number;
  total_files: number;
  display_name: string;
}

export interface OfferCreated {
  transfer_id: string;
  ticket: string;
  manifest: TransferManifest;
}

export interface TicketPreview {
  transfer_id: string;
  sender_id: string;
  display_name: string;
  total_bytes: number;
  total_files: number;
  has_password: boolean;
}

export interface IncomingFriendOffer {
  offer_id: string;
  sender_id: string;
  sender_fingerprint: string;
  sender_name: string;
  manifest: TransferManifest;
  requires_password: boolean;
  received_at_unix: number;
}

export interface TransferSnapshot {
  id: string;
  direction: TransferDirection;
  status: TransferStatus;
  peer_name: string;
  display_name: string;
  total_files: number;
  completed_files: number;
  total_bytes: number;
  transferred_bytes: number;
  verified_bytes: number;
  speed_bps: number;
  speed_history: number[];
  eta_seconds: number | null;
  connection_kind: ConnectionKind;
  chunk_size: number;
  active_streams: number;
  encrypted_password: boolean;
  verified_blake3: boolean;
  resumable: boolean;
  dest_path: string | null;
  ticket: string | null;
  error: string | null;
}

export interface FriendEntry {
  endpoint_id: string;
  alias: string;
  fingerprint: string;
  relay_url: string | null;
  auto_accept: boolean;
  added_at_unix: number;
  request_delivered: boolean;
  mutual_confirmed: boolean;
}

export interface IncomingFriendRequest {
  sender_id: string;
  sender_name: string;
  sender_fingerprint: string;
  relay_url: string | null;
  received_at_unix: number;
}

export interface FriendRequestAcceptedEvent {
  endpoint_id: string;
  display_name: string;
}

export interface HistoryRecord {
  id: string;
  direction: TransferDirection;
  peer_name: string;
  display_name: string;
  total_bytes: number;
  total_files: number;
  avg_speed_bps: number;
  status: string;
  error?: string;
  dest_path: string | null;
  finished_at_unix: number;
}

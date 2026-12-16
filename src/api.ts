import { invoke } from "@tauri-apps/api/core";
import type {
  AppConfig,
  FriendEntry,
  HistoryRecord,
  IdentityInfo,
  IncomingFriendOffer,
  IncomingFriendRequest,
  LocalPathSummary,
  NodeStatus,
  OfferCreated,
  TicketPreview,
  TransferSnapshot,
} from "./types";

export const api = {
  getIdentity: () => invoke<IdentityInfo>("get_identity"),
  getNodeStatus: () => invoke<NodeStatus>("get_node_status"),
  getConfig: () => invoke<AppConfig>("get_config"),
  updateConfig: (config: AppConfig) => invoke<AppConfig>("update_config", { config }),
  inspectLocalPaths: (paths: string[]) =>
    invoke<LocalPathSummary[]>("inspect_local_paths", { paths }),
  createTicketOffer: (paths: string[], password: string | null) =>
    invoke<OfferCreated>("create_ticket_offer", { paths, password }),
  inspectTicket: (ticket: string) => invoke<TicketPreview>("inspect_ticket", { ticket }),
  receiveFromTicket: (ticket: string, destDir: string | null, password: string | null) =>
    invoke<string>("receive_from_ticket", { ticket, destDir, password }),
  sendToFriend: (friendId: string, paths: string[], password: string | null) =>
    invoke<string>("send_to_friend", { friendId, paths, password }),
  listIncomingOffers: () => invoke<IncomingFriendOffer[]>("list_incoming_offers"),
  respondFriendOffer: (
    offerId: string,
    accept: boolean,
    destDir: string | null,
    password: string | null
  ) => invoke<void>("respond_friend_offer", { offerId, accept, destDir, password }),
  pauseTransfer: (id: string) => invoke<void>("pause_transfer", { id }),
  resumeTransfer: (id: string) => invoke<string>("resume_transfer", { id }),
  cancelTransfer: (id: string) => invoke<void>("cancel_transfer", { id }),
  dismissTransfer: (id: string) => invoke<void>("dismiss_transfer", { id }),
  clearInactiveTransfers: () => invoke<string[]>("clear_inactive_transfers"),
  listTransfers: () => invoke<TransferSnapshot[]>("list_transfers"),
  listHistory: () => invoke<HistoryRecord[]>("list_history"),
  clearHistory: () => invoke<void>("clear_history"),
  removeHistoryItem: (id: string, finishedAtUnix: number) =>
    invoke<HistoryRecord[]>("remove_history_item", { id, finishedAtUnix }),
  listFriends: () => invoke<FriendEntry[]>("list_friends"),
  addFriend: (friendCode: string, alias: string | null) =>
    invoke<FriendEntry[]>("add_friend", { friendCode, alias }),
  updateFriend: (endpointId: string, alias: string, autoAccept: boolean) =>
    invoke<FriendEntry[]>("update_friend", { endpointId, alias, autoAccept }),
  removeFriend: (endpointId: string) => invoke<FriendEntry[]>("remove_friend", { endpointId }),
  pingFriend: (endpointId: string) => invoke<number>("ping_friend", { endpointId }),
  listIncomingFriendRequests: () =>
    invoke<IncomingFriendRequest[]>("list_incoming_friend_requests"),
  respondFriendRequest: (senderId: string, accept: boolean, alias: string | null) =>
    invoke<FriendEntry[]>("respond_friend_request", { senderId, accept, alias }),
  resendFriendRequest: (endpointId: string) =>
    invoke<boolean>("resend_friend_request", { endpointId }),
  openInExplorer: (path: string) => invoke<void>("open_in_explorer", { path }),
  notifyUpdateAvailable: (version: string) =>
    invoke<void>("notify_update_available", { version }),
};

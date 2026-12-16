use std::collections::HashSet;
use std::path::PathBuf;
use std::sync::Arc;

use cargaison_core::{
    manifest::inspect_local_paths as core_inspect_paths, AppConfig, CargaisonNode, CoreEvent,
    FriendEntry, HistoryRecord, IdentityInfo, IncomingFriendOffer, IncomingFriendRequest,
    LocalPathSummary, NodeStatus, OfferCreated, TicketPreview, TransferDirection, TransferSnapshot,
    TransferStatus,
};
use tauri::menu::{Menu, MenuItem};
use tauri::tray::{MouseButton, MouseButtonState, TrayIconBuilder, TrayIconEvent};
use tauri::{AppHandle, Emitter, Manager, State, WindowEvent};
use tauri_plugin_notification::NotificationExt;
use tauri_plugin_opener::OpenerExt;
use tokio::sync::OnceCell;

struct AppState {
    node: Arc<OnceCell<CargaisonNode>>,
}

impl AppState {
    async fn node(&self) -> Result<&CargaisonNode, String> {
        self.node
            .get()
            .ok_or_else(|| "Le moteur P2P est en cours de démarrage...".to_string())
    }
}

#[tauri::command]
async fn get_identity(state: State<'_, AppState>) -> Result<IdentityInfo, String> {
    state
        .node()
        .await?
        .get_identity()
        .await
        .map_err(|e| e.to_string())
}

#[tauri::command]
async fn get_node_status(state: State<'_, AppState>) -> Result<NodeStatus, String> {
    Ok(state.node().await?.get_node_status().await)
}

#[tauri::command]
async fn get_config(state: State<'_, AppState>) -> Result<AppConfig, String> {
    Ok(state.node().await?.get_config().await)
}

#[tauri::command]
async fn update_config(
    state: State<'_, AppState>,
    config: AppConfig,
) -> Result<AppConfig, String> {
    state
        .node()
        .await?
        .update_config(config)
        .await
        .map_err(|e| e.to_string())
}

#[tauri::command]
async fn inspect_local_paths(paths: Vec<String>) -> Result<Vec<LocalPathSummary>, String> {
    let pb: Vec<PathBuf> = paths.into_iter().map(PathBuf::from).collect();
    tokio::task::spawn_blocking(move || core_inspect_paths(&pb))
        .await
        .map_err(|e| e.to_string())?
        .map_err(|e| e.to_string())
}

#[tauri::command]
async fn create_ticket_offer(
    state: State<'_, AppState>,
    paths: Vec<String>,
    password: Option<String>,
) -> Result<OfferCreated, String> {
    let pb: Vec<PathBuf> = paths.into_iter().map(PathBuf::from).collect();
    state
        .node()
        .await?
        .create_ticket_offer(pb, password, true)
        .await
        .map_err(|e| e.to_string())
}

#[tauri::command]
async fn inspect_ticket(
    state: State<'_, AppState>,
    ticket: String,
) -> Result<TicketPreview, String> {
    state
        .node()
        .await?
        .inspect_ticket(&ticket)
        .map_err(|e| e.to_string())
}

#[tauri::command]
async fn receive_from_ticket(
    state: State<'_, AppState>,
    ticket: String,
    dest_dir: Option<String>,
    password: Option<String>,
) -> Result<String, String> {
    let dest = dest_dir.filter(|s| !s.trim().is_empty()).map(PathBuf::from);
    state
        .node()
        .await?
        .receive_from_ticket(ticket, dest, password)
        .await
        .map_err(|e| e.to_string())
}

#[tauri::command]
async fn send_to_friend(
    state: State<'_, AppState>,
    friend_id: String,
    paths: Vec<String>,
    password: Option<String>,
) -> Result<String, String> {
    let pb: Vec<PathBuf> = paths.into_iter().map(PathBuf::from).collect();
    state
        .node()
        .await?
        .send_to_friend(friend_id, pb, password)
        .await
        .map_err(|e| e.to_string())
}

#[tauri::command]
async fn list_incoming_offers(
    state: State<'_, AppState>,
) -> Result<Vec<IncomingFriendOffer>, String> {
    Ok(state.node().await?.list_incoming_offers().await)
}

#[tauri::command]
async fn respond_friend_offer(
    state: State<'_, AppState>,
    offer_id: String,
    accept: bool,
    dest_dir: Option<String>,
    password: Option<String>,
) -> Result<(), String> {
    let dest = dest_dir.filter(|s| !s.trim().is_empty()).map(PathBuf::from);
    state
        .node()
        .await?
        .respond_friend_offer(&offer_id, accept, dest, password)
        .await
        .map_err(|e| e.to_string())
}

#[tauri::command]
async fn pause_transfer(state: State<'_, AppState>, id: String) -> Result<(), String> {
    state
        .node()
        .await?
        .pause_transfer(&id)
        .await
        .map_err(|e| e.to_string())
}

#[tauri::command]
async fn resume_transfer(state: State<'_, AppState>, id: String) -> Result<String, String> {
    state
        .node()
        .await?
        .resume_transfer(&id)
        .await
        .map_err(|e| e.to_string())
}

#[tauri::command]
async fn cancel_transfer(state: State<'_, AppState>, id: String) -> Result<(), String> {
    state
        .node()
        .await?
        .cancel_transfer(&id)
        .await
        .map_err(|e| e.to_string())
}

#[tauri::command]
async fn dismiss_transfer(state: State<'_, AppState>, id: String) -> Result<(), String> {
    state
        .node()
        .await?
        .dismiss_transfer(&id)
        .await
        .map_err(|e| e.to_string())
}

#[tauri::command]
async fn clear_inactive_transfers(state: State<'_, AppState>) -> Result<Vec<String>, String> {
    state
        .node()
        .await?
        .clear_inactive_transfers()
        .await
        .map_err(|e| e.to_string())
}

#[tauri::command]
async fn list_transfers(state: State<'_, AppState>) -> Result<Vec<TransferSnapshot>, String> {
    Ok(state.node().await?.list_transfers().await)
}

#[tauri::command]
async fn list_history(state: State<'_, AppState>) -> Result<Vec<HistoryRecord>, String> {
    state
        .node()
        .await?
        .list_history()
        .map_err(|e| e.to_string())
}

#[tauri::command]
async fn clear_history(state: State<'_, AppState>) -> Result<(), String> {
    state
        .node()
        .await?
        .clear_history()
        .map_err(|e| e.to_string())
}

#[tauri::command]
async fn remove_history_item(
    state: State<'_, AppState>,
    id: String,
    finished_at_unix: u64,
) -> Result<Vec<HistoryRecord>, String> {
    state
        .node()
        .await?
        .remove_history_item(&id, finished_at_unix)
        .map_err(|e| e.to_string())
}

#[tauri::command]
async fn list_friends(state: State<'_, AppState>) -> Result<Vec<FriendEntry>, String> {
    state
        .node()
        .await?
        .list_friends()
        .map_err(|e| e.to_string())
}

#[tauri::command]
async fn add_friend(
    state: State<'_, AppState>,
    friend_code: String,
    alias: Option<String>,
) -> Result<Vec<FriendEntry>, String> {
    state
        .node()
        .await?
        .add_friend(&friend_code, alias)
        .map_err(|e| e.to_string())
}

#[tauri::command]
async fn update_friend(
    state: State<'_, AppState>,
    endpoint_id: String,
    alias: String,
    auto_accept: bool,
) -> Result<Vec<FriendEntry>, String> {
    state
        .node()
        .await?
        .update_friend(&endpoint_id, alias, auto_accept)
        .map_err(|e| e.to_string())
}

#[tauri::command]
async fn remove_friend(
    state: State<'_, AppState>,
    endpoint_id: String,
) -> Result<Vec<FriendEntry>, String> {
    state
        .node()
        .await?
        .remove_friend(&endpoint_id)
        .map_err(|e| e.to_string())
}

#[tauri::command]
async fn ping_friend(state: State<'_, AppState>, endpoint_id: String) -> Result<u64, String> {
    state
        .node()
        .await?
        .ping_friend(&endpoint_id)
        .await
        .map_err(|e| e.to_string())
}

#[tauri::command]
async fn list_incoming_friend_requests(
    state: State<'_, AppState>,
) -> Result<Vec<IncomingFriendRequest>, String> {
    state
        .node()
        .await?
        .list_incoming_friend_requests()
        .map_err(|e| e.to_string())
}

#[tauri::command]
async fn respond_friend_request(
    state: State<'_, AppState>,
    sender_id: String,
    accept: bool,
    alias: Option<String>,
) -> Result<Vec<FriendEntry>, String> {
    state
        .node()
        .await?
        .respond_friend_request(&sender_id, accept, alias)
        .await
        .map_err(|e| e.to_string())
}

#[tauri::command]
async fn resend_friend_request(
    state: State<'_, AppState>,
    endpoint_id: String,
) -> Result<bool, String> {
    state
        .node()
        .await?
        .resend_friend_request(&endpoint_id)
        .await
        .map_err(|e| e.to_string())
}

#[tauri::command]
async fn open_in_explorer(app: AppHandle, path: String) -> Result<(), String> {
    let p = PathBuf::from(&path);
    let target = if p.is_file() {
        p.parent().map(|d| d.to_path_buf()).unwrap_or(p)
    } else {
        p
    };
    app.opener()
        .open_path(target.to_string_lossy().as_ref(), None::<&str>)
        .map_err(|e| e.to_string())
}

#[tauri::command]
async fn notify_update_available(app: AppHandle, version: String) -> Result<(), String> {
    let _ = app
        .notification()
        .builder()
        .title("Cargaison — Mise à jour disponible")
        .body(format!(
            "La version v{version} est disponible et prête à être installée."
        ))
        .show();
    Ok(())
}

#[cfg(windows)]
struct SleepKeepAwake {
    tx: std::sync::mpsc::Sender<bool>,
}

#[cfg(windows)]
impl SleepKeepAwake {
    fn new() -> Self {
        const ES_CONTINUOUS: u32 = 0x8000_0000;
        const ES_SYSTEM_REQUIRED: u32 = 0x0000_0001;
        #[link(name = "kernel32")]
        extern "system" {
            fn SetThreadExecutionState(es_flags: u32) -> u32;
        }

        let (tx, rx) = std::sync::mpsc::channel::<bool>();
        std::thread::Builder::new()
            .name("cargaison-keep-awake".into())
            .spawn(move || {
                let mut active = false;
                while let Ok(next) = rx.recv() {
                    if next != active {
                        active = next;
                        let flags = if active {
                            ES_CONTINUOUS | ES_SYSTEM_REQUIRED
                        } else {
                            ES_CONTINUOUS
                        };
                        // SAFETY: Win32 SetThreadExecutionState with documented flags on dedicated thread.
                        unsafe {
                            SetThreadExecutionState(flags);
                        }
                    }
                }
                if active {
                    unsafe {
                        SetThreadExecutionState(ES_CONTINUOUS);
                    }
                }
            })
            .ok();
        Self { tx }
    }

    fn set_active(&self, active: bool) {
        let _ = self.tx.send(active);
    }
}

#[cfg(not(windows))]
struct SleepKeepAwake;

#[cfg(not(windows))]
impl SleepKeepAwake {
    fn new() -> Self {
        Self
    }
    fn set_active(&self, _active: bool) {}
}

fn spawn_event_bridge(
    app: AppHandle,
    mut rx: tokio::sync::mpsc::UnboundedReceiver<CoreEvent>,
) {
    tauri::async_runtime::spawn(async move {
        let keep_awake = SleepKeepAwake::new();
        let mut active_ids: HashSet<String> = HashSet::new();

        while let Some(ev) = rx.recv().await {
            match &ev {
                CoreEvent::TransferUpdated(snap) => {
                    let is_busy = matches!(
                        snap.status,
                        TransferStatus::Connecting
                            | TransferStatus::Transferring
                            | TransferStatus::Verifying
                            | TransferStatus::WaitingAccept
                    );
                    if is_busy {
                        active_ids.insert(snap.id.clone());
                    } else {
                        active_ids.remove(&snap.id);
                    }
                    keep_awake.set_active(!active_ids.is_empty());

                    let _ = app.emit("transfer-updated", snap);
                    if snap.status == TransferStatus::Completed {
                        let action = match snap.direction {
                            TransferDirection::Send => "envoyé",
                            TransferDirection::Receive => "reçu",
                        };
                        let _ = app
                            .notification()
                            .builder()
                            .title("Cargaison — Transfert terminé")
                            .body(format!("{} {} avec succès", snap.display_name, action))
                            .show();
                    }
                }
                CoreEvent::TransferRemoved(id) => {
                    active_ids.remove(id);
                    keep_awake.set_active(!active_ids.is_empty());
                    let _ = app.emit("transfer-removed", id);
                }
                CoreEvent::IncomingFriendOffer(offer) => {
                    let _ = app.emit("incoming-friend-offer", offer);
                    let _ = app
                        .notification()
                        .builder()
                        .title(format!("{} veut t'envoyer des fichiers", offer.sender_name))
                        .body(format!(
                            "{} ({} fichier(s))",
                            offer.manifest.display_name, offer.manifest.total_files
                        ))
                        .show();
                }
                CoreEvent::IncomingOffersUpdated(offers) => {
                    let _ = app.emit("incoming-offers-updated", offers);
                }
                CoreEvent::NodeStatusChanged(status) => {
                    let _ = app.emit("node-status-changed", status);
                }
                CoreEvent::HistoryUpdated(hist) => {
                    let _ = app.emit("history-updated", hist);
                }
                CoreEvent::FriendsUpdated(friends) => {
                    let _ = app.emit("friends-updated", friends);
                }
                CoreEvent::IncomingFriendRequest(req) => {
                    let _ = app.emit("incoming-friend-request", req);
                    let _ = app
                        .notification()
                        .builder()
                        .title("Cargaison — Demande d'ami")
                        .body(format!("{} souhaite t'ajouter dans Cargaison", req.sender_name))
                        .show();
                }
                CoreEvent::FriendRequestsUpdated(list) => {
                    let _ = app.emit("friend-requests-updated", list);
                }
                CoreEvent::FriendRequestAccepted {
                    endpoint_id,
                    display_name,
                } => {
                    let _ = app.emit(
                        "friend-request-accepted",
                        serde_json::json!({
                            "endpoint_id": endpoint_id,
                            "display_name": display_name,
                        }),
                    );
                }
            }
        }
    });
}

fn setup_tray(app: &AppHandle) -> tauri::Result<()> {
    let show_item = MenuItem::with_id(app, "show", "Ouvrir Cargaison", true, None::<&str>)?;
    let quit_item = MenuItem::with_id(app, "quit", "Quitter", true, None::<&str>)?;
    let menu = Menu::with_items(app, &[&show_item, &quit_item])?;

    let mut builder = TrayIconBuilder::new()
        .menu(&menu)
        .tooltip("Cargaison — Transfert P2P chiffré");

    if let Some(icon) = app.default_window_icon().cloned() {
        builder = builder.icon(icon);
    }

    builder
        .on_menu_event(|app, event| match event.id.as_ref() {
            "show" => {
                if let Some(win) = app.get_webview_window("main") {
                    let _ = win.show();
                    let _ = win.set_focus();
                }
            }
            "quit" => {
                app.exit(0);
            }
            _ => {}
        })
        .on_tray_icon_event(|tray, event| {
            if let TrayIconEvent::Click {
                button: MouseButton::Left,
                button_state: MouseButtonState::Up,
                ..
            } = event
            {
                if let Some(win) = tray.app_handle().get_webview_window("main") {
                    let _ = win.show();
                    let _ = win.set_focus();
                }
            }
        })
        .build(app)?;

    Ok(())
}

fn resolve_data_dir() -> Option<PathBuf> {
    let exe_dir = std::env::current_exe().ok()?.parent()?.to_path_buf();
    if exe_dir.join("portable.txt").exists() || exe_dir.join(".portable").exists() {
        Some(exe_dir.join("data"))
    } else {
        None
    }
}

#[cfg_attr(mobile, tauri::mobile_entry_point)]
pub fn run() {
    let node_cell = Arc::new(OnceCell::new());
    let state = AppState {
        node: node_cell.clone(),
    };

    tauri::Builder::default()
        .plugin(tauri_plugin_dialog::init())
        .plugin(tauri_plugin_notification::init())
        .plugin(tauri_plugin_opener::init())
        .plugin(tauri_plugin_updater::Builder::new().build())
        .plugin(tauri_plugin_process::init())
        .manage(state)
        .setup(move |app| {
            let _ = setup_tray(app.handle());
            let app_handle = app.handle().clone();
            let cell = node_cell.clone();

            let data_dir = resolve_data_dir();
            tauri::async_runtime::spawn(async move {
                match CargaisonNode::start(data_dir).await {
                    Ok((node, rx)) => {
                        let status = node.get_node_status().await;
                        let _ = cell.set(node);
                        spawn_event_bridge(app_handle.clone(), rx);
                        let _ = app_handle.emit("node-status-changed", status);
                    }
                    Err(e) => {
                        tracing::error!("Impossible de démarrer le nœud P2P : {e}");
                    }
                }
            });

            Ok(())
        })
        .on_window_event(|window, event| {
            if let WindowEvent::CloseRequested { api, .. } = event {
                let state = window.state::<AppState>();
                let should_minimize = tauri::async_runtime::block_on(async {
                    if let Some(node) = state.node.get() {
                        node.get_config().await.minimize_to_tray
                    } else {
                        false
                    }
                });
                if should_minimize {
                    api.prevent_close();
                    let _ = window.hide();
                }
            }
        })
        .invoke_handler(tauri::generate_handler![
            get_identity,
            get_node_status,
            get_config,
            update_config,
            inspect_local_paths,
            create_ticket_offer,
            inspect_ticket,
            receive_from_ticket,
            send_to_friend,
            list_incoming_offers,
            respond_friend_offer,
            pause_transfer,
            resume_transfer,
            cancel_transfer,
            dismiss_transfer,
            clear_inactive_transfers,
            list_transfers,
            list_history,
            clear_history,
            remove_history_item,
            list_friends,
            add_friend,
            update_friend,
            remove_friend,
            ping_friend,
            list_incoming_friend_requests,
            respond_friend_request,
            resend_friend_request,
            open_in_explorer,
            notify_update_available,
        ])
        .run(tauri::generate_context!())
        .expect("error while running Cargaison");
}

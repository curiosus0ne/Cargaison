import { useCallback, useEffect, useRef, useState } from "react";
import { getVersion } from "@tauri-apps/api/app";
import { listen } from "@tauri-apps/api/event";
import { relaunch } from "@tauri-apps/plugin-process";
import { check, type Update } from "@tauri-apps/plugin-updater";
import { api } from "./api";
import { ONBOARDING_STORAGE_KEY, OnboardingModal } from "./components/OnboardingModal";
import { Sidebar, type NavTab } from "./components/Sidebar";
import { TitleBar } from "./components/TitleBar";
import { UpdateBanner, type UpdateProgress } from "./components/UpdateBanner";
import type {
  AppConfig,
  FriendEntry,
  FriendRequestAcceptedEvent,
  HistoryRecord,
  IdentityInfo,
  IncomingFriendOffer,
  IncomingFriendRequest,
  NodeStatus,
  TransferSnapshot,
} from "./types";
import { FriendsView } from "./views/FriendsView";
import { ReceiveView } from "./views/ReceiveView";
import { SendView } from "./views/SendView";
import { SettingsView } from "./views/SettingsView";
import { TransfersView } from "./views/TransfersView";

interface Toast {
  id: number;
  message: string;
  isError: boolean;
}

export function App() {
  const [tab, setTab] = useState<NavTab>("send");
  const [appVersion, setAppVersion] = useState<string>("");
  const [identity, setIdentity] = useState<IdentityInfo | null>(null);
  const [nodeStatus, setNodeStatus] = useState<NodeStatus | null>(null);
  const [config, setConfig] = useState<AppConfig | null>(null);
  const [friends, setFriends] = useState<FriendEntry[]>([]);
  const [transfers, setTransfers] = useState<TransferSnapshot[]>([]);
  const [history, setHistory] = useState<HistoryRecord[]>([]);
  const [incomingOffers, setIncomingOffers] = useState<IncomingFriendOffer[]>([]);
  const [incomingFriendRequests, setIncomingFriendRequests] = useState<IncomingFriendRequest[]>([]);
  const [preselectedFriendId, setPreselectedFriendId] = useState<string | null>(null);
  const [toasts, setToasts] = useState<Toast[]>([]);
  const [showOnboarding, setShowOnboarding] = useState<boolean>(() => {
    try {
      return !localStorage.getItem(ONBOARDING_STORAGE_KEY);
    } catch {
      return true;
    }
  });

  const [availableUpdate, setAvailableUpdate] = useState<Update | null>(null);
  const [dismissedUpdate, setDismissedUpdate] = useState(false);
  const [checkingUpdate, setCheckingUpdate] = useState(false);
  const [updateProgress, setUpdateProgress] = useState<UpdateProgress | null>(null);
  const [updateStatusMsg, setUpdateStatusMsg] = useState<string | null>(null);
  const autoCheckedRef = useRef(false);

  const notify = useCallback((message: string, isError = false) => {
    const id = Date.now() + Math.random();
    setToasts((prev) => [...prev.slice(-3), { id, message, isError }]);
    setTimeout(() => {
      setToasts((prev) => prev.filter((t) => t.id !== id));
    }, 3600);
  }, []);

  const checkForUpdates = useCallback(
    async (silent: boolean) => {
      setCheckingUpdate(true);
      if (!silent) {
        setUpdateStatusMsg("Recherche de mise à jour sur GitHub…");
      }
      try {
        const update = await check();
        if (update) {
          setAvailableUpdate((prev) => {
            if (prev && prev.rid !== update.rid) {
              prev.close().catch(() => {});
            }
            return update;
          });
          setDismissedUpdate(false);
          setUpdateStatusMsg(`Nouvelle version v${update.version} disponible.`);
          if (!silent) {
            notify(`Nouvelle version v${update.version} disponible !`);
          }
        } else {
          setAvailableUpdate(null);
          setUpdateStatusMsg("Ton application est à jour.");
          if (!silent) {
            notify("Cargaison est déjà à jour.");
          }
        }
      } catch (err) {
        if (!silent) {
          const msg = `Impossible de vérifier les mises à jour : ${String(err)}`;
          setUpdateStatusMsg(msg);
          notify(msg, true);
        }
      } finally {
        setCheckingUpdate(false);
      }
    },
    [notify]
  );

  const installAvailableUpdate = useCallback(async () => {
    if (!availableUpdate) return;
    let total: number | null = null;
    let downloaded = 0;
    setUpdateProgress({ phase: "downloading", downloaded: 0, total: null });
    try {
      await availableUpdate.downloadAndInstall((event) => {
        if (event.event === "Started") {
          total = event.data.contentLength ?? null;
          setUpdateProgress({ phase: "downloading", downloaded: 0, total });
        } else if (event.event === "Progress") {
          downloaded += event.data.chunkLength;
          setUpdateProgress({ phase: "downloading", downloaded, total });
        } else if (event.event === "Finished") {
          setUpdateProgress({ phase: "installing", downloaded, total });
        }
      });
      await relaunch();
    } catch (err) {
      setUpdateProgress(null);
      notify(`Échec de la mise à jour : ${String(err)}`, true);
    }
  }, [availableUpdate, notify]);

  const refreshAll = useCallback(async () => {
    try {
      const [id, st, cfg, fr, tr, hi, off, reqs] = await Promise.all([
        api.getIdentity(),
        api.getNodeStatus(),
        api.getConfig(),
        api.listFriends(),
        api.listTransfers(),
        api.listHistory(),
        api.listIncomingOffers(),
        api.listIncomingFriendRequests(),
      ]);
      setIdentity(id);
      setNodeStatus(st);
      setConfig(cfg);
      setFriends(fr);
      setTransfers(tr);
      setHistory(hi);
      setIncomingOffers(off);
      setIncomingFriendRequests(reqs);
    } catch {
      // P2P engine might still be booting on the first 100ms
    }
  }, []);

  useEffect(() => {
    getVersion().then(setAppVersion).catch(() => {});
    refreshAll();
    const retry = setTimeout(refreshAll, 500);

    const unlisteners = [
      listen<NodeStatus>("node-status-changed", (ev) => {
        setNodeStatus(ev.payload);
        api.getIdentity().then(setIdentity).catch(() => {});
        api.getConfig().then(setConfig).catch(() => {});
        api.listFriends().then(setFriends).catch(() => {});
        api.listIncomingFriendRequests().then(setIncomingFriendRequests).catch(() => {});
        api.listHistory().then(setHistory).catch(() => {});
      }),
      listen<TransferSnapshot>("transfer-updated", (ev) => {
        setTransfers((prev) => {
          const idx = prev.findIndex((t) => t.id === ev.payload.id);
          if (idx === -1) return [ev.payload, ...prev];
          const copy = [...prev];
          copy[idx] = ev.payload;
          return copy;
        });
      }),
      listen<string>("transfer-removed", (ev) => {
        setTransfers((prev) => prev.filter((t) => t.id !== ev.payload));
      }),
      listen<IncomingFriendOffer>("incoming-friend-offer", (ev) => {
        setIncomingOffers((prev) => {
          if (prev.some((o) => o.offer_id === ev.payload.offer_id)) return prev;
          return [ev.payload, ...prev];
        });
        notify(`${ev.payload.sender_name} souhaite t'envoyer des fichiers.`);
      }),
      listen<IncomingFriendOffer[]>("incoming-offers-updated", (ev) => {
        setIncomingOffers(ev.payload);
      }),
      listen<HistoryRecord[]>("history-updated", (ev) => {
        setHistory(ev.payload);
      }),
      listen<FriendEntry[]>("friends-updated", (ev) => {
        setFriends(ev.payload);
      }),
      listen<IncomingFriendRequest>("incoming-friend-request", (ev) => {
        setIncomingFriendRequests((prev) => {
          const filtered = prev.filter((r) => r.sender_id !== ev.payload.sender_id);
          return [ev.payload, ...filtered];
        });
        notify(`${ev.payload.sender_name} t'a envoyé une demande d'ami.`);
      }),
      listen<IncomingFriendRequest[]>("friend-requests-updated", (ev) => {
        setIncomingFriendRequests(ev.payload);
      }),
      listen<FriendRequestAcceptedEvent>("friend-request-accepted", (ev) => {
        notify(`${ev.payload.display_name} a accepté ta demande d'ami !`);
      }),
    ];

    return () => {
      clearTimeout(retry);
      unlisteners.forEach((p) => p.then((fn) => fn()).catch(() => {}));
    };
  }, [refreshAll, notify]);

  useEffect(() => {
    if (!config || autoCheckedRef.current) return;
    autoCheckedRef.current = true;
    if (!config.auto_check_updates) return;
    const t = setTimeout(() => {
      checkForUpdates(true);
    }, 2500);
    return () => clearTimeout(t);
  }, [config, checkForUpdates]);

  const activeTransfersCount = transfers.filter((t) =>
    ["transferring", "connecting", "verifying", "waiting_peer", "waiting_accept"].includes(
      t.status
    )
  ).length;

  return (
    <div className="h-screen w-screen flex flex-col bg-[#010102] text-[#f7f8f8] overflow-hidden">
      <TitleBar nodeStatus={nodeStatus} />

      {availableUpdate && !dismissedUpdate && (
        <UpdateBanner
          update={availableUpdate}
          progress={updateProgress}
          onInstall={installAvailableUpdate}
          onDismiss={() => setDismissedUpdate(true)}
        />
      )}

      <div className="flex-1 flex min-h-0">
        <Sidebar
          activeTab={tab}
          onSelectTab={setTab}
          activeTransfersCount={activeTransfersCount}
          incomingOffersCount={incomingOffers.length}
          incomingFriendRequestsCount={incomingFriendRequests.length}
          identity={identity}
          appVersion={appVersion}
          onOpenOnboarding={() => setShowOnboarding(true)}
        />

        <main className="flex-1 min-w-0 bg-[#010102] relative">
          {tab === "send" && (
            <SendView
              friends={friends}
              preselectedFriendId={preselectedFriendId}
              onClearPreselectedFriend={() => setPreselectedFriendId(null)}
              onTransferStarted={() => setTab("transfers")}
              onNotify={notify}
            />
          )}
          {tab === "receive" && (
            <ReceiveView
              defaultDownloadDir={config?.download_dir ?? ""}
              incomingOffers={incomingOffers}
              onRefreshOffers={() =>
                api.listIncomingOffers().then(setIncomingOffers).catch(() => {})
              }
              onTransferStarted={() => setTab("transfers")}
              onNotify={notify}
            />
          )}
          {tab === "transfers" && (
            <TransfersView
              transfers={transfers}
              history={history}
              onRefresh={() => {
                api.listTransfers().then(setTransfers).catch(() => {});
                api.listHistory().then(setHistory).catch(() => {});
              }}
              onNotify={notify}
            />
          )}
          {tab === "friends" && (
            <FriendsView
              identity={identity}
              friends={friends}
              incomingRequests={incomingFriendRequests}
              onFriendsChanged={setFriends}
              onRequestsChanged={setIncomingFriendRequests}
              onSendToFriend={(friendId) => {
                setPreselectedFriendId(friendId);
                setTab("send");
              }}
              onNotify={notify}
            />
          )}
          {tab === "settings" && (
            <SettingsView
              config={config}
              identity={identity}
              appVersion={appVersion}
              availableUpdate={availableUpdate}
              checkingUpdate={checkingUpdate}
              updateProgress={updateProgress}
              updateStatusMsg={updateStatusMsg}
              onCheckUpdates={() => checkForUpdates(false)}
              onInstallUpdate={installAvailableUpdate}
              onConfigSaved={(saved) => {
                setConfig(saved);
                api.getIdentity().then(setIdentity).catch(() => {});
              }}
              onOpenOnboarding={() => setShowOnboarding(true)}
              onNotify={notify}
            />
          )}
        </main>
      </div>

      {showOnboarding && (
        <OnboardingModal
          config={config}
          onConfigSaved={(saved) => {
            setConfig(saved);
            api.getIdentity().then(setIdentity).catch(() => {});
          }}
          onClose={() => setShowOnboarding(false)}
          onNotify={notify}
        />
      )}

      {toasts.length > 0 && (
        <div className="fixed bottom-4 right-4 z-50 space-y-2 max-w-sm pointer-events-none">
          {toasts.map((t) => (
            <div
              key={t.id}
              className={`rounded-lg border px-3.5 py-2.5 text-[12px] shadow-lg ${
                t.isError
                  ? "bg-[#18191a] border-[#e5484d]/60 text-[#f7f8f8]"
                  : "bg-[#141516] border-[#34343a] text-[#f7f8f8]"
              }`}
            >
              {t.message}
            </div>
          ))}
        </div>
      )}
    </div>
  );
}
export default App;

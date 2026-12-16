import {
  ArrowDownToLine,
  ArrowUpFromLine,
  Pause,
  Play,
  X,
  FolderOpen,
  ShieldCheck,
  Trash2,
  CheckCircle2,
  AlertCircle,
  Copy,
} from "lucide-react";
import { api } from "../api";
import { SpeedSparkline } from "../components/SpeedSparkline";
import type { ConnectionKind, HistoryRecord, TransferSnapshot, TransferStatus } from "../types";
import { formatBytes, formatDateTime, formatEta, formatSpeed } from "../utils/format";

interface TransfersViewProps {
  transfers: TransferSnapshot[];
  history: HistoryRecord[];
  onRefresh: () => void;
  onNotify: (msg: string, isError?: boolean) => void;
}

const STATUS_LABEL: Record<TransferStatus, string> = {
  waiting_peer: "En attente du pair",
  waiting_accept: "En attente d'acceptation",
  connecting: "Connexion QUIC…",
  transferring: "Transfert actif",
  verifying: "Vérification BLAKE3…",
  paused: "En pause",
  completed: "Terminé",
  failed: "Échec",
  cancelled: "Annulé",
};

const CONN_LABEL: Record<ConnectionKind, string> = {
  unknown: "Négociation",
  lan: "LAN Direct",
  direct_p2p: "Direct P2P",
  relay_e2e: "Relais E2E",
};

export function TransfersView({
  transfers,
  history,
  onRefresh,
  onNotify,
}: TransfersViewProps) {
  const sortedTransfers = [...transfers].sort((a, b) => {
    const rank = (s: TransferStatus) => {
      if (
        s === "transferring" ||
        s === "verifying" ||
        s === "connecting" ||
        s === "waiting_peer" ||
        s === "waiting_accept"
      ) {
        return 0;
      }
      if (s === "paused") return 1;
      if (s === "failed") return 2;
      return 3;
    };
    return rank(a.status) - rank(b.status);
  });

  const inactiveCount = transfers.filter(
    (t) =>
      t.status === "completed" || t.status === "failed" || t.status === "cancelled"
  ).length;

  const handlePause = async (id: string) => {
    try {
      await api.pauseTransfer(id);
      onRefresh();
    } catch (err) {
      onNotify(String(err), true);
    }
  };

  const handleResume = async (id: string) => {
    try {
      await api.resumeTransfer(id);
      onRefresh();
    } catch (err) {
      onNotify(String(err), true);
    }
  };

  const handleCancel = async (id: string) => {
    try {
      await api.cancelTransfer(id);
      onRefresh();
    } catch (err) {
      onNotify(String(err), true);
    }
  };

  const handleDismiss = async (id: string) => {
    try {
      await api.dismissTransfer(id);
      onRefresh();
    } catch (err) {
      onNotify(String(err), true);
    }
  };

  const handleClearInactive = async () => {
    try {
      await api.clearInactiveTransfers();
      onRefresh();
    } catch (err) {
      onNotify(String(err), true);
    }
  };

  const handleClearHistory = async () => {
    try {
      await api.clearHistory();
      onRefresh();
    } catch (err) {
      onNotify(String(err), true);
    }
  };

  const handleRemoveHistoryItem = async (id: string, finishedAtUnix: number) => {
    try {
      await api.removeHistoryItem(id, finishedAtUnix);
      onRefresh();
    } catch (err) {
      onNotify(String(err), true);
    }
  };

  return (
    <div className="h-full overflow-y-auto px-6 py-5 space-y-6">
      <div>
        <h1 className="text-[22px] font-semibold tracking-tight text-[#f7f8f8]">
          Transferts & Débits
        </h1>
        <p className="text-[13px] text-[#8a8f98] mt-0.5">
          Supervision en temps réel, reprise instantanée et vérification d'intégrité BLAKE3.
        </p>
      </div>

      {/* Active & Recent Sessions */}
      <section className="space-y-3">
        <div className="flex items-center justify-between">
          <div className="text-[13px] font-medium text-[#d0d6e0]">
            Sessions ({sortedTransfers.length})
          </div>
          {inactiveCount > 0 && (
            <button
              type="button"
              onClick={handleClearInactive}
              className="inline-flex items-center gap-1.5 text-[12px] text-[#8a8f98] hover:text-[#f7f8f8] cursor-pointer"
            >
              <Trash2 className="w-3.5 h-3.5" />
              <span>Nettoyer ({inactiveCount})</span>
            </button>
          )}
        </div>

        {sortedTransfers.length === 0 ? (
          <div className="rounded-xl bg-[#0f1011] border border-[#23252a] p-6 text-center text-[13px] text-[#8a8f98]">
            Aucun transfert en cours. Lance un envoi ou colle un ticket pour commencer.
          </div>
        ) : (
          <div className="space-y-3">
            {sortedTransfers.map((t) => {
              const pct =
                t.total_bytes > 0
                  ? Math.min(100, Math.round((t.transferred_bytes / t.total_bytes) * 1000) / 10)
                  : t.status === "completed"
                    ? 100
                    : 0;
              const isVerifying = t.status === "verifying";
              const verifyPct =
                t.total_bytes > 0
                  ? Math.min(100, Math.round((t.verified_bytes / t.total_bytes) * 1000) / 10)
                  : 100;
              const barPct = isVerifying ? verifyPct : pct;
              const isSend = t.direction === "send";
              const isRunning =
                t.status === "transferring" ||
                t.status === "connecting" ||
                t.status === "waiting_peer" ||
                t.status === "waiting_accept" ||
                t.status === "verifying";

              return (
                <div
                  key={t.id}
                  className="rounded-xl bg-[#0f1011] border border-[#23252a] p-4 space-y-3"
                >
                  <div className="flex flex-wrap items-start justify-between gap-3">
                    <div className="flex items-start gap-3 min-w-0">
                      <div className="w-9 h-9 rounded-lg bg-[#141516] border border-[#23252a] flex items-center justify-center shrink-0 mt-0.5">
                        {isSend ? (
                          <ArrowUpFromLine className="w-4 h-4 text-[#828fff]" />
                        ) : (
                          <ArrowDownToLine className="w-4 h-4 text-[#27a644]" />
                        )}
                      </div>
                      <div className="min-w-0">
                        <div className="flex items-center gap-2 flex-wrap">
                          <span className="text-[14px] font-semibold text-[#f7f8f8] truncate">
                            {t.display_name}
                          </span>
                          <span
                            className={`inline-flex items-center rounded-full px-2 py-0.5 text-[11px] font-medium ${
                              t.status === "completed"
                                ? "bg-[#27a644]/15 text-[#27a644]"
                                : t.status === "failed"
                                  ? "bg-[#e5484d]/15 text-[#e5484d]"
                                  : t.status === "paused"
                                    ? "bg-[#f0a020]/15 text-[#f0a020]"
                                    : t.status === "cancelled"
                                      ? "bg-[#18191a] text-[#8a8f98] border border-[#23252a]"
                                      : "bg-[#5e6ad2]/15 text-[#828fff]"
                            }`}
                          >
                            {STATUS_LABEL[t.status]}
                          </span>
                        </div>
                        <div className="text-[12px] text-[#8a8f98] mt-0.5">
                          {isSend ? "Vers" : "De"}{" "}
                          <span className="text-[#d0d6e0]">{t.peer_name}</span> ·{" "}
                          <span className="font-mono-tabular">
                            {t.total_files} fichier(s)
                          </span>
                        </div>
                      </div>
                    </div>

                    <div className="flex items-center gap-1.5 shrink-0">
                      {t.ticket && t.status === "waiting_peer" && (
                        <button
                          type="button"
                          onClick={async () => {
                            await navigator.clipboard.writeText(t.ticket!);
                            onNotify("Ticket copié.");
                          }}
                          className="inline-flex items-center gap-1 rounded-md bg-[#18191a] hover:bg-[#191a1b] border border-[#34343a] px-2.5 py-1 text-[12px] text-[#d0d6e0] cursor-pointer"
                        >
                          <Copy className="w-3.5 h-3.5" />
                          <span>Ticket</span>
                        </button>
                      )}
                      {t.direction === "receive" && t.status === "transferring" && (
                        <button
                          type="button"
                          onClick={() => handlePause(t.id)}
                          aria-label="Mettre en pause"
                          className="inline-flex items-center gap-1 rounded-md bg-[#18191a] hover:bg-[#191a1b] border border-[#34343a] px-2.5 py-1 text-[12px] text-[#f7f8f8] cursor-pointer"
                        >
                          <Pause className="w-3.5 h-3.5" />
                          <span>Pause</span>
                        </button>
                      )}
                      {(t.status === "paused" || t.status === "failed") && t.resumable && (
                        <button
                          type="button"
                          onClick={() => handleResume(t.id)}
                          className="inline-flex items-center gap-1 rounded-md bg-[#5e6ad2] hover:bg-[#828fff] px-2.5 py-1 text-[12px] text-white cursor-pointer"
                        >
                          <Play className="w-3.5 h-3.5" />
                          <span>Reprendre</span>
                        </button>
                      )}
                      {isRunning && (
                        <button
                          type="button"
                          onClick={() => handleCancel(t.id)}
                          aria-label="Annuler"
                          className="inline-flex items-center gap-1 rounded-md bg-[#18191a] hover:bg-[#e5484d]/20 border border-[#34343a] px-2.5 py-1 text-[12px] text-[#d0d6e0] cursor-pointer"
                        >
                          <X className="w-3.5 h-3.5" />
                          <span>Annuler</span>
                        </button>
                      )}
                      {t.status === "completed" && t.dest_path && (
                        <button
                          type="button"
                          onClick={() => api.openInExplorer(t.dest_path!)}
                          className="inline-flex items-center gap-1.5 rounded-md bg-[#18191a] hover:bg-[#191a1b] border border-[#34343a] px-2.5 py-1 text-[12px] text-[#f7f8f8] cursor-pointer"
                        >
                          <FolderOpen className="w-3.5 h-3.5 text-[#828fff]" />
                          <span>Ouvrir</span>
                        </button>
                      )}
                      {!isRunning && (
                        <button
                          type="button"
                          onClick={() => handleDismiss(t.id)}
                          aria-label="Supprimer de l'écran Transferts"
                          title="Supprimer de l'écran Transferts"
                          className="inline-flex items-center gap-1 rounded-md bg-[#18191a] hover:bg-[#e5484d]/15 border border-[#34343a] px-2.5 py-1 text-[12px] text-[#8a8f98] hover:text-[#e5484d] cursor-pointer"
                        >
                          <Trash2 className="w-3.5 h-3.5" />
                          <span>Supprimer</span>
                        </button>
                      )}
                    </div>
                  </div>

                  {/* Progress Bar */}
                  <div className="space-y-1.5">
                    <div className="h-1.5 w-full rounded-full bg-[#18191a] overflow-hidden">
                      <div
                        className={`h-full transition-all duration-150 ${
                          t.status === "completed"
                            ? "bg-[#27a644]"
                            : t.status === "failed"
                              ? "bg-[#e5484d]"
                              : isVerifying
                                ? "bg-[#828fff]"
                                : "bg-[#5e6ad2]"
                        }`}
                        style={{ width: `${barPct}%` }}
                      />
                    </div>
                    <div className="flex flex-wrap items-center justify-between gap-2 text-[12px] font-mono-tabular text-[#8a8f98]">
                      {isVerifying ? (
                        <>
                          <span className="text-[#828fff]">
                            Vérification BLAKE3 : {formatBytes(t.verified_bytes)} /{" "}
                            {formatBytes(t.total_bytes)} ({verifyPct}%)
                          </span>
                          <span className="text-[#d0d6e0]">
                            {t.completed_files}/{t.total_files} fichier(s)
                            {t.total_bytes > 0 && t.verified_bytes >= t.total_bytes
                              ? " · Finalisation…"
                              : ""}
                          </span>
                        </>
                      ) : (
                        <>
                          <span>
                            {formatBytes(t.transferred_bytes)} / {formatBytes(t.total_bytes)} ({pct}%)
                          </span>
                          <span className="text-[#d0d6e0]">
                            {formatSpeed(t.speed_bps)} · ETA {formatEta(t.eta_seconds)}
                          </span>
                        </>
                      )}
                    </div>
                  </div>

                  {/* Sparkline & Technical Badges */}
                  <div className="grid grid-cols-1 md:grid-cols-3 gap-3 items-center pt-1">
                    <div className="md:col-span-2 flex flex-wrap items-center gap-1.5">
                      <span className="rounded bg-[#141516] border border-[#23252a] px-2 py-0.5 text-[11px] text-[#d0d6e0]">
                        {CONN_LABEL[t.connection_kind]}
                      </span>
                      <span className="rounded bg-[#141516] border border-[#23252a] px-2 py-0.5 text-[11px] font-mono-tabular text-[#8a8f98]">
                        {t.active_streams} flux QUIC · blocs {formatBytes(t.chunk_size)}
                      </span>
                      <span className="inline-flex items-center gap-1 rounded bg-[#141516] border border-[#23252a] px-2 py-0.5 text-[11px] text-[#7a7fad]">
                        <ShieldCheck className="w-3 h-3" />
                        <span>XChaCha20{t.encrypted_password ? " + Argon2id" : ""}</span>
                      </span>
                      {t.verified_blake3 && (
                        <span className="inline-flex items-center gap-1 rounded bg-[#27a644]/10 border border-[#27a644]/30 px-2 py-0.5 text-[11px] text-[#27a644]">
                          <CheckCircle2 className="w-3 h-3" />
                          <span>BLAKE3 OK</span>
                        </span>
                      )}
                    </div>
                    <div className="rounded-lg bg-[#010102] border border-[#23252a] px-2.5 py-1">
                      <SpeedSparkline points={t.speed_history} />
                    </div>
                  </div>

                  {t.error && (
                    <div
                      className={`flex items-center gap-2 text-[12px] ${
                        t.status === "connecting" ? "text-[#f0a020]" : "text-[#e5484d]"
                      }`}
                    >
                      <AlertCircle className="w-4 h-4 shrink-0" />
                      <span>{t.error}</span>
                    </div>
                  )}
                </div>
              );
            })}
          </div>
        )}
      </section>

      {/* History */}
      <section className="space-y-3">
        <div className="flex items-center justify-between">
          <div className="text-[13px] font-medium text-[#d0d6e0]">
            Historique ({history.length})
          </div>
          {history.length > 0 && (
            <button
              type="button"
              onClick={handleClearHistory}
              className="inline-flex items-center gap-1.5 text-[12px] text-[#8a8f98] hover:text-[#f7f8f8] cursor-pointer"
            >
              <Trash2 className="w-3.5 h-3.5" />
              <span>Effacer l'historique</span>
            </button>
          )}
        </div>

        {history.length === 0 ? (
          <div className="rounded-xl bg-[#0f1011] border border-[#23252a] p-4 text-[12px] text-[#62666d]">
            Aucun transfert archivé pour le moment.
          </div>
        ) : (
          <div className="rounded-xl bg-[#0f1011] border border-[#23252a] divide-y divide-[#23252a]">
            {history.map((h) => (
              <div
                key={`${h.id}-${h.finished_at_unix}`}
                className="px-4 py-3 flex items-center justify-between gap-3 hover:bg-[#141516]/60"
              >
                <div className="flex items-center gap-3 min-w-0">
                  {h.direction === "send" ? (
                    <ArrowUpFromLine className="w-4 h-4 text-[#828fff] shrink-0" />
                  ) : (
                    <ArrowDownToLine className="w-4 h-4 text-[#27a644] shrink-0" />
                  )}
                  <div className="min-w-0">
                    <div className="text-[13px] font-medium text-[#f7f8f8] truncate">
                      {h.display_name}
                    </div>
                    <div className="text-[11px] text-[#8a8f98] font-mono-tabular">
                      {h.peer_name} · {formatBytes(h.total_bytes)} ·{" "}
                      {formatDateTime(h.finished_at_unix)}
                    </div>
                  </div>
                </div>
                <div className="flex items-center gap-2 shrink-0">
                  <span
                    className={`text-[11px] px-2 py-0.5 rounded-full ${
                      h.status === "completed"
                        ? "bg-[#27a644]/15 text-[#27a644]"
                        : "bg-[#e5484d]/15 text-[#e5484d]"
                    }`}
                  >
                    {h.status === "completed" ? "Vérifié" : "Échec"}
                  </span>
                  {h.dest_path && (
                    <button
                      type="button"
                      onClick={() => api.openInExplorer(h.dest_path!)}
                      className="inline-flex items-center gap-1 rounded-md bg-[#18191a] hover:bg-[#191a1b] border border-[#34343a] px-2.5 py-1 text-[12px] text-[#d0d6e0] cursor-pointer"
                    >
                      <FolderOpen className="w-3.5 h-3.5" />
                      <span>Dossier</span>
                    </button>
                  )}
                  <button
                    type="button"
                    onClick={() => handleRemoveHistoryItem(h.id, h.finished_at_unix)}
                    aria-label="Supprimer de l'historique"
                    title="Supprimer de l'historique"
                    className="inline-flex items-center justify-center rounded-md p-1.5 text-[#8a8f98] hover:text-[#e5484d] hover:bg-[#18191a] cursor-pointer"
                  >
                    <Trash2 className="w-3.5 h-3.5" />
                  </button>
                </div>
              </div>
            ))}
          </div>
        )}
      </section>
    </div>
  );
}

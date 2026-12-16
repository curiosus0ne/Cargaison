import { useEffect, useRef, useState } from "react";
import { AlertCircle, Download, RefreshCw, Sparkles, X } from "lucide-react";
import type { Update } from "@tauri-apps/plugin-updater";
import { formatBytes } from "../utils/format";
import type { UpdateProgress } from "./UpdateBanner";

const COUNTDOWN_SECS = 5;

interface UpdateModalProps {
  currentVersion: string;
  update: Update;
  progress: UpdateProgress | null;
  autoInstall: boolean;
  activeTransfersCount: number;
  onInstall: () => void;
  onPostpone: () => void;
}

export function UpdateModal({
  currentVersion,
  update,
  progress,
  autoInstall,
  activeTransfersCount,
  onInstall,
  onPostpone,
}: UpdateModalProps) {
  const [secondsLeft, setSecondsLeft] = useState(COUNTDOWN_SECS);
  const triggeredRef = useRef(false);

  useEffect(() => {
    triggeredRef.current = false;
    setSecondsLeft(COUNTDOWN_SECS);
  }, [update.version]);

  useEffect(() => {
    const onKeyDown = (e: KeyboardEvent) => {
      if (e.key === "Escape" && !progress) {
        onPostpone();
      }
    };
    window.addEventListener("keydown", onKeyDown);
    return () => window.removeEventListener("keydown", onKeyDown);
  }, [progress, onPostpone]);

  useEffect(() => {
    if (!autoInstall || activeTransfersCount > 0 || progress) {
      setSecondsLeft(COUNTDOWN_SECS);
      return;
    }

    const id = window.setInterval(() => {
      setSecondsLeft((prev) => {
        if (prev <= 1) {
          window.clearInterval(id);
          if (!triggeredRef.current) {
            triggeredRef.current = true;
            onInstall();
          }
          return 0;
        }
        return prev - 1;
      });
    }, 1000);

    return () => window.clearInterval(id);
  }, [autoInstall, activeTransfersCount, progress, onInstall, update.version]);

  const pct =
    progress && progress.total && progress.total > 0
      ? Math.min(100, Math.round((progress.downloaded / progress.total) * 100))
      : null;

  const countdownPct = ((COUNTDOWN_SECS - secondsLeft) / COUNTDOWN_SECS) * 100;

  return (
    <div
      role="dialog"
      aria-modal="true"
      aria-labelledby="update-modal-title"
      className="fixed inset-0 z-50 flex items-center justify-center bg-black/75 backdrop-blur-xs p-4"
    >
      <div className="w-full max-w-md rounded-xl bg-[#0f1011] border border-[#34343a] shadow-2xl overflow-hidden">
        {/* Header */}
        <div className="px-5 py-3.5 border-b border-[#23252a] bg-[#141516] flex items-center justify-between gap-3">
          <div className="flex items-center gap-2.5 min-w-0">
            <div className="w-8 h-8 rounded-lg bg-[#5e6ad2]/15 border border-[#5e6ad2]/40 flex items-center justify-center shrink-0">
              {progress ? (
                <RefreshCw className="w-4 h-4 text-[#828fff] animate-spin" />
              ) : (
                <Sparkles className="w-4 h-4 text-[#828fff]" />
              )}
            </div>
            <div className="min-w-0">
              <h2
                id="update-modal-title"
                className="text-[14px] font-semibold text-[#f7f8f8] truncate"
              >
                Mise à jour automatique disponible
              </h2>
              <div className="text-[11px] font-mono-tabular text-[#8a8f98]">
                v{currentVersion || "—"} →{" "}
                <span className="text-[#828fff] font-medium">v{update.version}</span>
              </div>
            </div>
          </div>

          {!progress && (
            <button
              type="button"
              onClick={onPostpone}
              aria-label="Plus tard"
              className="rounded-md p-1 text-[#8a8f98] hover:text-[#f7f8f8] hover:bg-[#18191a] cursor-pointer shrink-0"
            >
              <X className="w-4 h-4" />
            </button>
          )}
        </div>

        {/* Body */}
        <div className="p-5 space-y-4">
          {update.body && (
            <div className="rounded-lg bg-[#141516] border border-[#23252a] p-3 text-[12px] text-[#d0d6e0] max-h-36 overflow-y-auto whitespace-pre-line leading-relaxed">
              {update.body}
            </div>
          )}

          {activeTransfersCount > 0 && !progress && (
            <div className="rounded-lg bg-[#f0a020]/10 border border-[#f0a020]/30 px-3 py-2.5 flex items-start gap-2 text-[12px] text-[#f0a020]">
              <AlertCircle className="w-4 h-4 shrink-0 mt-0.5" />
              <span>
                {activeTransfersCount} transfert(s) actif(s) : la mise à jour automatique attendra la fin de tes transferts.
              </span>
            </div>
          )}

          {progress ? (
            <div className="space-y-2">
              <div className="flex items-center justify-between text-[12px]">
                <span className="text-[#d0d6e0]">
                  {progress.phase === "installing"
                    ? "Installation et redémarrage automatique…"
                    : "Téléchargement de la mise à jour…"}
                </span>
                <span className="font-mono-tabular text-[#828fff]">
                  {progress.phase === "installing"
                    ? "100%"
                    : pct !== null
                      ? `${pct}%`
                      : formatBytes(progress.downloaded)}
                </span>
              </div>
              <div className="h-1.5 w-full rounded-full bg-[#18191a] overflow-hidden">
                <div
                  className="h-full bg-[#5e6ad2] transition-all duration-150"
                  style={{
                    width: `${
                      progress.phase === "installing" ? 100 : (pct ?? 35)
                    }%`,
                  }}
                />
              </div>
              {progress.phase === "downloading" && (
                <div className="text-[11px] font-mono-tabular text-[#8a8f98]">
                  {formatBytes(progress.downloaded)}
                  {progress.total ? ` / ${formatBytes(progress.total)}` : ""}
                </div>
              )}
            </div>
          ) : (
            autoInstall &&
            activeTransfersCount === 0 && (
              <div className="space-y-1.5">
                <div className="text-[12px] text-[#d0d6e0] font-mono-tabular">
                  Téléchargement et installation automatiques dans{" "}
                  <span className="text-[#828fff] font-semibold">{secondsLeft}s</span>…
                </div>
                <div className="h-1 w-full rounded-full bg-[#18191a] overflow-hidden">
                  <div
                    className="h-full bg-[#5e6ad2] transition-all duration-300"
                    style={{ width: `${countdownPct}%` }}
                  />
                </div>
              </div>
            )
          )}
        </div>

        {/* Footer */}
        {!progress && (
          <div className="px-5 py-3.5 border-t border-[#23252a] bg-[#141516] flex items-center justify-end gap-2">
            <button
              type="button"
              onClick={onPostpone}
              className="rounded-md bg-[#18191a] hover:bg-[#191a1b] border border-[#34343a] px-3 py-1.5 text-[12px] font-medium text-[#d0d6e0] cursor-pointer"
            >
              Plus tard
            </button>
            <button
              type="button"
              onClick={() => {
                if (!triggeredRef.current) {
                  triggeredRef.current = true;
                  onInstall();
                }
              }}
              className="inline-flex items-center gap-1.5 rounded-md bg-[#5e6ad2] hover:bg-[#828fff] px-3.5 py-1.5 text-[12px] font-medium text-white cursor-pointer"
            >
              <Download className="w-3.5 h-3.5" />
              <span>Mettre à jour maintenant</span>
            </button>
          </div>
        )}
      </div>
    </div>
  );
}

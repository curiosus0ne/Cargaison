import { Download, RefreshCw, X } from "lucide-react";
import type { Update } from "@tauri-apps/plugin-updater";
import { formatBytes } from "../utils/format";

export interface UpdateProgress {
  phase: "downloading" | "installing";
  downloaded: number;
  total: number | null;
}

interface UpdateBannerProps {
  update: Update;
  progress: UpdateProgress | null;
  onInstall: () => void;
  onDismiss: () => void;
}

export function UpdateBanner({
  update,
  progress,
  onInstall,
  onDismiss,
}: UpdateBannerProps) {
  const pct =
    progress && progress.total && progress.total > 0
      ? Math.min(100, Math.round((progress.downloaded / progress.total) * 100))
      : null;

  return (
    <div className="bg-[#141516] border-b border-[#5e6ad2]/50 px-5 py-2.5 flex flex-wrap items-center justify-between gap-3">
      <div className="flex items-center gap-3 min-w-0">
        <div className="w-7 h-7 rounded-md bg-[#5e6ad2]/15 border border-[#5e6ad2]/40 flex items-center justify-center shrink-0">
          {progress ? (
            <RefreshCw className="w-3.5 h-3.5 text-[#828fff] animate-spin" />
          ) : (
            <Download className="w-3.5 h-3.5 text-[#828fff]" />
          )}
        </div>
        <div className="min-w-0">
          <div className="text-[13px] font-medium text-[#f7f8f8] flex items-center gap-2">
            <span>
              Nouvelle version <span className="font-mono-tabular text-[#828fff]">v{update.version}</span> disponible
            </span>
            {progress && (
              <span className="text-[11px] font-mono-tabular text-[#8a8f98]">
                {progress.phase === "installing"
                  ? "Installation et redémarrage…"
                  : pct !== null
                    ? `${pct}% (${formatBytes(progress.downloaded)} / ${formatBytes(progress.total ?? 0)})`
                    : formatBytes(progress.downloaded)}
              </span>
            )}
          </div>
          {!progress && update.body && (
            <div className="text-[11px] text-[#8a8f98] truncate max-w-xl">
              {update.body}
            </div>
          )}
          {progress && (
            <div className="mt-1 h-1 w-64 max-w-full rounded-full bg-[#18191a] overflow-hidden">
              <div
                className="h-full bg-[#5e6ad2] transition-all duration-150"
                style={{ width: `${pct ?? 35}%` }}
              />
            </div>
          )}
        </div>
      </div>

      {!progress && (
        <div className="flex items-center gap-2 shrink-0">
          <button
            type="button"
            onClick={onInstall}
            className="inline-flex items-center gap-1.5 rounded-md bg-[#5e6ad2] hover:bg-[#828fff] px-3 py-1.5 text-[12px] font-medium text-white cursor-pointer"
          >
            <Download className="w-3.5 h-3.5" />
            <span>Mettre à jour et redémarrer</span>
          </button>
          <button
            type="button"
            onClick={onDismiss}
            aria-label="Plus tard"
            className="inline-flex items-center gap-1 rounded-md bg-[#18191a] hover:bg-[#191a1b] border border-[#34343a] px-2.5 py-1.5 text-[12px] text-[#8a8f98] hover:text-[#f7f8f8] cursor-pointer"
          >
            <X className="w-3.5 h-3.5" />
            <span>Plus tard</span>
          </button>
        </div>
      )}
    </div>
  );
}

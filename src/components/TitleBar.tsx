import { useEffect, useState } from "react";
import { getCurrentWindow } from "@tauri-apps/api/window";
import { Minus, Square, Copy, X, ShieldCheck } from "lucide-react";
import type { NodeStatus } from "../types";

interface TitleBarProps {
  nodeStatus: NodeStatus | null;
}

export function TitleBar({ nodeStatus }: TitleBarProps) {
  const [maximized, setMaximized] = useState(false);

  useEffect(() => {
    const win = getCurrentWindow();
    win.isMaximized().then(setMaximized).catch(() => {});
    const unlisten = win.onResized(async () => {
      try {
        setMaximized(await win.isMaximized());
      } catch {
        // ignore
      }
    });
    return () => {
      unlisten.then((fn) => fn()).catch(() => {});
    };
  }, []);

  const win = getCurrentWindow();

  const statusText = !nodeStatus
    ? "Initialisation P2P…"
    : nodeStatus.relay_connected
      ? "P2P prêt · Relais + Direct"
      : nodeStatus.online
        ? "P2P prêt · Local"
        : "Hors ligne";

  const dotColor = !nodeStatus
    ? "bg-[#f0a020]"
    : nodeStatus.online
      ? "bg-[#27a644]"
      : "bg-[#e5484d]";

  return (
    <header
      data-tauri-drag-region
      className="h-9 shrink-0 bg-[#010102] border-b border-[#23252a] flex items-center justify-between pl-3 pr-0 select-none"
    >
      <div data-tauri-drag-region className="flex items-center gap-2.5">
        <img
          src="/icon.png"
          alt="Cargaison"
          className="w-4 h-4 rounded-[4px] shrink-0 pointer-events-none"
        />
        <span
          data-tauri-drag-region
          className="text-[13px] font-semibold tracking-tight text-[#f7f8f8]"
        >
          Cargaison
        </span>
        <span className="inline-flex items-center gap-1.5 rounded-full bg-[#0f1011] border border-[#23252a] px-2 py-0.5 text-[11px] text-[#8a8f98]">
          <span className={`h-1.5 w-1.5 rounded-full ${dotColor}`} />
          <span>{statusText}</span>
        </span>
        <span className="hidden sm:inline-flex items-center gap-1 text-[11px] text-[#7a7fad]">
          <ShieldCheck className="w-3 h-3" />
          <span>E2E TLS 1.3 + XChaCha20</span>
        </span>
      </div>

      <div className="flex items-center h-full">
        <button
          type="button"
          onClick={() => win.minimize()}
          aria-label="Réduire"
          className="h-full w-11 inline-flex items-center justify-center text-[#8a8f98] hover:text-[#f7f8f8] hover:bg-[#141516] cursor-pointer"
        >
          <Minus className="w-3.5 h-3.5" />
        </button>
        <button
          type="button"
          onClick={() => win.toggleMaximize()}
          aria-label={maximized ? "Restaurer" : "Agrandir"}
          className="h-full w-11 inline-flex items-center justify-center text-[#8a8f98] hover:text-[#f7f8f8] hover:bg-[#141516] cursor-pointer"
        >
          {maximized ? <Copy className="w-3 h-3" /> : <Square className="w-3 h-3" />}
        </button>
        <button
          type="button"
          onClick={() => win.close()}
          aria-label="Fermer"
          className="h-full w-11 inline-flex items-center justify-center text-[#8a8f98] hover:text-white hover:bg-[#e5484d] cursor-pointer"
        >
          <X className="w-3.5 h-3.5" />
        </button>
      </div>
    </header>
  );
}

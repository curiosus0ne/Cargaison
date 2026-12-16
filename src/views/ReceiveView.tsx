import { useEffect, useState } from "react";
import { open } from "@tauri-apps/plugin-dialog";
import {
  ArrowDownToLine,
  FolderOpen,
  Lock,
  ShieldCheck,
  Check,
  X,
  ClipboardPaste,
} from "lucide-react";
import { api } from "../api";
import type { IncomingFriendOffer, TicketPreview } from "../types";
import { formatBytes } from "../utils/format";

interface ReceiveViewProps {
  defaultDownloadDir: string;
  incomingOffers: IncomingFriendOffer[];
  onRefreshOffers: () => void;
  onTransferStarted: () => void;
  onNotify: (msg: string, isError?: boolean) => void;
}

export function ReceiveView({
  defaultDownloadDir,
  incomingOffers,
  onRefreshOffers,
  onTransferStarted,
  onNotify,
}: ReceiveViewProps) {
  const [ticketInput, setTicketInput] = useState("");
  const [preview, setPreview] = useState<TicketPreview | null>(null);
  const [ticketError, setTicketError] = useState<string | null>(null);
  const [destDir, setDestDir] = useState(defaultDownloadDir);
  const [password, setPassword] = useState("");
  const [busy, setBusy] = useState(false);

  const [offerPasswords, setOfferPasswords] = useState<Record<string, string>>({});
  const [offerDirs, setOfferDirs] = useState<Record<string, string>>({});

  useEffect(() => {
    if (!destDir && defaultDownloadDir) {
      setDestDir(defaultDownloadDir);
    }
  }, [defaultDownloadDir, destDir]);

  useEffect(() => {
    const trimmed = ticketInput.trim();
    if (!trimmed) {
      setPreview(null);
      setTicketError(null);
      return;
    }
    let cancelled = false;
    api
      .inspectTicket(trimmed)
      .then((res) => {
        if (!cancelled) {
          setPreview(res);
          setTicketError(null);
        }
      })
      .catch((err) => {
        if (!cancelled) {
          setPreview(null);
          setTicketError(String(err));
        }
      });
    return () => {
      cancelled = true;
    };
  }, [ticketInput]);

  const pasteTicket = async () => {
    try {
      const txt = await navigator.clipboard.readText();
      setTicketInput(txt.trim());
    } catch {
      onNotify("Impossible de lire le presse-papiers.", true);
    }
  };

  const pickDest = async (forOfferId?: string) => {
    const chosen = await open({
      directory: true,
      multiple: false,
      title: "Choisir le dossier de destination",
    });
    if (typeof chosen === "string") {
      if (forOfferId) {
        setOfferDirs((prev) => ({ ...prev, [forOfferId]: chosen }));
      } else {
        setDestDir(chosen);
      }
    }
  };

  const startTicketReceive = async () => {
    if (!preview) return;
    if (preview.has_password && !password) {
      onNotify("Ce ticket exige un mot de passe.", true);
      return;
    }
    setBusy(true);
    try {
      await api.receiveFromTicket(
        ticketInput.trim(),
        destDir || null,
        preview.has_password ? password : null
      );
      setTicketInput("");
      setPassword("");
      setPreview(null);
      onNotify("Téléchargement P2P démarré.");
      onTransferStarted();
    } catch (err) {
      onNotify(String(err), true);
    } finally {
      setBusy(false);
    }
  };

  const handleOfferDecision = async (offer: IncomingFriendOffer, accept: boolean) => {
    try {
      const pwd = offerPasswords[offer.offer_id] ?? null;
      const dir = offerDirs[offer.offer_id] ?? (destDir || null);
      if (accept && offer.requires_password && !pwd) {
        onNotify("Saisis le mot de passe requis pour accepter ce transfert.", true);
        return;
      }
      await api.respondFriendOffer(offer.offer_id, accept, dir, pwd);
      onRefreshOffers();
      if (accept) {
        onNotify(`Transfert de ${offer.sender_name} accepté.`);
        onTransferStarted();
      }
    } catch (err) {
      onNotify(String(err), true);
    }
  };

  return (
    <div className="h-full overflow-y-auto px-6 py-5 space-y-6">
      <div>
        <h1 className="text-[22px] font-semibold tracking-tight text-[#f7f8f8]">
          Recevoir des fichiers
        </h1>
        <p className="text-[13px] text-[#8a8f98] mt-0.5">
          Accepte les envois directs de tes amis ou colle un ticket jetable <span className="font-mono-tabular text-[#d0d6e0]">CARG1-…</span>
        </p>
      </div>

      {/* Incoming Friend Offers */}
      {incomingOffers.length > 0 && (
        <section className="space-y-3">
          <div className="text-[13px] font-medium text-[#d0d6e0]">
            Offres en attente de tes amis ({incomingOffers.length})
          </div>
          <div className="space-y-3">
            {incomingOffers.map((offer) => {
              const chosenDir = offerDirs[offer.offer_id] ?? destDir;
              return (
                <div
                  key={offer.offer_id}
                  className="rounded-xl bg-[#141516] border border-[#5e6ad2]/60 p-4 space-y-3"
                >
                  <div className="flex flex-wrap items-center justify-between gap-2">
                    <div>
                      <div className="text-[14px] font-semibold text-[#f7f8f8]">
                        {offer.sender_name} veut t'envoyer{" "}
                        <span className="text-[#828fff]">
                          {offer.manifest.display_name}
                        </span>
                      </div>
                      <div className="text-[12px] text-[#8a8f98] mt-0.5 flex items-center gap-3">
                        <span className="font-mono-tabular">
                          {offer.manifest.total_files} fichier(s) ·{" "}
                          {formatBytes(offer.manifest.total_bytes)}
                        </span>
                        <span className="inline-flex items-center gap-1 font-mono-tabular text-[#7a7fad]">
                          <ShieldCheck className="w-3.5 h-3.5" />
                          {offer.sender_fingerprint}
                        </span>
                      </div>
                    </div>
                  </div>

                  <div className="grid grid-cols-1 md:grid-cols-2 gap-2.5">
                    <div className="flex items-center gap-2">
                      <input
                        type="text"
                        readOnly
                        value={chosenDir}
                        className="flex-1 rounded-md bg-[#0f1011] border border-[#23252a] px-2.5 py-1.5 text-[12px] font-mono-tabular text-[#d0d6e0] truncate"
                      />
                      <button
                        type="button"
                        onClick={() => pickDest(offer.offer_id)}
                        className="inline-flex items-center gap-1.5 rounded-md bg-[#18191a] hover:bg-[#191a1b] border border-[#34343a] px-2.5 py-1.5 text-[12px] text-[#f7f8f8] cursor-pointer"
                      >
                        <FolderOpen className="w-3.5 h-3.5" />
                        <span>Dossier</span>
                      </button>
                    </div>

                    {offer.requires_password && (
                      <input
                        type="password"
                        value={offerPasswords[offer.offer_id] ?? ""}
                        onChange={(e) =>
                          setOfferPasswords((prev) => ({
                            ...prev,
                            [offer.offer_id]: e.target.value,
                          }))
                        }
                        placeholder="Mot de passe requis"
                        className="rounded-md bg-[#0f1011] border border-[#23252a] px-3 py-1.5 text-[13px] text-[#f7f8f8]"
                      />
                    )}
                  </div>

                  <div className="flex items-center justify-end gap-2">
                    <button
                      type="button"
                      onClick={() => handleOfferDecision(offer, false)}
                      className="inline-flex items-center gap-1.5 rounded-md bg-[#18191a] hover:bg-[#e5484d]/20 border border-[#34343a] px-3 py-1.5 text-[13px] text-[#d0d6e0] cursor-pointer"
                    >
                      <X className="w-4 h-4" />
                      <span>Refuser</span>
                    </button>
                    <button
                      type="button"
                      onClick={() => handleOfferDecision(offer, true)}
                      className="inline-flex items-center gap-1.5 rounded-md bg-[#27a644] hover:bg-[#2eb84d] px-3.5 py-1.5 text-[13px] font-medium text-white cursor-pointer"
                    >
                      <Check className="w-4 h-4" />
                      <span>Accepter et télécharger</span>
                    </button>
                  </div>
                </div>
              );
            })}
          </div>
        </section>
      )}

      {/* Receive via Ticket */}
      <section className="rounded-xl bg-[#0f1011] border border-[#23252a] p-5 space-y-4">
        <div className="flex items-center justify-between">
          <div className="text-[14px] font-medium text-[#f7f8f8]">
            Recevoir via un ticket jetable
          </div>
          <button
            type="button"
            onClick={pasteTicket}
            className="inline-flex items-center gap-1.5 rounded-md bg-[#141516] hover:bg-[#18191a] border border-[#23252a] px-2.5 py-1 text-[12px] text-[#d0d6e0] cursor-pointer"
          >
            <ClipboardPaste className="w-3.5 h-3.5 text-[#828fff]" />
            <span>Coller</span>
          </button>
        </div>

        <textarea
          rows={3}
          value={ticketInput}
          onChange={(e) => setTicketInput(e.target.value)}
          placeholder="Colle ici le ticket CARG1-..."
          className="w-full rounded-lg bg-[#010102] border border-[#23252a] px-3 py-2.5 text-[12px] font-mono-tabular text-[#f7f8f8] placeholder-[#62666d] resize-none"
        />

        {ticketError && (
          <div className="text-[12px] text-[#e5484d]">{ticketError}</div>
        )}

        {preview && (
          <div className="rounded-lg bg-[#141516] border border-[#34343a] p-3.5 space-y-2">
            <div className="flex items-center justify-between gap-3">
              <div className="text-[14px] font-semibold text-[#f7f8f8]">
                {preview.display_name}
              </div>
              {preview.has_password && (
                <span className="inline-flex items-center gap-1 rounded-full bg-[#18191a] border border-[#34343a] px-2 py-0.5 text-[11px] text-[#828fff]">
                  <Lock className="w-3 h-3" />
                  <span>Protégé par mot de passe</span>
                </span>
              )}
            </div>
            <div className="text-[12px] text-[#8a8f98] font-mono-tabular">
              {preview.total_files} fichier(s) · {formatBytes(preview.total_bytes)}
            </div>
          </div>
        )}

        <div className="grid grid-cols-1 md:grid-cols-2 gap-3 pt-1">
          <div className="space-y-1.5">
            <label className="text-[12px] text-[#8a8f98]">
              Dossier de destination
            </label>
            <div className="flex items-center gap-2">
              <input
                type="text"
                readOnly
                value={destDir}
                className="flex-1 rounded-md bg-[#141516] border border-[#23252a] px-3 py-2 text-[12px] font-mono-tabular text-[#d0d6e0] truncate"
              />
              <button
                type="button"
                onClick={() => pickDest()}
                className="inline-flex items-center gap-1.5 rounded-md bg-[#18191a] hover:bg-[#191a1b] border border-[#34343a] px-3 py-2 text-[13px] text-[#f7f8f8] cursor-pointer shrink-0"
              >
                <FolderOpen className="w-4 h-4 text-[#828fff]" />
                <span>Parcourir</span>
              </button>
            </div>
          </div>

          {preview?.has_password && (
            <div className="space-y-1.5">
              <label className="text-[12px] text-[#8a8f98]">
                Mot de passe du transfert
              </label>
              <input
                type="password"
                value={password}
                onChange={(e) => setPassword(e.target.value)}
                placeholder="Saisis le mot de passe"
                className="w-full rounded-md bg-[#141516] border border-[#23252a] px-3 py-2 text-[13px] text-[#f7f8f8]"
              />
            </div>
          )}
        </div>

        <div className="flex justify-end pt-1">
          <button
            type="button"
            disabled={!preview || busy}
            onClick={startTicketReceive}
            className="inline-flex items-center gap-2 rounded-md bg-[#5e6ad2] hover:bg-[#828fff] disabled:opacity-40 px-4 py-2 text-[13px] font-medium text-white cursor-pointer disabled:cursor-not-allowed"
          >
            <ArrowDownToLine className="w-4 h-4" />
            <span>{busy ? "Connexion…" : "Télécharger en P2P"}</span>
          </button>
        </div>
      </section>
    </div>
  );
}

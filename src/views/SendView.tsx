import { useEffect, useState } from "react";
import { open } from "@tauri-apps/plugin-dialog";
import { getCurrentWebview } from "@tauri-apps/api/webview";
import {
  UploadCloud,
  FilePlus,
  FolderPlus,
  Folder,
  File as FileIcon,
  Trash2,
  Lock,
  Ticket,
  Users,
  Copy,
  Check,
  Zap,
  Send,
} from "lucide-react";
import { api } from "../api";
import { InfoTooltip } from "../components/InfoTooltip";
import type { FriendEntry, LocalPathSummary, OfferCreated } from "../types";
import { formatBytes } from "../utils/format";

interface SendViewProps {
  friends: FriendEntry[];
  preselectedFriendId: string | null;
  onClearPreselectedFriend: () => void;
  onTransferStarted: () => void;
  onNotify: (msg: string, isError?: boolean) => void;
}

export function SendView({
  friends,
  preselectedFriendId,
  onClearPreselectedFriend,
  onTransferStarted,
  onNotify,
}: SendViewProps) {
  const [items, setItems] = useState<LocalPathSummary[]>([]);
  const [mode, setMode] = useState<"ticket" | "friend">(
    preselectedFriendId ? "friend" : "ticket"
  );
  const [selectedFriendId, setSelectedFriendId] = useState<string>(
    preselectedFriendId ?? ""
  );
  const [usePassword, setUsePassword] = useState(false);
  const [password, setPassword] = useState("");
  const [dragging, setDragging] = useState(false);
  const [busy, setBusy] = useState(false);
  const [createdOffer, setCreatedOffer] = useState<OfferCreated | null>(null);
  const [copiedTicket, setCopiedTicket] = useState(false);

  useEffect(() => {
    if (preselectedFriendId) {
      setMode("friend");
      setSelectedFriendId(preselectedFriendId);
      onClearPreselectedFriend();
    }
  }, [preselectedFriendId, onClearPreselectedFriend]);

  useEffect(() => {
    if (mode === "friend" && !selectedFriendId && friends.length > 0) {
      setSelectedFriendId(friends[0].endpoint_id);
    }
  }, [mode, selectedFriendId, friends]);

  const appendPaths = async (rawPaths: string[]) => {
    if (rawPaths.length === 0) return;
    try {
      const summaries = await api.inspectLocalPaths(rawPaths);
      setItems((prev) => {
        const existing = new Set(prev.map((x) => x.path));
        const merged = [...prev];
        for (const s of summaries) {
          if (!existing.has(s.path)) {
            merged.push(s);
          }
        }
        return merged;
      });
      setCreatedOffer(null);
    } catch (err) {
      onNotify(String(err), true);
    }
  };

  useEffect(() => {
    let unlisten: (() => void) | undefined;
    getCurrentWebview()
      .onDragDropEvent((event) => {
        if (event.payload.type === "enter" || event.payload.type === "over") {
          setDragging(true);
        } else if (event.payload.type === "leave") {
          setDragging(false);
        } else if (event.payload.type === "drop") {
          setDragging(false);
          appendPaths(event.payload.paths);
        }
      })
      .then((fn) => {
        unlisten = fn;
      })
      .catch(() => {});

    return () => {
      if (unlisten) unlisten();
    };
  }, []);

  const pickFiles = async () => {
    const selected = await open({
      multiple: true,
      directory: false,
      title: "Choisir un ou plusieurs fichiers à envoyer",
    });
    if (Array.isArray(selected)) {
      await appendPaths(selected);
    } else if (typeof selected === "string") {
      await appendPaths([selected]);
    }
  };

  const pickFolders = async () => {
    const selected = await open({
      multiple: true,
      directory: true,
      title: "Choisir un ou plusieurs dossiers à envoyer",
    });
    if (Array.isArray(selected)) {
      await appendPaths(selected);
    } else if (typeof selected === "string") {
      await appendPaths([selected]);
    }
  };

  const totalBytes = items.reduce((acc, i) => acc + i.size_bytes, 0);
  const totalFiles = items.reduce((acc, i) => acc + i.file_count, 0);

  const handleCreateOrSend = async () => {
    if (items.length === 0) return;
    if (usePassword && !password.trim()) {
      onNotify("Saisis un mot de passe ou désactive la protection.", true);
      return;
    }
    setBusy(true);
    try {
      const paths = items.map((i) => i.path);
      const pwd = usePassword ? password : null;
      if (mode === "ticket") {
        const offer = await api.createTicketOffer(paths, pwd);
        setCreatedOffer(offer);
        onNotify("Ticket P2P chiffré généré. Prêt pour ton ami.");
      } else {
        if (!selectedFriendId) {
          onNotify("Sélectionne un ami destinataire.", true);
          return;
        }
        await api.sendToFriend(selectedFriendId, paths, pwd);
        onNotify("Offre envoyée directement à ton ami.");
        setItems([]);
        setPassword("");
        onTransferStarted();
      }
    } catch (err) {
      onNotify(String(err), true);
    } finally {
      setBusy(false);
    }
  };

  const copyTicket = async () => {
    if (!createdOffer) return;
    await navigator.clipboard.writeText(createdOffer.ticket);
    setCopiedTicket(true);
    setTimeout(() => setCopiedTicket(false), 1800);
  };

  return (
    <div className="h-full overflow-y-auto px-6 py-5 space-y-5">
      <div className="flex items-start justify-between gap-4">
        <div>
          <h1 className="text-[22px] font-semibold tracking-tight text-[#f7f8f8]">
            Envoyer des fichiers ou dossiers
          </h1>
          <p className="text-[13px] text-[#8a8f98] mt-0.5">
            Aucune limite de taille ni de débit. Découpage multi-flux QUIC automatique et chiffrement de bout en bout.
          </p>
        </div>
        <span className="inline-flex items-center gap-1.5 rounded-md bg-[#0f1011] border border-[#23252a] px-2.5 py-1 text-[12px] text-[#d0d6e0] shrink-0">
          <Zap className="w-3.5 h-3.5 text-[#828fff]" />
          <span>Multi-flux adaptatif</span>
          <InfoTooltip
            align="right"
            title="Découpage automatique haute vitesse"
            content="Les gros fichiers sont automatiquement découpés en blocs et transférés en parallèle sur plusieurs flux QUIC pour saturer ta connexion, sans créer de fichiers temporaires."
          />
        </span>
      </div>

      {/* Native Windows Dropzone */}
      <div
        className={`rounded-xl border border-dashed p-6 transition-colors ${
          dragging
            ? "bg-[#5e6ad2]/10 border-[#828fff]"
            : "bg-[#0f1011] border-[#34343a] hover:border-[#3e3e44]"
        }`}
      >
        <div className="flex flex-col items-center text-center gap-3">
          <div className="w-11 h-11 rounded-lg bg-[#141516] border border-[#23252a] flex items-center justify-center">
            <UploadCloud className="w-5 h-5 text-[#828fff]" />
          </div>
          <div>
            <div className="text-[14px] font-medium text-[#f7f8f8]">
              Glisse-dépose tes fichiers ou dossiers complets ici
            </div>
            <div className="text-[12px] text-[#8a8f98] mt-1">
              L'arborescence complète des dossiers est conservée. Aucune copie temporaire sur disque.
            </div>
          </div>
          <div className="flex flex-wrap items-center justify-center gap-2 pt-1">
            <button
              type="button"
              onClick={pickFiles}
              className="inline-flex items-center gap-2 rounded-md bg-[#18191a] hover:bg-[#191a1b] border border-[#34343a] px-3 py-1.5 text-[13px] font-medium text-[#f7f8f8] cursor-pointer"
            >
              <FilePlus className="w-4 h-4 text-[#828fff]" />
              <span>Ajouter des fichiers</span>
            </button>
            <button
              type="button"
              onClick={pickFolders}
              className="inline-flex items-center gap-2 rounded-md bg-[#18191a] hover:bg-[#191a1b] border border-[#34343a] px-3 py-1.5 text-[13px] font-medium text-[#f7f8f8] cursor-pointer"
            >
              <FolderPlus className="w-4 h-4 text-[#828fff]" />
              <span>Ajouter un dossier</span>
            </button>
          </div>
        </div>
      </div>

      {/* Selected items */}
      {items.length > 0 && (
        <div className="rounded-xl bg-[#0f1011] border border-[#23252a] overflow-hidden">
          <div className="px-4 py-2.5 border-b border-[#23252a] flex items-center justify-between bg-[#141516]">
            <div className="text-[12px] font-medium text-[#d0d6e0]">
              Sélection ({items.length} élément{items.length > 1 ? "s" : ""} ·{" "}
              <span className="font-mono-tabular">{totalFiles}</span> fichier
              {totalFiles > 1 ? "s" : ""} ·{" "}
              <span className="font-mono-tabular text-[#f7f8f8]">
                {formatBytes(totalBytes)}
              </span>
              )
            </div>
            <button
              type="button"
              onClick={() => {
                setItems([]);
                setCreatedOffer(null);
              }}
              className="text-[12px] text-[#8a8f98] hover:text-[#f7f8f8] cursor-pointer"
            >
              Tout vider
            </button>
          </div>
          <ul className="divide-y divide-[#23252a] max-h-48 overflow-y-auto">
            {items.map((item) => (
              <li
                key={item.path}
                className="px-4 py-2.5 flex items-center justify-between gap-3 hover:bg-[#141516]/60"
              >
                <div className="flex items-center gap-3 min-w-0">
                  {item.is_dir ? (
                    <Folder className="w-4 h-4 text-[#828fff] shrink-0" />
                  ) : (
                    <FileIcon className="w-4 h-4 text-[#8a8f98] shrink-0" />
                  )}
                  <div className="min-w-0">
                    <div className="text-[13px] font-medium text-[#f7f8f8] truncate">
                      {item.name}
                    </div>
                    <div className="text-[11px] text-[#62666d] truncate font-mono-tabular">
                      {item.path}
                    </div>
                  </div>
                </div>
                <div className="flex items-center gap-3 shrink-0">
                  <span className="text-[12px] font-mono-tabular text-[#8a8f98]">
                    {item.is_dir
                      ? `${item.file_count} fich. · ${formatBytes(item.size_bytes)}`
                      : formatBytes(item.size_bytes)}
                  </span>
                  <button
                    type="button"
                    aria-label={`Retirer ${item.name}`}
                    onClick={() =>
                      setItems((prev) => prev.filter((x) => x.path !== item.path))
                    }
                    className="p-1 rounded text-[#8a8f98] hover:text-[#e5484d] hover:bg-[#18191a] cursor-pointer"
                  >
                    <Trash2 className="w-3.5 h-3.5" />
                  </button>
                </div>
              </li>
            ))}
          </ul>
        </div>
      )}

      {/* Mode & security options */}
      <div className="grid grid-cols-1 lg:grid-cols-2 gap-4">
        <div className="rounded-xl bg-[#0f1011] border border-[#23252a] p-4 space-y-3">
          <div className="inline-flex items-center gap-1.5 text-[13px] font-medium text-[#f7f8f8]">
            <span>Méthode d'envoi</span>
            <InfoTooltip
              align="left"
              title="Ticket jetable vs Ami"
              content="Ticket jetable : génère un code unique CARG1-… à copier-coller à n'importe qui. Envoyer à un ami : pousse l'offre directement sur le PC d'un ami déjà ajouté dans ton carnet."
            />
          </div>
          <div className="grid grid-cols-2 gap-2">
            <button
              type="button"
              onClick={() => setMode("ticket")}
              className={`flex items-center justify-center gap-2 rounded-lg px-3 py-2 text-[13px] font-medium border cursor-pointer ${
                mode === "ticket"
                  ? "bg-[#18191a] border-[#5e6ad2] text-[#f7f8f8]"
                  : "bg-[#141516] border-[#23252a] text-[#8a8f98] hover:text-[#f7f8f8]"
              }`}
            >
              <Ticket className="w-4 h-4 text-[#828fff]" />
              <span>Ticket jetable</span>
            </button>
            <button
              type="button"
              onClick={() => setMode("friend")}
              className={`flex items-center justify-center gap-2 rounded-lg px-3 py-2 text-[13px] font-medium border cursor-pointer ${
                mode === "friend"
                  ? "bg-[#18191a] border-[#5e6ad2] text-[#f7f8f8]"
                  : "bg-[#141516] border-[#23252a] text-[#8a8f98] hover:text-[#f7f8f8]"
              }`}
            >
              <Users className="w-4 h-4 text-[#828fff]" />
              <span>Envoyer à un ami</span>
            </button>
          </div>

          {mode === "friend" && (
            <div className="pt-1">
              {friends.length === 0 ? (
                <p className="text-[12px] text-[#8a8f98]">
                  Aucun ami enregistré pour l'instant. Ajoute un ami dans l'onglet « Amis » ou utilise un ticket jetable.
                </p>
              ) : (
                <select
                  value={selectedFriendId}
                  onChange={(e) => setSelectedFriendId(e.target.value)}
                  className="w-full rounded-md bg-[#141516] border border-[#23252a] px-3 py-2 text-[13px] text-[#f7f8f8]"
                >
                  {friends.map((f) => (
                    <option key={f.endpoint_id} value={f.endpoint_id}>
                      {f.alias} ({f.fingerprint})
                    </option>
                  ))}
                </select>
              )}
            </div>
          )}
        </div>

        <div className="rounded-xl bg-[#0f1011] border border-[#23252a] p-4 space-y-3">
          <div className="flex items-center justify-between">
            <div className="flex items-center gap-2 text-[13px] font-medium text-[#f7f8f8]">
              <Lock className="w-4 h-4 text-[#7a7fad]" />
              <span>Mot de passe additionnel</span>
              <InfoTooltip
                title="Double protection par mot de passe"
                content="Optionnel : même avec le ticket, ton ami devra saisir ce mot de passe (Argon2id) pour déchiffrer et démarrer le téléchargement. Pratique pour des fichiers très sensibles."
              />
            </div>
            <label className="inline-flex items-center gap-2 cursor-pointer">
              <input
                type="checkbox"
                checked={usePassword}
                onChange={(e) => setUsePassword(e.target.checked)}
                className="accent-[#5e6ad2] w-4 h-4 cursor-pointer"
              />
              <span className="text-[12px] text-[#8a8f98]">Activer</span>
            </label>
          </div>

          {usePassword ? (
            <input
              type="password"
              value={password}
              onChange={(e) => setPassword(e.target.value)}
              placeholder="Mot de passe partagé (Argon2id + XChaCha20)"
              className="w-full rounded-md bg-[#141516] border border-[#23252a] px-3 py-2 text-[13px] text-[#f7f8f8] placeholder-[#62666d]"
            />
          ) : (
            <p className="text-[12px] text-[#8a8f98]">
              Le transfert reste chiffré de bout en bout par clé de session 256 bits + TLS 1.3 Ed25519.
            </p>
          )}
        </div>
      </div>

      {/* Primary Action */}
      <div className="flex items-center justify-end gap-3">
        <button
          type="button"
          disabled={items.length === 0 || busy || (mode === "friend" && friends.length === 0)}
          onClick={handleCreateOrSend}
          className="inline-flex items-center gap-2 rounded-md bg-[#5e6ad2] hover:bg-[#828fff] disabled:opacity-40 disabled:hover:bg-[#5e6ad2] px-4 py-2 text-[13px] font-medium text-white cursor-pointer disabled:cursor-not-allowed"
        >
          <Send className="w-4 h-4" />
          <span>
            {busy
              ? "Préparation…"
              : mode === "ticket"
                ? "Générer le ticket P2P"
                : "Envoyer maintenant"}
          </span>
        </button>
      </div>

      {/* Generated Ticket Box */}
      {createdOffer && (
        <div className="rounded-xl bg-[#141516] border border-[#5e6ad2]/60 p-4 space-y-3">
          <div className="flex items-center justify-between">
            <div>
              <div className="text-[13px] font-semibold text-[#f7f8f8]">
                Ticket prêt à partager ({createdOffer.manifest.display_name})
              </div>
              <div className="text-[12px] text-[#8a8f98]">
                Envoie ce ticket à ton ami sur Discord / SMS. Garde Cargaison ouvert pendant le transfert.
              </div>
            </div>
            <button
              type="button"
              onClick={copyTicket}
              className="inline-flex items-center gap-1.5 rounded-md bg-[#5e6ad2] hover:bg-[#828fff] px-3 py-1.5 text-[12px] font-medium text-white cursor-pointer"
            >
              {copiedTicket ? (
                <>
                  <Check className="w-3.5 h-3.5" />
                  <span>Copié</span>
                </>
              ) : (
                <>
                  <Copy className="w-3.5 h-3.5" />
                  <span>Copier le ticket</span>
                </>
              )}
            </button>
          </div>
          <div className="rounded-md bg-[#010102] border border-[#23252a] p-2.5 text-[12px] font-mono-tabular text-[#d0d6e0] break-all select-text-allowed max-h-24 overflow-y-auto">
            {createdOffer.ticket}
          </div>
        </div>
      )}
    </div>
  );
}

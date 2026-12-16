import { useState } from "react";
import {
  UserPlus,
  Copy,
  Check,
  Wifi,
  Send,
  Trash2,
  ShieldCheck,
} from "lucide-react";
import { api } from "../api";
import { InfoTooltip } from "../components/InfoTooltip";
import type { FriendEntry, IdentityInfo } from "../types";

interface FriendsViewProps {
  identity: IdentityInfo | null;
  friends: FriendEntry[];
  onFriendsChanged: (list: FriendEntry[]) => void;
  onSendToFriend: (friendId: string) => void;
  onNotify: (msg: string, isError?: boolean) => void;
}

export function FriendsView({
  identity,
  friends,
  onFriendsChanged,
  onSendToFriend,
  onNotify,
}: FriendsViewProps) {
  const [friendCode, setFriendCode] = useState("");
  const [alias, setAlias] = useState("");
  const [copiedCode, setCopiedCode] = useState(false);
  const [pingResults, setPingResults] = useState<Record<string, string>>({});

  const copyMyCode = async () => {
    if (!identity) return;
    await navigator.clipboard.writeText(identity.friend_code);
    setCopiedCode(true);
    setTimeout(() => setCopiedCode(false), 1800);
  };

  const handleAddFriend = async (e: React.FormEvent) => {
    e.preventDefault();
    if (!friendCode.trim()) return;
    try {
      const updated = await api.addFriend(
        friendCode.trim(),
        alias.trim() ? alias.trim() : null
      );
      onFriendsChanged(updated);
      setFriendCode("");
      setAlias("");
      onNotify("Ami ajouté au carnet.");
    } catch (err) {
      onNotify(String(err), true);
    }
  };

  const toggleAutoAccept = async (f: FriendEntry) => {
    try {
      const updated = await api.updateFriend(
        f.endpoint_id,
        f.alias,
        !f.auto_accept
      );
      onFriendsChanged(updated);
    } catch (err) {
      onNotify(String(err), true);
    }
  };

  const handleRemove = async (endpointId: string) => {
    try {
      const updated = await api.removeFriend(endpointId);
      onFriendsChanged(updated);
      onNotify("Ami retiré.");
    } catch (err) {
      onNotify(String(err), true);
    }
  };

  const handlePing = async (endpointId: string) => {
    setPingResults((prev) => ({ ...prev, [endpointId]: "Test…" }));
    try {
      const rtt = await api.pingFriend(endpointId);
      setPingResults((prev) => ({ ...prev, [endpointId]: `En ligne (${rtt} ms)` }));
    } catch {
      setPingResults((prev) => ({ ...prev, [endpointId]: "Hors ligne" }));
    }
  };

  return (
    <div className="h-full overflow-y-auto px-6 py-5 space-y-6">
      <div>
        <h1 className="text-[22px] font-semibold tracking-tight text-[#f7f8f8]">
          Carnet d'amis
        </h1>
        <p className="text-[13px] text-[#8a8f98] mt-0.5">
          Partage ton Code Ami pour envoyer des fichiers directement sans copier-coller de tickets.
        </p>
      </div>

      {/* My Identity Card */}
      <section className="rounded-xl bg-[#0f1011] border border-[#23252a] p-4 space-y-3">
        <div className="flex flex-wrap items-center justify-between gap-3">
          <div>
            <div className="inline-flex items-center gap-1.5 text-[13px] font-medium text-[#f7f8f8]">
              <span>Mon identité Cargaison</span>
              <InfoTooltip
                align="left"
                title="À quoi sert ton Code Ami ?"
                content="Ton Code Ami contient ton identifiant public permanent. Donne-le une seule fois à un ami : il pourra ensuite t'envoyer des fichiers directement sans passer par des tickets."
              />
            </div>
            <div className="text-[12px] text-[#8a8f98] mt-0.5 flex items-center gap-2">
              <span>{identity?.display_name ?? "—"}</span>
              <span>·</span>
              <span className="inline-flex items-center gap-1 font-mono-tabular text-[#7a7fad]">
                <ShieldCheck className="w-3.5 h-3.5" />
                {identity?.fingerprint ?? "—"}
              </span>
            </div>
          </div>
          <button
            type="button"
            disabled={!identity}
            onClick={copyMyCode}
            className="inline-flex items-center gap-1.5 rounded-md bg-[#5e6ad2] hover:bg-[#828fff] px-3 py-1.5 text-[12px] font-medium text-white cursor-pointer"
          >
            {copiedCode ? (
              <>
                <Check className="w-3.5 h-3.5" />
                <span>Code Ami copié</span>
              </>
            ) : (
              <>
                <Copy className="w-3.5 h-3.5" />
                <span>Copier mon Code Ami</span>
              </>
            )}
          </button>
        </div>

        <div className="rounded-md bg-[#010102] border border-[#23252a] px-3 py-2 text-[11px] font-mono-tabular text-[#8a8f98] break-all select-text-allowed">
          {identity?.friend_code ?? "Génération du code ami…"}
        </div>
      </section>

      {/* Add Friend */}
      <section className="rounded-xl bg-[#0f1011] border border-[#23252a] p-4">
        <form onSubmit={handleAddFriend} className="space-y-3">
          <div className="text-[13px] font-medium text-[#f7f8f8]">
            Ajouter un ami
          </div>
          <div className="grid grid-cols-1 md:grid-cols-3 gap-2.5">
            <input
              type="text"
              value={friendCode}
              onChange={(e) => setFriendCode(e.target.value)}
              placeholder="Colle le Code Ami CARG-AMI1-..."
              className="md:col-span-2 rounded-md bg-[#141516] border border-[#23252a] px-3 py-2 text-[12px] font-mono-tabular text-[#f7f8f8] placeholder-[#62666d]"
            />
            <input
              type="text"
              value={alias}
              onChange={(e) => setAlias(e.target.value)}
              placeholder="Pseudo / alias (optionnel)"
              className="rounded-md bg-[#141516] border border-[#23252a] px-3 py-2 text-[13px] text-[#f7f8f8] placeholder-[#62666d]"
            />
          </div>
          <div className="flex justify-end">
            <button
              type="submit"
              disabled={!friendCode.trim()}
              className="inline-flex items-center gap-1.5 rounded-md bg-[#18191a] hover:bg-[#191a1b] border border-[#34343a] disabled:opacity-40 px-3.5 py-1.5 text-[13px] font-medium text-[#f7f8f8] cursor-pointer"
            >
              <UserPlus className="w-4 h-4 text-[#828fff]" />
              <span>Ajouter au carnet</span>
            </button>
          </div>
        </form>
      </section>

      {/* Friends List */}
      <section className="space-y-3">
        <div className="text-[13px] font-medium text-[#d0d6e0]">
          Amis enregistrés ({friends.length})
        </div>
        {friends.length === 0 ? (
          <div className="rounded-xl bg-[#0f1011] border border-[#23252a] p-6 text-center text-[13px] text-[#8a8f98]">
            Aucun ami pour le moment. Demande le Code Ami d'un ami et ajoute-le ci-dessus.
          </div>
        ) : (
          <div className="rounded-xl bg-[#0f1011] border border-[#23252a] divide-y divide-[#23252a]">
            {friends.map((f) => {
              const pingText = pingResults[f.endpoint_id];
              return (
                <div
                  key={f.endpoint_id}
                  className="p-4 flex flex-wrap items-center justify-between gap-3 hover:bg-[#141516]/60"
                >
                  <div className="space-y-0.5">
                    <div className="flex items-center gap-2">
                      <span className="text-[14px] font-semibold text-[#f7f8f8]">
                        {f.alias}
                      </span>
                      <span className="text-[11px] font-mono-tabular text-[#7a7fad]">
                        {f.fingerprint}
                      </span>
                      {pingText && (
                        <span
                          className={`text-[11px] px-2 py-0.5 rounded-full font-mono-tabular ${
                            pingText.startsWith("En ligne")
                              ? "bg-[#27a644]/15 text-[#27a644]"
                              : pingText === "Test…"
                                ? "bg-[#18191a] text-[#8a8f98]"
                                : "bg-[#e5484d]/15 text-[#e5484d]"
                          }`}
                        >
                          {pingText}
                        </span>
                      )}
                    </div>
                    <label className="inline-flex items-center gap-2 text-[12px] text-[#8a8f98] cursor-pointer pt-1">
                      <input
                        type="checkbox"
                        checked={f.auto_accept}
                        onChange={() => toggleAutoAccept(f)}
                        className="accent-[#5e6ad2] cursor-pointer"
                      />
                      <span>Accepter automatiquement ses fichiers sans mot de passe</span>
                      <InfoTooltip
                        side="top"
                        title="Acceptation automatique"
                        content="Si activé, les fichiers envoyés par cet ami (sans mot de passe) se téléchargeront immédiatement dans ton dossier par défaut sans te demander de confirmation."
                      />
                    </label>
                  </div>

                  <div className="flex items-center gap-2">
                    <button
                      type="button"
                      onClick={() => handlePing(f.endpoint_id)}
                      className="inline-flex items-center gap-1.5 rounded-md bg-[#18191a] hover:bg-[#191a1b] border border-[#34343a] px-2.5 py-1.5 text-[12px] text-[#d0d6e0] cursor-pointer"
                    >
                      <Wifi className="w-3.5 h-3.5 text-[#828fff]" />
                      <span>Tester</span>
                    </button>
                    <button
                      type="button"
                      onClick={() => onSendToFriend(f.endpoint_id)}
                      className="inline-flex items-center gap-1.5 rounded-md bg-[#5e6ad2] hover:bg-[#828fff] px-3 py-1.5 text-[12px] font-medium text-white cursor-pointer"
                    >
                      <Send className="w-3.5 h-3.5" />
                      <span>Envoyer</span>
                    </button>
                    <button
                      type="button"
                      aria-label={`Supprimer ${f.alias}`}
                      onClick={() => handleRemove(f.endpoint_id)}
                      className="p-1.5 rounded-md text-[#8a8f98] hover:text-[#e5484d] hover:bg-[#18191a] cursor-pointer"
                    >
                      <Trash2 className="w-4 h-4" />
                    </button>
                  </div>
                </div>
              );
            })}
          </div>
        )}
      </section>
    </div>
  );
}

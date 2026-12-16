import { useEffect, useState } from "react";
import { open } from "@tauri-apps/plugin-dialog";
import { BookOpen, Download, FolderOpen, RefreshCw, Save, ShieldCheck } from "lucide-react";
import type { Update } from "@tauri-apps/plugin-updater";
import { api } from "../api";
import { InfoTooltip } from "../components/InfoTooltip";
import type { UpdateProgress } from "../components/UpdateBanner";
import type { AppConfig, IdentityInfo } from "../types";

interface SettingsViewProps {
  config: AppConfig | null;
  identity: IdentityInfo | null;
  appVersion: string;
  availableUpdate: Update | null;
  checkingUpdate: boolean;
  updateProgress: UpdateProgress | null;
  updateStatusMsg: string | null;
  onCheckUpdates: () => void;
  onInstallUpdate: () => void;
  onConfigSaved: (cfg: AppConfig) => void;
  onOpenOnboarding: () => void;
  onNotify: (msg: string, isError?: boolean) => void;
}

export function SettingsView({
  config,
  identity,
  appVersion,
  availableUpdate,
  checkingUpdate,
  updateProgress,
  updateStatusMsg,
  onCheckUpdates,
  onInstallUpdate,
  onConfigSaved,
  onOpenOnboarding,
  onNotify,
}: SettingsViewProps) {
  const [draft, setDraft] = useState<AppConfig | null>(config);
  const [saving, setSaving] = useState(false);

  useEffect(() => {
    setDraft(config);
  }, [config]);

  if (!draft) {
    return (
      <div className="p-6 text-[13px] text-[#8a8f98]">
        Chargement des paramètres…
      </div>
    );
  }

  const pickDir = async () => {
    const dir = await open({
      directory: true,
      multiple: false,
      title: "Choisir le dossier de téléchargement par défaut",
    });
    if (typeof dir === "string") {
      setDraft({ ...draft, download_dir: dir });
    }
  };

  const handleSave = async (e: React.FormEvent) => {
    e.preventDefault();
    setSaving(true);
    try {
      const saved = await api.updateConfig(draft);
      onConfigSaved(saved);
      onNotify("Paramètres enregistrés.");
    } catch (err) {
      onNotify(String(err), true);
    } finally {
      setSaving(false);
    }
  };

  return (
    <div className="h-full overflow-y-auto px-6 py-5 space-y-6">
      <div className="flex flex-wrap items-start justify-between gap-3">
        <div>
          <h1 className="text-[22px] font-semibold tracking-tight text-[#f7f8f8]">
            Paramètres
          </h1>
          <p className="text-[13px] text-[#8a8f98] mt-0.5">
            Survole ou clique sur les icônes d'aide pour comprendre chaque réglage en un coup d'œil.
          </p>
        </div>

        <button
          type="button"
          onClick={onOpenOnboarding}
          className="inline-flex items-center gap-2 rounded-md bg-[#18191a] hover:bg-[#191a1b] border border-[#34343a] px-3 py-1.5 text-[12px] font-medium text-[#d0d6e0] cursor-pointer"
        >
          <BookOpen className="w-3.5 h-3.5 text-[#828fff]" />
          <span>Revoir le guide rapide</span>
        </button>
      </div>

      <form onSubmit={handleSave} className="space-y-4 max-w-2xl">
        <div className="rounded-xl bg-[#0f1011] border border-[#23252a] p-4 space-y-4">
          <div className="space-y-1.5">
            <label className="inline-flex items-center gap-1.5 text-[12px] font-medium text-[#d0d6e0]">
              <span>Pseudo affiché aux pairs</span>
              <InfoTooltip
                align="left"
                title="Pseudo affiché"
                content="C'est simplement le prénom ou surnom que tes amis voient lorsqu'ils reçoivent un fichier de ta part ou quand tu leur partages ton Code Ami. Tu peux le changer à tout moment."
              />
            </label>
            <input
              type="text"
              value={draft.display_name}
              onChange={(e) => setDraft({ ...draft, display_name: e.target.value })}
              className="w-full rounded-md bg-[#141516] border border-[#23252a] px-3 py-2 text-[13px] text-[#f7f8f8]"
            />
          </div>

          <div className="space-y-1.5">
            <label className="inline-flex items-center gap-1.5 text-[12px] font-medium text-[#d0d6e0]">
              <span>Dossier de réception par défaut</span>
              <InfoTooltip
                align="left"
                title="Dossier de téléchargement"
                content="Tous les fichiers et dossiers que tu reçois seront enregistrés ici automatiquement (par défaut dans Téléchargements\Cargaison). Tu peux aussi choisir un autre dossier ponctuellement avant chaque téléchargement."
              />
            </label>
            <div className="flex items-center gap-2">
              <input
                type="text"
                readOnly
                value={draft.download_dir}
                className="flex-1 rounded-md bg-[#141516] border border-[#23252a] px-3 py-2 text-[12px] font-mono-tabular text-[#d0d6e0] truncate"
              />
              <button
                type="button"
                onClick={pickDir}
                className="inline-flex items-center gap-1.5 rounded-md bg-[#18191a] hover:bg-[#191a1b] border border-[#34343a] px-3 py-2 text-[13px] text-[#f7f8f8] cursor-pointer"
              >
                <FolderOpen className="w-4 h-4 text-[#828fff]" />
                <span>Parcourir</span>
              </button>
            </div>
          </div>

          <div className="space-y-2">
            <div className="flex items-center justify-between gap-2">
              <label className="inline-flex items-center gap-1.5 text-[12px] font-medium text-[#d0d6e0]">
                <span>Flux QUIC parallèles (découpage virtuel haute vitesse)</span>
                <InfoTooltip
                  align="left"
                  title="Vitesse & découpage parallèle"
                  content="Imagine des voies d'autoroute : Cargaison découpe les gros fichiers en blocs et les envoie en même temps sur plusieurs flux. 8 flux est idéal par défaut. Baisse à 2–4 sur un Wi-Fi instable, ou monte à 12–16 sur fibre multi-gigabit ou câble réseau."
                />
              </label>
              <span className="text-[13px] font-mono-tabular font-semibold text-[#828fff] shrink-0">
                {draft.parallel_streams} flux
              </span>
            </div>
            <input
              type="range"
              min={1}
              max={16}
              value={draft.parallel_streams}
              onChange={(e) =>
                setDraft({ ...draft, parallel_streams: Number(e.target.value) })
              }
              className="w-full accent-[#5e6ad2] cursor-pointer"
            />
            <p className="text-[11px] text-[#8a8f98]">
              Les gros fichiers sont automatiquement découpés en blocs de 1 à 4 Mio et chiffrés/envoyés en parallèle sur ces {draft.parallel_streams} flux QUIC simultanés sans espace disque supplémentaire.
            </p>
          </div>
        </div>

        <div className="rounded-xl bg-[#0f1011] border border-[#23252a] p-4 space-y-3">
          <div className="flex items-center justify-between gap-3">
            <div className="space-y-0.5">
              <div className="inline-flex items-center gap-1.5 text-[13px] font-medium text-[#f7f8f8]">
                <span>Découverte réseau local (LAN mDNS)</span>
                <InfoTooltip
                  title="Transfert ultra-rapide à la maison"
                  content="Permet à deux PC sur la même box Wi-Fi ou le même câble réseau de se trouver directement sans passer par Internet ni consommer ta bande passante externe. Recommandé activé."
                />
              </div>
              <div className="text-[11px] text-[#8a8f98]">
                Détecte instantanément tes amis sur le même Wi-Fi ou Ethernet (débit LAN maximal).
              </div>
            </div>
            <input
              type="checkbox"
              aria-label="Activer la découverte réseau local (LAN mDNS)"
              checked={draft.enable_mdns}
              onChange={(e) => setDraft({ ...draft, enable_mdns: e.target.checked })}
              className="accent-[#5e6ad2] w-4 h-4 cursor-pointer shrink-0"
            />
          </div>

          <div className="border-t border-[#23252a] pt-3 flex items-center justify-between gap-3">
            <div className="space-y-0.5">
              <div className="inline-flex items-center gap-1.5 text-[13px] font-medium text-[#f7f8f8]">
                <span>Réduire dans la zone de notification à la fermeture</span>
                <InfoTooltip
                  title="Continuer en arrière-plan"
                  content="Si activé, cliquer sur la croix (×) cache la fenêtre près de l'horloge Windows au lieu de couper l'application, pour laisser tes gros transferts se terminer. Pour quitter complètement : clic droit sur l'icône Cargaison près de l'horloge → Quitter."
                />
              </div>
              <div className="text-[11px] text-[#8a8f98]">
                Garde Cargaison actif en arrière-plan pour continuer tes transferts.
              </div>
            </div>
            <input
              type="checkbox"
              aria-label="Réduire dans la zone de notification à la fermeture"
              checked={draft.minimize_to_tray}
              onChange={(e) =>
                setDraft({ ...draft, minimize_to_tray: e.target.checked })
              }
              className="accent-[#5e6ad2] w-4 h-4 cursor-pointer shrink-0"
            />
          </div>

          <div className="border-t border-[#23252a] pt-3 flex items-center justify-between gap-3">
            <div className="space-y-0.5">
              <div className="inline-flex items-center gap-1.5 text-[13px] font-medium text-[#f7f8f8]">
                <span>Vérifier automatiquement les mises à jour</span>
                <InfoTooltip
                  side="top"
                  title="Mises à jour automatiques signées"
                  content="Au lancement, Cargaison interroge les Releases GitHub officielles du projet. Lorsqu'une nouvelle version signée est publiée, tu peux la télécharger et l'installer en 1 clic directement dans l'application, sans repasser par le navigateur."
                />
              </div>
              <div className="text-[11px] text-[#8a8f98]">
                Vérifie au démarrage et écoute les nouvelles Releases GitHub toutes les 5 minutes.
              </div>
            </div>
            <input
              type="checkbox"
              aria-label="Vérifier automatiquement les mises à jour"
              checked={draft.auto_check_updates}
              onChange={(e) =>
                setDraft({ ...draft, auto_check_updates: e.target.checked })
              }
              className="accent-[#5e6ad2] w-4 h-4 cursor-pointer shrink-0"
            />
          </div>

          <div className="border-t border-[#23252a] pt-3 flex items-center justify-between gap-3">
            <div className="space-y-0.5">
              <div className="inline-flex items-center gap-1.5 text-[13px] font-medium text-[#f7f8f8]">
                <span>Installer automatiquement les mises à jour détectées</span>
                <InfoTooltip
                  side="top"
                  title="Installation automatique avec compte à rebours"
                  content="Lorsqu'une nouvelle version est détectée, un pop-up s'affiche avec un compte à rebours de 5 secondes puis installe et redémarre Cargaison automatiquement. Aucun redémarrage n'a lieu tant qu'un transfert est actif."
                />
              </div>
              <div className="text-[11px] text-[#8a8f98]">
                Démarre automatiquement l'installation après 5 s (mis en attente si un transfert est en cours).
              </div>
            </div>
            <input
              type="checkbox"
              aria-label="Installer automatiquement les mises à jour détectées"
              checked={draft.auto_install_updates}
              onChange={(e) =>
                setDraft({ ...draft, auto_install_updates: e.target.checked })
              }
              className="accent-[#5e6ad2] w-4 h-4 cursor-pointer shrink-0"
            />
          </div>

          <div className="border-t border-[#23252a] pt-3 flex items-center justify-between gap-3">
            <div className="space-y-0.5">
              <div className="inline-flex items-center gap-1.5 text-[13px] font-medium text-[#f7f8f8]">
                <span>Vérification BLAKE3 complète sur disque après transfert</span>
                <InfoTooltip
                  side="top"
                  title="Finalisation instantanée vs contrôle disque"
                  content="Par défaut, chaque bloc est déjà authentifié cryptographiquement par XChaCha20-Poly1305 (AEAD) pendant le transfert, pour une finalisation instantanée (< 1 s même sur 200 Gio). Active cette option uniquement si tu veux relire intégralement les fichiers sur disque après le transfert (plus lent sur les gros fichiers)."
                />
              </div>
              <div className="text-[11px] text-[#8a8f98]">
                Désactivé par défaut pour finaliser instantanément (intégrité AEAD XChaCha20-Poly1305 toujours active).
              </div>
            </div>
            <input
              type="checkbox"
              aria-label="Vérification BLAKE3 complète sur disque après transfert"
              checked={draft.verify_blake3_on_disk}
              onChange={(e) =>
                setDraft({ ...draft, verify_blake3_on_disk: e.target.checked })
              }
              className="accent-[#5e6ad2] w-4 h-4 cursor-pointer shrink-0"
            />
          </div>
        </div>

        {/* Auto-Update Status & Action Card */}
        <div className="rounded-xl bg-[#0f1011] border border-[#23252a] p-4 flex flex-wrap items-center justify-between gap-3">
          <div className="space-y-1">
            <div className="inline-flex items-center gap-2 text-[13px] font-medium text-[#f7f8f8]">
              <span>Version de l'application</span>
              <span className="rounded-full bg-[#18191a] border border-[#34343a] px-2 py-0.5 text-[11px] font-mono-tabular text-[#828fff]">
                v{appVersion || "0.2.0"}
              </span>
            </div>
            <div className="text-[12px] text-[#8a8f98]">
              {updateProgress
                ? updateProgress.phase === "installing"
                  ? "Installation et redémarrage en cours…"
                  : "Téléchargement de la mise à jour en cours…"
                : availableUpdate
                  ? `Nouvelle version v${availableUpdate.version} prête à installer.`
                  : updateStatusMsg ?? "Vérification automatique via GitHub Releases."}
            </div>
          </div>

          <div className="flex items-center gap-2">
            {availableUpdate ? (
              <button
                type="button"
                disabled={Boolean(updateProgress)}
                onClick={onInstallUpdate}
                className="inline-flex items-center gap-1.5 rounded-md bg-[#27a644] hover:bg-[#2eb84d] disabled:opacity-50 px-3 py-1.5 text-[12px] font-medium text-white cursor-pointer"
              >
                <Download className="w-3.5 h-3.5" />
                <span>Installer v{availableUpdate.version}</span>
              </button>
            ) : (
              <button
                type="button"
                disabled={checkingUpdate}
                onClick={onCheckUpdates}
                className="inline-flex items-center gap-1.5 rounded-md bg-[#18191a] hover:bg-[#191a1b] border border-[#34343a] disabled:opacity-50 px-3 py-1.5 text-[12px] font-medium text-[#f7f8f8] cursor-pointer"
              >
                <RefreshCw
                  className={`w-3.5 h-3.5 text-[#828fff] ${checkingUpdate ? "animate-spin" : ""}`}
                />
                <span>
                  {checkingUpdate ? "Recherche…" : "Vérifier les mises à jour"}
                </span>
              </button>
            )}
          </div>
        </div>

        {identity && (
          <div className="rounded-xl bg-[#0f1011] border border-[#23252a] p-4 space-y-1.5">
            <div className="flex items-center gap-1.5 text-[12px] font-medium text-[#7a7fad]">
              <ShieldCheck className="w-4 h-4" />
              <span>Clé publique Ed25519 locale</span>
              <InfoTooltip
                side="top"
                align="left"
                title="Carte d'identité cryptographique"
                content="C'est l'identifiant unique et public de ce PC. Il sert à chiffrer les échanges et vérifier que tu parles bien au bon ami (comme un numéro de téléphone vérifié). Ta clé privée ne quitte jamais ton ordinateur."
              />
            </div>
            <div className="text-[12px] font-mono-tabular text-[#d0d6e0]">
              Empreinte : {identity.fingerprint}
            </div>
            <div className="text-[11px] font-mono-tabular text-[#62666d] break-all select-text-allowed">
              {identity.endpoint_id}
            </div>
          </div>
        )}

        <div className="flex justify-end">
          <button
            type="submit"
            disabled={saving}
            className="inline-flex items-center gap-2 rounded-md bg-[#5e6ad2] hover:bg-[#828fff] px-4 py-2 text-[13px] font-medium text-white cursor-pointer"
          >
            <Save className="w-4 h-4" />
            <span>{saving ? "Enregistrement…" : "Enregistrer"}</span>
          </button>
        </div>
      </form>
    </div>
  );
}

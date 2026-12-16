import { useEffect, useState } from "react";
import { open } from "@tauri-apps/plugin-dialog";
import {
  ArrowDownToLine,
  ChevronLeft,
  ChevronRight,
  FolderOpen,
  ShieldCheck,
  SlidersHorizontal,
  Ticket,
  UploadCloud,
  Users,
  X,
  Zap,
} from "lucide-react";
import { api } from "../api";
import type { AppConfig } from "../types";

export const ONBOARDING_STORAGE_KEY = "cargaison_onboarding_done_v1";

interface OnboardingModalProps {
  config: AppConfig | null;
  onConfigSaved: (cfg: AppConfig) => void;
  onClose: () => void;
  onNotify: (msg: string, isError?: boolean) => void;
}

export function OnboardingModal({
  config,
  onConfigSaved,
  onClose,
  onNotify,
}: OnboardingModalProps) {
  const [step, setStep] = useState(0);
  const [displayName, setDisplayName] = useState(config?.display_name ?? "");
  const [downloadDir, setDownloadDir] = useState(config?.download_dir ?? "");
  const [saving, setSaving] = useState(false);

  useEffect(() => {
    if (config) {
      setDisplayName((prev) => prev || config.display_name);
      setDownloadDir((prev) => prev || config.download_dir);
    }
  }, [config]);

  const markDoneAndClose = () => {
    localStorage.setItem(ONBOARDING_STORAGE_KEY, "1");
    onClose();
  };

  useEffect(() => {
    const onKeyDown = (e: KeyboardEvent) => {
      if (e.key === "Escape") {
        markDoneAndClose();
      }
    };
    window.addEventListener("keydown", onKeyDown);
    return () => window.removeEventListener("keydown", onKeyDown);
  }, []);

  const pickDownloadDir = async () => {
    const chosen = await open({
      directory: true,
      multiple: false,
      title: "Choisir le dossier de réception par défaut",
    });
    if (typeof chosen === "string") {
      setDownloadDir(chosen);
    }
  };

  const handleFinish = async () => {
    if (config) {
      const nextName = displayName.trim() || config.display_name;
      const nextDir = downloadDir.trim() || config.download_dir;
      if (nextName !== config.display_name || nextDir !== config.download_dir) {
        setSaving(true);
        try {
          const saved = await api.updateConfig({
            ...config,
            display_name: nextName,
            download_dir: nextDir,
          });
          onConfigSaved(saved);
        } catch (err) {
          onNotify(String(err), true);
        } finally {
          setSaving(false);
        }
      }
    }
    markDoneAndClose();
  };

  const totalSteps = 4;

  return (
    <div
      role="dialog"
      aria-modal="true"
      aria-labelledby="onboarding-title"
      className="fixed inset-0 z-50 flex items-center justify-center bg-black/75 backdrop-blur-xs p-4"
    >
      <div className="w-full max-w-lg rounded-xl bg-[#0f1011] border border-[#34343a] shadow-2xl overflow-hidden">
        {/* Top bar */}
        <div className="px-5 py-3.5 border-b border-[#23252a] bg-[#141516] flex items-center justify-between">
          <div className="flex items-center gap-2">
            <span className="text-[12px] font-medium text-[#d0d6e0]">
              Guide rapide
            </span>
            <span className="text-[11px] font-mono-tabular text-[#8a8f98] bg-[#18191a] border border-[#23252a] rounded-full px-2 py-0.5">
              {step + 1} / {totalSteps}
            </span>
          </div>
          <button
            type="button"
            onClick={markDoneAndClose}
            aria-label="Fermer le guide"
            className="inline-flex items-center gap-1 rounded-md px-2 py-1 text-[12px] text-[#8a8f98] hover:text-[#f7f8f8] hover:bg-[#18191a] cursor-pointer"
          >
            <span>Passer</span>
            <X className="w-3.5 h-3.5" />
          </button>
        </div>

        {/* Step progress bars */}
        <div className="grid grid-cols-4 gap-1 px-5 pt-4">
          {Array.from({ length: totalSteps }).map((_, i) => (
            <button
              key={i}
              type="button"
              aria-label={`Aller à l'étape ${i + 1}`}
              onClick={() => setStep(i)}
              className={`h-1 rounded-full cursor-pointer ${
                i <= step ? "bg-[#5e6ad2]" : "bg-[#23252a] hover:bg-[#34343a]"
              }`}
            />
          ))}
        </div>

        {/* Step Content */}
        <div className="p-5 space-y-4">
          {step === 0 && (
            <div className="space-y-4">
              <div className="flex items-center gap-3">
                <img
                  src="/icon.png"
                  alt="Cargaison"
                  className="w-10 h-10 rounded-lg shrink-0"
                />
                <div>
                  <h2
                    id="onboarding-title"
                    className="text-[18px] font-semibold text-[#f7f8f8]"
                  >
                    Bienvenue dans Cargaison
                  </h2>
                  <p className="text-[12px] text-[#8a8f98]">
                    Tes fichiers partent directement de ton PC vers celui de ton ami.
                  </p>
                </div>
              </div>

              <div className="space-y-2.5 text-[13px] text-[#d0d6e0]">
                <div className="rounded-lg bg-[#141516] border border-[#23252a] p-3 flex items-start gap-2.5">
                  <Zap className="w-4 h-4 text-[#828fff] shrink-0 mt-0.5" />
                  <div>
                    <div className="font-medium text-[#f7f8f8]">
                      Zéro limite de taille, zéro limite de vitesse
                    </div>
                    <div className="text-[12px] text-[#8a8f98] mt-0.5">
                      Aucun serveur intermédiaire ne bride ou ne stocke tes fichiers : un film de 50 Go ou un dossier complet passe à la vitesse maximale de vos connexions.
                    </div>
                  </div>
                </div>

                <div className="rounded-lg bg-[#141516] border border-[#23252a] p-3 flex items-start gap-2.5">
                  <ShieldCheck className="w-4 h-4 text-[#27a644] shrink-0 mt-0.5" />
                  <div>
                    <div className="font-medium text-[#f7f8f8]">
                      Chiffrement automatique de bout en bout
                    </div>
                    <div className="text-[12px] text-[#8a8f98] mt-0.5">
                      Tout est chiffré entre vos deux ordinateurs et vérifié octet par octet (BLAKE3). Personne d'autre ne peut lire ce que tu envoies.
                    </div>
                  </div>
                </div>
              </div>
            </div>
          )}

          {step === 1 && (
            <div className="space-y-4">
              <div className="flex items-center gap-3">
                <div className="w-10 h-10 rounded-lg bg-[#5e6ad2]/15 border border-[#5e6ad2]/40 flex items-center justify-center shrink-0">
                  <UploadCloud className="w-5 h-5 text-[#828fff]" />
                </div>
                <div>
                  <h2
                    id="onboarding-title"
                    className="text-[18px] font-semibold text-[#f7f8f8]"
                  >
                    Envoyer en 2 clics (Ticket jetable)
                  </h2>
                  <p className="text-[12px] text-[#8a8f98]">
                    La façon la plus simple d'envoyer un fichier ou tout un dossier.
                  </p>
                </div>
              </div>

              <ol className="space-y-2.5 text-[13px] text-[#d0d6e0]">
                <li className="rounded-lg bg-[#141516] border border-[#23252a] p-3 flex items-start gap-3">
                  <span className="w-5 h-5 rounded-full bg-[#18191a] border border-[#34343a] text-[11px] font-mono-tabular flex items-center justify-center shrink-0 text-[#f7f8f8]">
                    1
                  </span>
                  <div>
                    <div className="font-medium text-[#f7f8f8]">
                      Glisse tes fichiers ou dossiers dans « Envoyer »
                    </div>
                    <div className="text-[12px] text-[#8a8f98] mt-0.5">
                      Tu peux aussi cliquer sur « Ajouter des fichiers » ou « Ajouter un dossier ».
                    </div>
                  </div>
                </li>
                <li className="rounded-lg bg-[#141516] border border-[#23252a] p-3 flex items-start gap-3">
                  <span className="w-5 h-5 rounded-full bg-[#18191a] border border-[#34343a] text-[11px] font-mono-tabular flex items-center justify-center shrink-0 text-[#f7f8f8]">
                    2
                  </span>
                  <div>
                    <div className="font-medium text-[#f7f8f8] flex items-center gap-1.5">
                      <Ticket className="w-3.5 h-3.5 text-[#828fff]" />
                      <span>Génère et copie le ticket CARG1-…</span>
                    </div>
                    <div className="text-[12px] text-[#8a8f98] mt-0.5">
                      Envoie ce code sur Discord, WhatsApp ou SMS, puis garde Cargaison ouvert pendant que ton ami télécharge.
                    </div>
                  </div>
                </li>
              </ol>
            </div>
          )}

          {step === 2 && (
            <div className="space-y-4">
              <div className="flex items-center gap-3">
                <div className="w-10 h-10 rounded-lg bg-[#27a644]/15 border border-[#27a644]/40 flex items-center justify-center shrink-0">
                  <ArrowDownToLine className="w-5 h-5 text-[#27a644]" />
                </div>
                <div>
                  <h2
                    id="onboarding-title"
                    className="text-[18px] font-semibold text-[#f7f8f8]"
                  >
                    Recevoir & Carnet d'amis
                  </h2>
                  <p className="text-[12px] text-[#8a8f98]">
                    Télécharge avec un ticket ou envoie directement à tes amis.
                  </p>
                </div>
              </div>

              <div className="space-y-2.5 text-[13px] text-[#d0d6e0]">
                <div className="rounded-lg bg-[#141516] border border-[#23252a] p-3 flex items-start gap-2.5">
                  <ArrowDownToLine className="w-4 h-4 text-[#27a644] shrink-0 mt-0.5" />
                  <div>
                    <div className="font-medium text-[#f7f8f8]">
                      Avec un ticket
                    </div>
                    <div className="text-[12px] text-[#8a8f98] mt-0.5">
                      Ouvre l'onglet « Recevoir », clique sur « Coller », vérifie le contenu et clique sur « Télécharger en P2P ». Si le transfert est coupé, tu peux le mettre en pause et reprendre là où il s'est arrêté.
                    </div>
                  </div>
                </div>

                <div className="rounded-lg bg-[#141516] border border-[#23252a] p-3 flex items-start gap-2.5">
                  <Users className="w-4 h-4 text-[#828fff] shrink-0 mt-0.5" />
                  <div>
                    <div className="font-medium text-[#f7f8f8]">
                      Avec tes amis réguliers (sans copier de ticket)
                    </div>
                    <div className="text-[12px] text-[#8a8f98] mt-0.5">
                      Dans « Amis », un seul échange de <span className="font-mono-tabular text-[#d0d6e0]">Code Ami</span> suffit : ton ami reçoit automatiquement une demande qu'il accepte en 1 clic. Ensuite, vous pouvez vous envoyer des fichiers directement.
                    </div>
                  </div>
                </div>
              </div>
            </div>
          )}

          {step === 3 && (
            <div className="space-y-4">
              <div className="flex items-center gap-3">
                <div className="w-10 h-10 rounded-lg bg-[#5e6ad2]/15 border border-[#5e6ad2]/40 flex items-center justify-center shrink-0">
                  <SlidersHorizontal className="w-5 h-5 text-[#828fff]" />
                </div>
                <div>
                  <h2
                    id="onboarding-title"
                    className="text-[18px] font-semibold text-[#f7f8f8]"
                  >
                    Réglage rapide & Pare-feu Windows
                  </h2>
                  <p className="text-[12px] text-[#8a8f98]">
                    Vérifie ton pseudo et l'endroit où tes fichiers seront enregistrés.
                  </p>
                </div>
              </div>

              <div className="space-y-3">
                <div className="space-y-1">
                  <label className="text-[12px] font-medium text-[#d0d6e0]">
                    Ton pseudo (visible par tes amis)
                  </label>
                  <input
                    type="text"
                    value={displayName}
                    onChange={(e) => setDisplayName(e.target.value)}
                    placeholder="Ex. Julien"
                    className="w-full rounded-md bg-[#141516] border border-[#23252a] px-3 py-2 text-[13px] text-[#f7f8f8]"
                  />
                </div>

                <div className="space-y-1">
                  <label className="text-[12px] font-medium text-[#d0d6e0]">
                    Dossier de réception par défaut
                  </label>
                  <div className="flex items-center gap-2">
                    <input
                      type="text"
                      readOnly
                      value={downloadDir}
                      className="flex-1 rounded-md bg-[#141516] border border-[#23252a] px-3 py-2 text-[12px] font-mono-tabular text-[#d0d6e0] truncate"
                    />
                    <button
                      type="button"
                      onClick={pickDownloadDir}
                      className="inline-flex items-center gap-1.5 rounded-md bg-[#18191a] hover:bg-[#191a1b] border border-[#34343a] px-3 py-2 text-[12px] text-[#f7f8f8] cursor-pointer shrink-0"
                    >
                      <FolderOpen className="w-3.5 h-3.5 text-[#828fff]" />
                      <span>Changer</span>
                    </button>
                  </div>
                </div>

                <div className="rounded-lg bg-[#141516] border border-[#23252a] p-3 text-[12px] text-[#8a8f98]">
                  <span className="font-medium text-[#d0d6e0]">Astuce Windows :</span>{" "}
                  si le Pare-feu Windows te demande d'autoriser Cargaison au premier transfert, clique sur « Autoriser l'accès » pour obtenir le débit direct maximal. Survoler les icônes <span className="text-[#f7f8f8]">?</span> explique chaque réglage.
                </div>
              </div>
            </div>
          )}
        </div>

        {/* Footer navigation */}
        <div className="px-5 py-3.5 border-t border-[#23252a] bg-[#141516] flex items-center justify-between">
          <button
            type="button"
            disabled={step === 0}
            onClick={() => setStep((s) => Math.max(0, s - 1))}
            className="inline-flex items-center gap-1 rounded-md bg-[#18191a] hover:bg-[#191a1b] border border-[#34343a] disabled:opacity-35 px-3 py-1.5 text-[12px] font-medium text-[#d0d6e0] cursor-pointer disabled:cursor-not-allowed"
          >
            <ChevronLeft className="w-3.5 h-3.5" />
            <span>Précédent</span>
          </button>

          {step < totalSteps - 1 ? (
            <button
              type="button"
              onClick={() => setStep((s) => Math.min(totalSteps - 1, s + 1))}
              className="inline-flex items-center gap-1 rounded-md bg-[#5e6ad2] hover:bg-[#828fff] px-3.5 py-1.5 text-[12px] font-medium text-white cursor-pointer"
            >
              <span>Suivant</span>
              <ChevronRight className="w-3.5 h-3.5" />
            </button>
          ) : (
            <button
              type="button"
              disabled={saving}
              onClick={handleFinish}
              className="inline-flex items-center gap-1.5 rounded-md bg-[#27a644] hover:bg-[#2eb84d] px-4 py-1.5 text-[12px] font-medium text-white cursor-pointer"
            >
              <span>{saving ? "Enregistrement…" : "Commencer"}</span>
            </button>
          )}
        </div>
      </div>
    </div>
  );
}

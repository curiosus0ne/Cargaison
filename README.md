<p align="center">
  <img src="assets/icon.png" width="112" alt="Logo Cargaison" />
</p>

<h1 align="center">Cargaison</h1>

<p align="center">
  <strong>Transfert de fichiers et dossiers pair à pair chiffré de bout en bout, sans aucune limite de taille ni de vitesse.</strong>
</p>

<p align="center">
  <strong>Français</strong> · <a href="README.en.md">English</a>
</p>

<p align="center">
  <img src="https://img.shields.io/badge/Rust-1.99+-orange?style=flat-square&logo=rust" alt="Rust" />
  <img src="https://img.shields.io/badge/Tauri-v2-24C8D8?style=flat-square&logo=tauri" alt="Tauri v2" />
  <img src="https://img.shields.io/badge/P2P-Iroh%20QUIC-5E6AD2?style=flat-square" alt="Iroh QUIC" />
  <img src="https://img.shields.io/badge/Platform-Windows%20x64-0078D4?style=flat-square&logo=windows" alt="Windows x64" />
  <img src="https://img.shields.io/badge/Crypto-TLS%201.3%20%2B%20XChaCha20-27A644?style=flat-square" alt="Chiffré E2E" />
  <img src="https://img.shields.io/badge/License-MIT-8A8F98?style=flat-square" alt="Licence MIT" />
</p>

---

**Cargaison** est une application native Windows écrite en **Rust** permettant d'envoyer des fichiers de toute taille (plusieurs dizaines ou centaines de Go) et des dossiers complets directement entre amis, à la vitesse maximale de vos connexions — sans serveur cloud qui stocke ou bride vos données.

## Fonctionnalités principales

- **Zéro limite de taille & zéro limite de vitesse :** Lecture et écriture en streaming par blocs virtuels adaptatifs (`1 Mio` / `2 Mio` / `4 Mio`), zéro copie temporaire sur disque et consommation RAM bornée.
- **Multi-flux QUIC parallèles :** Découpage virtuel automatique sur **1 à 16 flux QUIC simultanés** (8 par défaut) avec chiffrement/déchiffrement multi-cœurs pour saturer la fibre ou le LAN multi-gigabit.
- **Partage complet de dossiers :** Glisser-déposer natif Windows de fichiers et/ou dossiers complets, conservation exacte de l'arborescence (y compris les sous-dossiers vides) et protection anti path-traversal Windows.
- **Connexion P2P intelligente (`iroh` 1.7) :** Traversée NAT automatique (UDP hole punching), découverte instantanée sur réseau local (LAN mDNS) et relais chiffré E2E transparent en dernier recours.
- **Double chiffrement de bout en bout :**
  - Transport **QUIC + TLS 1.3** avec authentification mutuelle par clés **Ed25519**.
  - Chiffrement applicatif par bloc **XChaCha20-Poly1305** + mot de passe optionnel **Argon2id** + vérification d'intégrité **BLAKE3**.
- **Pause & reprise exacte :** Sauvegarde sur disque dans `.cargaison.part` avec bitmap `.cargaison.resume` pour reprendre au bloc près après une coupure.
- **Tickets jetables & Carnet d'amis :** Partage rapide via ticket `CARG1-...`, ou ajout permanent via `Code Ami` (`CARG-AMI1-...`) avec test en ligne, notifications Windows et acceptation automatique optionnelle.
- **Prise en main immédiate :** Guide rapide interactif en 4 étapes au premier lancement et infobulles d'aide en français sur chaque réglage.
- **Mises à jour automatiques signées :** Vérification automatique au démarrage (ou manuellement dans *Paramètres*) depuis les Releases GitHub, avec vérification cryptographique de signature et installation en 1 clic sans repasser par le navigateur.

---

## Téléchargement & Installation (Windows)

Deux formats sont disponibles sur la page [**Releases**](https://github.com/curiosus0ne/Cargaison/releases/latest) :

### Option 1 — Installeur Windows *(Recommandé)*
- Télécharge **`Cargaison_<version>_x64-setup.exe`**.
- **Installation automatique des dépendances :** le runtime C++ est lié statiquement dans le binaire et **Microsoft Edge WebView2 Runtime** est embarqué via bootstrapper et installé automatiquement et silencieusement s'il est absent de ton PC.
- Installation en français ou en anglais dans l'espace utilisateur (sans droits administrateur obligatoires), raccourcis Bureau / Menu Démarrer et mises à jour automatiques intégrées.

### Option 2 — Version Portable *(Sans installation)*
- Télécharge **`Cargaison_<version>_x64-portable.zip`**, extrais l'archive sur ton PC ou une clé USB, puis lance **`cargaison.exe`**.
- Grâce au fichier marqueur **`portable.txt`** inclus, Cargaison n'écrit rien dans `%APPDATA%` ni dans le registre Windows : clés, carnet d'amis, paramètres et historique sont stockés dans le dossier local `./data/` et les téléchargements par défaut dans `./downloads/`.
- *(Prérequis : WebView2 Runtime, déjà présent nativement sur Windows 11 et la grande majorité des PC Windows 10.)*

> **Première exécution sous Windows :**
> - **SmartScreen :** l'exécutable n'étant pas signé par un certificat commercial, clique sur *Informations complémentaires* → *Exécuter quand même*.
> - **Pare-feu Windows :** autorise `cargaison.exe` lorsque Windows le demande afin de profiter des transferts directs P2P pleine vitesse.

---

## Guide rapide d'utilisation

### Envoyer via un ticket jetable
1. Ouvre l'onglet **Envoyer** et glisse-dépose tes fichiers ou dossiers.
2. *(Optionnel)* Active un **mot de passe additionnel**.
3. Clique sur **Générer le ticket P2P**, copie le code `CARG1-...` et envoie-le à ton ami (Discord, WhatsApp, SMS…).
4. Garde Cargaison ouvert pendant le transfert (tu peux fermer la fenêtre si l'option de réduction dans la zone de notification est activée).

### Envoyer directement à un ami
1. Dans **Amis**, copie ton **Code Ami** (`CARG-AMI1-...`) et échangez-le une seule fois.
2. Sélectionne ton ami dans **Envoyer** → **Envoyer à un ami** : il reçoit directement une notification Windows pour accepter et choisir le dossier de destination.

### Recevoir et reprendre un transfert
- Colle le ticket `CARG1-...` dans **Recevoir**, vérifie le nom et la taille affichés, puis clique sur **Télécharger en P2P**.
- Tu peux mettre un téléchargement en **Pause** et le **Reprendre** plus tard sans retélécharger les blocs déjà reçus.

---

## Architecture

```mermaid
flowchart LR
    UI["Frontend React + Tailwind (WebView2 / Linear Dark-Tech)"] <--> IPC["Tauri v2 IPC + Events"]
    IPC <--> CORE["crates/cargaison-core (100 % Rust)"]
    CORE --> CRYPTO["XChaCha20-Poly1305 + Argon2id + BLAKE3"]
    CORE --> IO["Streaming .part / .resume (I/O positionnel)"]
    CORE --> IROH["Iroh 1.7 QUIC (Hole Punching + mDNS + Relais E2E)"]
    IROH <== "TLS 1.3 Ed25519" ==> PEER["Pair Cargaison"]
```

| Couche | Technologies |
| --- | --- |
| **Moteur P2P & Réseau** | `rust`, `iroh` 1.7 (QUIC), `iroh-mdns-address-lookup`, `tokio` |
| **Cryptographie & Intégrité** | `chacha20poly1305` (XChaCha20-Poly1305), `argon2` (Argon2id), `blake3`, `zeroize` |
| **Application Desktop** | `tauri` v2, `tauri-plugin-updater`, Tray Windows, Notifications natives |
| **Interface Utilisateur** | `react` 19, `typescript`, `tailwindcss` v4, `lucide-react` |
| **Distribution Windows** | Installeur **NSIS** (avec bootstrapper WebView2) + Archive **Portable ZIP** |

---

## Sécurité & Cryptographie

- **Authentification des pairs :** Chaque installation génère une identité persistante Ed25519 (`%APPDATA%\Cargaison\identity.key`, ou `./data/identity.key` en mode portable). L'empreinte lisible (`XXXX-XXXX-XXXX-XXXX`) permet de vérifier l'identité d'un ami.
- **Confidentialité absolue :** Même lorsqu'un double NAT symétrique impose un passage par un relais Iroh, tout le trafic reste chiffré de bout en bout (TLS 1.3 + XChaCha20-Poly1305 avec nonce unique BLAKE3 et AAD lié au chunk).
- **Protection disque Windows :** Tous les chemins relatifs reçus sont filtrés contre le path traversal (`..`, chemins absolus, noms réservés `CON`, `NUL`, `PRN`, `COM1`…`LPT9`).

---

## Développement & Build (Windows)

### Prérequis
- **Rust** (`rustup` / `cargo` >= 1.85) + **Visual Studio Build Tools 2022** (C++ Desktop)
- **Node.js** >= 20 & **npm**
- **NSIS** (`makensis.exe` dans `C:\Program Files (x86)\NSIS`) pour générer l'installeur `.exe`

### Commandes

```powershell
# Installer les dépendances frontend
npm install

# Lancer les tests unitaires et les tests P2P E2E réels (2 nœuds Iroh)
cargo test --workspace

# Vérifier Clippy & TypeScript
cargo clippy --workspace --all-targets -- -D warnings
npm exec tsc -- --noEmit

# Lancer l'application en développement
npm run tauri dev

# Compiler la release et générer installer\Cargaison_<version>_x64-setup.exe + .sig + latest.json + portable.zip
.\build-installer.ps1

# Publier une nouvelle version complète (synchronise les versions, teste, compile, signe, tagge et crée la Release GitHub)
.\release.ps1 -Version "0.3.1" -Notes "Description des nouveautés"
```

## Licence

Distribué sous licence [MIT](LICENSE).

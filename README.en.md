<p align="center">
  <img src="assets/icon.png" width="112" alt="Cargaison Logo" />
</p>

<h1 align="center">Cargaison</h1>

<p align="center">
  <strong>End-to-end encrypted peer-to-peer file & folder transfer app for Windows — no file size or speed limits.</strong>
</p>

<p align="center">
  <a href="README.md">Français</a> · <strong>English</strong>
</p>

<p align="center">
  <img src="https://img.shields.io/badge/Rust-1.99+-orange?style=flat-square&logo=rust" alt="Rust" />
  <img src="https://img.shields.io/badge/Tauri-v2-24C8D8?style=flat-square&logo=tauri" alt="Tauri v2" />
  <img src="https://img.shields.io/badge/P2P-Iroh%20QUIC-5E6AD2?style=flat-square" alt="Iroh QUIC" />
  <img src="https://img.shields.io/badge/Platform-Windows%20x64-0078D4?style=flat-square&logo=windows" alt="Windows x64" />
  <img src="https://img.shields.io/badge/Crypto-TLS%201.3%20%2B%20XChaCha20-27A644?style=flat-square" alt="E2E Encrypted" />
  <img src="https://img.shields.io/badge/License-MIT-8A8F98?style=flat-square" alt="MIT License" />
</p>

---

**Cargaison** is a native Windows desktop application built in **Rust** for sending files of any size (tens or hundreds of GB) and complete directory trees directly between friends at full line speed — with zero cloud servers storing or throttling your data.

## Key Features

- **Zero size & speed limits:** Adaptive virtual chunk streaming (`1 MiB` / `2 MiB` / `4 MiB`) with zero temporary disk copies and bounded memory usage.
- **Parallel multi-stream QUIC:** Automatically splits transfers across **1 to 16 concurrent QUIC streams** (8 by default) with multi-core encryption/decryption to saturate gigabit fiber or local networks.
- **Full folder tree sharing:** Native Windows drag-and-drop for files and/or nested folders, preserving exact directory hierarchy (including empty directories) with strict Windows path-traversal protection.
- **Smart P2P connectivity (`iroh` 1.7):** Automatic NAT traversal (UDP hole punching), instant LAN discovery (mDNS), and end-to-end encrypted relay fallback for strict symmetric NATs.
- **Double E2E encryption & integrity:**
  - Transport **QUIC + TLS 1.3** with mutual **Ed25519** peer authentication.
  - Per-chunk **XChaCha20-Poly1305** AEAD encryption + optional **Argon2id** transfer password + full-file **BLAKE3** verification before atomic rename.
- **Reliable pause & resume:** Writes directly into `.cargaison.part` alongside a compact `.cargaison.resume` bitmap to resume from the exact missing chunks after any pause or network drop.
- **Disposable tickets & Friends book:** Share one-time `CARG1-...` tickets or add friends once via `Friend Code` (`CARG-AMI1-...`) for 1-click direct sending, online ping, Windows notifications, and optional auto-accept.
- **Beginner-friendly UX:** Built-in 4-step interactive onboarding guide and tooltips explaining every setting.
- **Signed automatic updates:** Automatically checks GitHub Releases on startup (or manually in *Settings*), verifies cryptographic signatures, and installs updates in 1 click inside the app.

---

## Download & Installation (Windows)

Two distribution formats are available on the [**Releases**](https://github.com/curiosus0ne/Cargaison/releases/latest) page:

### Option 1 — Windows Installer *(Recommended)*
- Download **`Cargaison_<version>_x64-setup.exe`**.
- **Automatic dependency installation:** the C++ CRT is statically linked into the binary, and **Microsoft Edge WebView2 Runtime** is embedded via bootstrapper and automatically installed silently if missing on the machine.
- Installs cleanly per-user (no administrator privileges required), supports English & French, creates Start Menu / Desktop shortcuts, and enables built-in auto-updates.

### Option 2 — Portable Edition *(No installation)*
- Download **`Cargaison_<version>_x64-portable.zip`**, extract it anywhere (PC or USB drive), and run **`cargaison.exe`**.
- Because **`portable.txt`** is included next to the executable, Cargaison leaves no trace in `%APPDATA%` or the Windows registry: keys, friends, settings, and transfer history live in `./data/`, and default downloads go to `./downloads/`.
- *(Requirement: WebView2 Runtime, preinstalled on Windows 11 and most Windows 10 systems.)*

> **First launch on Windows:**
> - **Windows SmartScreen:** since the binary is not signed with a commercial Authenticode certificate, click *More info* → *Run anyway*.
> - **Windows Firewall:** allow `cargaison.exe` when prompted so direct P2P UDP connections run at full speed.

---

## Quick Start

### Send with a disposable ticket
1. Open the **Send** (*Envoyer*) tab and drag & drop files or folders.
2. *(Optional)* Enable an extra **transfer password**.
3. Click **Generate P2P Ticket**, copy the `CARG1-...` code, and send it to your friend (Discord, WhatsApp, SMS…).
4. Keep Cargaison open while your friend downloads (closing the window minimizes to the Windows system tray if enabled).

### Send directly to a friend
1. In **Friends** (*Amis*), share your **Friend Code** (`CARG-AMI1-...`) once.
2. Select your friend in **Send** → **Send to a friend**: they receive a native Windows notification to accept and choose a destination folder.

### Receive & resume
- Paste a `CARG1-...` ticket in **Receive** (*Recevoir*), inspect the previewed file count and size, and start the P2P download.
- Pause and resume at any time without re-downloading already verified chunks.

---

## Architecture

```mermaid
flowchart LR
    UI["React + Tailwind UI (WebView2 / Linear Dark-Tech)"] <--> IPC["Tauri v2 IPC + Events"]
    IPC <--> CORE["crates/cargaison-core (100% Rust)"]
    CORE --> CRYPTO["XChaCha20-Poly1305 + Argon2id + BLAKE3"]
    CORE --> IO["Streaming .part / .resume (Positional I/O)"]
    CORE --> IROH["Iroh 1.7 QUIC (Hole Punching + mDNS + E2E Relay)"]
    IROH <== "TLS 1.3 Ed25519" ==> PEER["Cargaison Peer"]
```

| Layer | Technologies |
| --- | --- |
| **P2P Engine & Networking** | `rust`, `iroh` 1.7 (QUIC), `iroh-mdns-address-lookup`, `tokio` |
| **Crypto & Integrity** | `chacha20poly1305` (XChaCha20-Poly1305), `argon2` (Argon2id), `blake3`, `zeroize` |
| **Desktop Shell** | `tauri` v2, `tauri-plugin-updater`, Windows System Tray, Native Notifications |
| **Frontend UI** | `react` 19, `typescript`, `tailwindcss` v4, `lucide-react` |
| **Windows Packaging** | **NSIS** Installer (embedded WebView2 bootstrapper) + **Portable ZIP** |

---

## Security & Cryptography

- **Peer identity:** Each installation generates a persistent Ed25519 keypair (`%APPDATA%\Cargaison\identity.key`, or `./data/identity.key` in portable mode) with a human-verifiable fingerprint (`XXXX-XXXX-XXXX-XXXX`).
- **End-to-end confidentiality:** Even when symmetric NATs require an Iroh relay, payloads remain end-to-end encrypted (TLS 1.3 + XChaCha20-Poly1305 with BLAKE3-derived nonces and chunk-bound AAD).
- **Windows path safety:** Received relative paths are sanitized against traversal (`..`, absolute paths, Windows reserved device names `CON`, `NUL`, `PRN`, `COM1`…`LPT9`).

---

## Development & Building on Windows

### Prerequisites
- **Rust** (`rustup` / `cargo` >= 1.85) + **Visual Studio Build Tools 2022** (Desktop C++)
- **Node.js** >= 20 & **npm**
- **NSIS** (`makensis.exe` at `C:\Program Files (x86)\NSIS`)

### Commands

```powershell
# Install frontend dependencies
npm install

# Run unit tests + real 2-node Iroh P2P E2E integration tests
cargo test --workspace

# Run Clippy & TypeScript checks
cargo clippy --workspace --all-targets -- -D warnings
npm exec tsc -- --noEmit

# Run in development mode
npm run tauri dev

# Build signed NSIS installer + latest.json + portable ZIP into installer\
.\build-installer.ps1

# Bump version across all manifests, test, build, sign, tag, and publish a GitHub Release
.\release.ps1 -Version "0.3.1" -Notes "Release notes here"
```

## License

Distributed under the [MIT](LICENSE) License.

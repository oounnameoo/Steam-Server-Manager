# Steam Server Manager (SSM)

Self-hosted control panel for **Steam & Docker game servers**, built with **Rust (Axum + SQLite)** and **React / Vite / Tailwind**. Each game server runs in its own isolated Docker container so you can host **Project Zomboid, ARK: Survival Evolved, Palworld, Valheim, any Custom Steam AppID, or any Custom Docker game image** side-by-side across Linux, macOS, and Windows (`linux/amd64` & `linux/arm64`).

## Features
- **Game Templates & Steam AppID Auto-Lookup:** Built-in templates for Project Zomboid (`380870`), ARK: Survival Evolved (`376030`), Palworld (`2394010`), Valheim (`896660`), plus **Custom Steam AppID** lookup (auto-resolves curated defaults, SteamCMD metadata, artwork, and ports) and **Custom Docker Image**.
- **Docker-per-Game Isolation:** Talks directly to `/var/run/docker.sock` with automatic mount strategy detection (named volume subpaths or host bind mounts across Linux, macOS, and Windows).
- **Steam Workshop & Mod Management:** Search/resolve Steam Workshop items, upload `.zip` mod archives, auto-detect Project Zomboid Build 42 `mod.info` IDs and dependency ordering, and sync `Mods=` / `WorkshopItems=` cleanly into server configs.
- **Structured Server Configuration:** Easy tabbed config editor for `.ini` and **Project Zomboid `SandboxVars.lua`** (including zombie population, respawn, loot, safehouses, and gameplay rules) with human-readable parameter titles, instant unified search, and solid sticky toolbars.
- **Persistent Player Roster & RCON:** Tracks online & offline players in SSM's SQLite database (`server_players`), syncing from live Source RCON and Project Zomboid save/account databases (`pzserver.db` & `players.db`) with SteamIDs, character names, coordinates, roles, alive/dead status, last-seen timestamps, inline admin notes, and moderation controls (`Kick`, `Ban`, `Unban`, `Admin`, `Demote`, `Broadcast`, `Save World`).
- **Live Server Metrics & Colorized Console:** Historical CPU, memory, network rate, disk usage, and player charts (`15m` to `7d`) plus ANSI/log-level colorized real-time console streaming and interactive RCON.
- **Custom Server Logos, File Manager & Backups:** Automatic Steam header art or custom logo uploads, file browser/editor with streaming download progress, and compressed `.tar.gz` backups with restore.
- **Security & MCM Account Linking:** Argon2id passwords, CSRF protection, native HTTPS on port `8443` with automatic same-port HTTP→HTTPS redirects, email-first sign-in with method selector, RFC 6238 TOTP 2FA with QR code enrollment, optional passwordless 2FA sign-in, and optional two-way account sync + single sign-on with **Minecraft Server Manager (MCM)** via `compose.link.yml`.

## Quick Start

```bash
git clone https://github.com/oounnameoo/Steam-Server-Manager.git
cd Steam-Server-Manager
docker compose up -d --build
```

Then open **`https://<your-host>:8443`** (plain HTTP on `:8443` automatically redirects to HTTPS) to create the administrator account.

### Optional Overrides
- **Proxmox / Linux LXC hosts** (accurate LXC container RAM reporting):
  ```bash
  docker compose -f docker-compose.yml -f compose.lxc.yml up -d --build
  ```
- **Link accounts & SSO with Minecraft Server Manager (MCM)** on the same host:
  ```bash
  docker volume create panel-link
  docker compose -f docker-compose.yml -f compose.link.yml up -d --build
  ```
  Run the matching `compose.link.yml` override in `Minecraft-Server-Manager` as well.

### Multi-Architecture OCI Images (`linux/amd64` + `linux/arm64`)
GitHub Actions (`.github/workflows/docker-image.yml`) builds and publishes multi-arch images to `ghcr.io/oounnameoo/steam-server-manager` on pushes to `main` and `v*` release tags.

Local multi-arch Docker build:
```bash
make docker-buildx IMAGE_TAG=ghcr.io/oounnameoo/steam-server-manager:latest
```

## Environment Variables
See [.env.example](.env.example) for a ready-to-copy template.

| Variable | Default | Description |
| --- | --- | --- |
| `SSM_PANEL_PORT` | `8443` | Host port exposed for the web panel (avoids `8080` so SSM runs alongside MCM). |
| `SSM_HTTP_ONLY` | `false` | Serve plain HTTP instead of native HTTPS (e.g. behind a reverse proxy). |
| `SSM_TLS_REDIRECT` | `true` | Redirect plain HTTP to HTTPS on port `8443` (`301`/`308`). |
| `SSM_TLS_CERT` / `SSM_TLS_KEY` | *(auto)* | Optional PEM certificate and key paths (auto-generates a 365-day cert if unset). |
| `SSM_TLS_SANS` | *(empty)* | Extra comma-separated SAN hostnames/IPs for the auto-generated cert. |
| `SSM_HOST_DATA_DIR` | *(auto)* | Optional explicit host path override for bind mounts (auto-detected by default). |
| `SSM_STEAMCMD_IMAGE` | `cm2network/steamcmd:latest` | Docker image used for SteamCMD install/update jobs. |
| `SSM_LINK_DIR` | *(empty)* | Shared volume path (`/var/lib/panel-link`) to sync accounts & SSO with MCM. |
| `SSM_LINK_PEER_NAME` | `Minecraft Server Manager` | Display label shown on the cross-panel switcher button. |
| `SSM_LINK_PEER_URL` | *(auto)* | Optional explicit peer panel URL (defaults to same host on `SSM_LINK_PEER_PORT`). |
| `SSM_LINK_PEER_PORT` | `8080` | Port used when deriving the peer panel URL automatically. |
| `SSM_LINK_SECRET` | *(auto)* | Optional shared HMAC secret (auto-generated inside `SSM_LINK_DIR` when unset). |

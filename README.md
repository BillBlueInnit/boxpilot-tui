# BoxPilot TUI

**English** · [简体中文](README.zh-CN.md) · [Русский](README.ru.md) · [How to use](docs/usage.md)

A standalone, zero-dependency terminal proxy manager for **Linux and BSD** headless servers, routers, containers and SSH environments. Written in Rust with [Ratatui](https://ratatui.rs), it reuses [BoxPilot](https://github.com/BillBlueInnit/boxpilot)'s `boxpilot-core` engine and built-in subscription converter to drive the official [sing-box](https://sing-box.sagernet.org) core.

`boxpilot-tui` keeps **only `sing-box` running in the background** — opening the TUI attaches to the live core via PID and Clash API without dropping open connections, and pressing `q` exits the TUI with zero resident UI memory overhead while your proxy keeps running across SSH logouts.

## Quick start

No external `install.sh` script is required — `boxpilot-tui` ships as a **single standalone binary** dynamically linked against standard `glibc` (`glibc 2.17+` baseline — runs out of the box on CentOS 7+, Alibaba Cloud Linux, Rocky/Alma, Debian 10+, Ubuntu 18.04+, Fedora and Arch, with `rustls` and zero GUI or OpenSSL library dependencies) and FreeBSD:

1. Download the archive for your system from [Releases](https://github.com/BillBlueInnit/boxpilot-tui/releases):
   - **Linux x86_64** (`glibc`): `boxpilot-tui-<version>-linux-x64.tar.gz`
   - **Linux ARM64** (`glibc`): `boxpilot-tui-<version>-linux-arm64.tar.gz`
   - **FreeBSD x86_64**: `boxpilot-tui-<version>-freebsd-x64.tar.gz`

2. Unpack and run it directly:

   ```sh
   tar -xzf boxpilot-tui-*-linux-x64.tar.gz
   ./boxpilot-tui
   ```

3. On first launch, the **built-in Setup Wizard** guides you through:
   - Selecting your language (**English**, **简体中文**, **繁體中文**, **Русский**)
   - Optionally installing `boxpilot-tui` into `/usr/local/bin` (or `~/.local/bin`) with the short **`bp`** alias
   - Detecting a pre-installed `sing-box` or downloading the latest official release (with optional GitHub mirror prefix)
   - Picking an upper-layer routing preset (**Server & DevOps**, **Daily**, or **Pure / Custom Only**) paired with a unified **Fallback Policy** (default: **Bypass Mainland China**)
   - Choosing your transparent proxy mode (defaults to **Linux `TProxy`** on Linux — SSH-safe via `ct direction reply` + cloud-metadata bypass, or **`TUN`**, or **Ports + Smart Shell/Docker env**) and boot autostart (`systemd` / `OpenRC` / BSD `rc.d`)
   - Importing your first subscription URL or share link

From then on, type `bp` (or `boxpilot-tui`) anywhere to open the console. See [docs/usage.md](docs/usage.md) for the full guide.

Or build from source:

```sh
cargo build --release -p boxpilot-tui
./target/release/boxpilot-tui
```

## Features & differences from desktop BoxPilot

`boxpilot-tui` preserves `boxpilot-core`'s proxy engine and subscription converter while stripping desktop GUI chrome (window backdrops, fonts, GPU settings, system tray, waveform dashboard charts, GNOME/KDE desktop proxy) in favor of headless server workflows:

- **Compact console & detached background lifecycle**: compact 3-line status header + numbered `[1]`–`[9]` action menu, backed by smooth Ratatui interactive lists. `sing-box` runs in its own detached session (`setsid`), surviving TUI exits and SSH disconnects.
- **Built-in subscription converter**: v2ray / Shadowrocket links (plain or base64), Clash / Clash.Meta YAML and sing-box JSON — supporting VLESS (REALITY, Vision), VMess, Trojan, Shadowsocks (incl. 2022 & plugins), Hysteria 2 (port hopping), Hysteria, TUIC, AnyTLS, WireGuard, SOCKS, HTTP(S) and SSH. Includes regex include/exclude filters, traffic quota & expiry display, and share link export.
- **Nodes, Auto strategies & bandwidth-conscious testing**: Rule / Global / Direct modes, per-subscription selector groups, Auto strategies (*Quickest*, *Steady*, *List Order*, *Bandwidth*) with region filtering, batch URL / real HTTPS latency tests, and **manual single-node speed tests** so server bandwidth is never wasted accidentally.
- **Server-first routing presets & `$EDITOR` integration**:
  - **Server & DevOps (Recommended)**: routes blocked or rate-limited server dependencies — Docker Hub, `ghcr.io`, `quay.io`, `gcr.io`, `k8s.io`, `nvcr.io`, GitHub, GitLab, HuggingFace, OpenAI / Claude / Gemini APIs, Crates.io / Rustup, Go proxy, PyPI, npm, Nix cache, Telegram Bot API, and overseas sites — through the proxy while keeping domestic and unmatched server traffic direct.
  - **Recommended Daily** and **Minimal Bypass CN** presets.
  - External `.srs`, `.json`, Clash YAML and ACL4SSR `.list` rule-set imports, plus pressing `e` to edit `CustomRule.list` directly in `$EDITOR` (`vim`, `nvim`, `nano`, `vi`) with automatic hot reload on save.
- **Headless proxy intake (no desktop required)**:
  - **Smart Shell Proxy (`proxy.sh`)**: optional one-click `.bashrc` / `.zshrc` / `.profile` injection providing `proxy_on` / `proxy_off` helpers — **auto-activates in new shells only while `sing-box` is alive**, so stopping the proxy never breaks `curl`, `git`, `apt`, or `pkg`.
  - **Docker Daemon Proxy**: one-click management of `/etc/systemd/system/docker.service.d/boxpilot-proxy.conf` + daemon reload so `docker pull` works cleanly even without TUN (ideal for restricted VMs/containers).
  - **Global TUN Mode**: `CAP_NET_ADMIN` (`setcap`) or `setuid` root privilege grant on Linux and `sudo` / `doas` `setuid` on BSD, with an inline password prompt inside the TUI.
  - **SSH Clipboard (OSC 52)**: copies `export http_proxy=…` snippets, node share links, and log lines straight to your local computer's clipboard over SSH (including inside `tmux` and `screen`).
- **Native boot autostart & CLI subcommands**:
  - Supports **Linux `systemd`**, **Linux `OpenRC`** (Alpine / Gentoo), **FreeBSD `rc.d`**, and **OpenBSD `rc.d`**.
  - Non-interactive CLI commands for scripts and `cron`: `start`, `stop`, `restart`, `status`, `mode <rule|global|direct>`, `update`, `env [--unset]`, `reset [--all]`, and `wizard`.

## Platforms & paths

| | Linux | FreeBSD / OpenBSD |
| --- | --- | --- |
| Binary | Dynamic `glibc` ELF (`x86_64`, `aarch64`; `glibc 2.17+`, `rustls`, no `libssl`/GUI deps) | Native `x86_64` ELF (or `cargo build --release`) |
| Boot service | `systemd` (`/etc/systemd/system/boxpilot-tui.service`) or `OpenRC` (`/etc/init.d/boxpilot-tui`) | `/usr/local/etc/rc.d/boxpilot_tui` (FreeBSD) or `/etc/rc.d/boxpilot_tui` (OpenBSD) |
| TUN permission | `setcap cap_net_admin,cap_net_raw,cap_net_bind_service+eip` (falls back to `setuid` root) | Root or `setuid` root (`chown 0:0 && chmod u+s`) via `sudo` / `doas` |
| Shell & Docker | `proxy.sh` + `docker.service.d/boxpilot-proxy.conf` | `proxy.sh` |
| Data directory | `$XDG_CONFIG_HOME/boxpilot-tui` (`~/.config/boxpilot-tui`), `./data` portable, or `--data-dir` | `$XDG_CONFIG_HOME/boxpilot-tui` (`~/.config/boxpilot-tui`), `./data` portable, or `--data-dir` |

## Repository layout & syncing `boxpilot-core`

| Path | Purpose |
| --- | --- |
| `crates/core` | Self-contained `boxpilot-core` (converter, config builder, rule-set engine, Clash API client, GeoIP, speed probes, detached `CoreHost` & BSD support). |
| `crates/tui` | Standalone TUI + CLI binary (`wizard`, Ratatui control console, detached `sing-box` supervisor, Shell/Docker/init helpers, OSC 52 clipboard, 4-language `i18n`). |
| `scripts/sync-core.sh` | 3-way `git merge-file` sync with a sibling `../boxpilot/crates/core` checkout; paired with `scripts/pre-push.hook` to ensure `crates/core` stays synchronized when pushing. |

Generated configurations target sing-box 1.12+ (1.14 recommended). Run the test suite with:

```sh
cargo test --workspace
cargo run -p boxpilot-tui -- --smoke-test
```

## License

MIT — see [LICENSE](LICENSE).

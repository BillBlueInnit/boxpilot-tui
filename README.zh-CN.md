# BoxPilot TUI

[English](README.md) · **简体中文** · [Русский](README.ru.md) · [使用说明](docs/usage.zh-CN.md)

面向 **Linux 与 BSD 无桌面环境**（云服务器、VPS、软路由、容器与纯 SSH 终端）的独立终端代理管理工具，基于 Rust 与 [Ratatui](https://ratatui.rs) 构建，完整复用 [BoxPilot](https://github.com/BillBlueInnit/boxpilot) 的 `boxpilot-core` 引擎与内置订阅转换器来驱动官方 [sing-box](https://sing-box.sagernet.org) 内核。

平时**仅有 `sing-box` 内核在后台独立常驻**（零额外 TUI 守护进程内存开销）；输入 `bp`（或 `boxpilot-tui`）打开面板时通过 PID 与 Clash API 自动无损接管运行状态，按 `q` / `0` 退出界面或断开 SSH 后代理继续静默运行。

## 快速开始

无需任何 `install.sh` 外部安装脚本——`boxpilot-tui` 本身就是一个**纯独立单文件二进制程序**（Linux 下动态链接系统标准 `glibc`，符号基线兼容至 **`glibc 2.17+`**，采用 `rustls` 无任何 OpenSSL 或桌面动态库依赖，直接兼容阿里云 Linux、CentOS 7/8、Rocky/Alma、Debian 10+、Ubuntu 18.04+、Arch 等主流服务器发行版）：

1. 从 [Releases](https://github.com/BillBlueInnit/boxpilot-tui/releases) 下载对应架构压缩包：
   - **Linux x86_64**（原生 `glibc`）：`boxpilot-tui-<版本>-linux-x64.tar.gz`
   - **Linux ARM64**（原生 `glibc`）：`boxpilot-tui-<版本>-linux-arm64.tar.gz`
   - **FreeBSD x86_64**：`boxpilot-tui-<版本>-freebsd-x64.tar.gz`

2. 解压后直接运行：

   ```sh
   tar -xzf boxpilot-tui-*-linux-x64.tar.gz
   ./boxpilot-tui
   ```

3. **首次运行会自动启动内置初始化向导**，一步步引导完成：
   - 选择界面语言（**简体中文** / **English** / **繁體中文** / **Русский**，默认跟随系统 locale）
   - 可选将自身安装到 `/usr/local/bin`（或免 root 的 `~/.local/bin`）并创建短命令别名 **`bp`**
   - 自动检测系统已安装的 `sing-box`，或配置 GitHub 镜像前缀并直接在线下载最新官方内核
   - 选择分流预设（**服务器 / 开发预设**、**日常全能预设** 或 **纯净模式**）与统一的 **兜底分流策略**（默认推荐 **绕过中国大陆兜底**，与上层预设自由共存）
   - 选择透明代理模式（Linux 默认推荐 **`TProxy` 内核透明代理**，自动保护 SSH 回包并绕过云内网元数据；亦可选 **`TUN` 虚拟网卡** 或 **仅本地端口 + 智能终端/Docker 变量**）与开机自启服务
   - 当场粘贴导入首个订阅链接或单节点分享链接

此后在任意目录直接输入 `bp`（或 `boxpilot-tui`）即可打开主控台。完整分步指南见 [docs/usage.zh-CN.md](docs/usage.zh-CN.md)。

也可以从源码自行编译：

```sh
cargo build --release -p boxpilot-tui
./target/release/boxpilot-tui
```

## 核心功能与相比桌面版 BoxPilot 的取舍

`boxpilot-tui` 针对服务器与无桌面终端移除了桌面版的所有 GUI 视觉/桌面冗余（窗口材质与透明度、内置字体、GPU 偏好、UI 缩放、系统托盘、流量折线图仪表盘、大连接监控表及 GNOME/KDE 桌面代理设置），并重点强化了服务器运维体验：

- **数字快捷主控台与无损后台常驻**：顶部 3 行精炼状态栏 + `[1]`–`[9]` 数字快捷主菜单，子页面配合方向键/Vim 键丝滑操作。`sing-box` 通过独立会话（`setsid`）常驻后台，打开面板自动同步，退出界面不断连。
- **内置全协议订阅转换**：原生解析 v2ray / Shadowrocket 分享链接（明文或 base64）、Clash / Clash.Meta YAML 与 sing-box JSON，支持 VLESS（REALITY、Vision）、VMess、Trojan、Shadowsocks（含 2022 与插件）、Hysteria 2（端口跳跃）、Hysteria、TUIC、AnyTLS、WireGuard、SOCKS、HTTP(S) 与 SSH；支持包含/排除正则过滤、流量配额与到期时间读取，以及节点分享链接导出。
- **节点选优与省流量测速**：支持规则 / 全局 / 直连模式实时切换、多订阅分组、4 种自动选择策略（响应最快 / 稳定优先 / 列表顺序 / 带宽优先 + 地区限定）、并发 URL 延迟与真实 HTTPS 握手延迟测试；**下载带宽测速改为手动对单节点按需触发**，避免在 VPS 上误耗大额月流量。
- **专为国内服务器定制的分流规则与 `$EDITOR` 编辑**：
  - **服务器 / 开发预设（默认推荐）**：精准覆盖国内服务器常见阻断或无稳定镜像源的服务——Docker Hub、`ghcr.io`、`quay.io`、`gcr.io`、`k8s.io`、`nvcr.io`、GitHub 全域名、GitLab、HuggingFace、OpenAI / Claude / Gemini 等 AI 接口、Crates.io / Rustup、Go Proxy、PyPI、npm、Nix 缓存、Telegram Bot API 及海外站点走代理，而国内源与其余未匹配业务流量保持直连，绝不干扰服务器自身国内业务与 SSH 回国连接。
  - 同时保留 **日常推荐预设** 与 **基础绕过大陆预设**。
  - 支持链接或本地文件导入 `.srs`、`.json`、Clash YAML 与 ACL4SSR `.list` 规则集；按 `e` 直接挂起界面调用系统 `$EDITOR`（`vim` / `nvim` / `nano` / `vi`）编辑 `CustomRule.list`，保存退出后自动恢复界面并热重载内核。
- **无桌面代理接入三件套**：
  - **智能 Shell 终端代理（`proxy.sh`）**：一键向 `.bashrc` / `.zshrc` / `.profile` 注入 `proxy_on` / `proxy_off` 快捷函数，且**新终端仅在检测到后台 `sing-box` 进程存活时才自动导出 `http_proxy` / `all_proxy`**——彻底杜绝停掉代理后 `curl`、`git`、`apt`、`pkg` 全部报 Connection refused 的痛点。
  - **一键配置 Docker 守护进程代理**：无需开启全局 TUN（适合无 `/dev/net/tun` 权限的容器或云主机），一键写入/清理 `/etc/systemd/system/docker.service.d/boxpilot-proxy.conf` 并重载 Docker，轻松解决 `docker pull` 拉取镜像超时。
  - **全局 TUN 模式与内置提权**：Linux 自动通过 `sudo` 授予内核 `CAP_NET_ADMIN`（无 `setcap` 时回退 `setuid`），BSD 支持 `sudo` / `doas` `setuid` 赋权，可在 TUI 弹窗内直接输入密码。
  - **跨 SSH 剪贴板复制（OSC 52）**：隔着 SSH（包括在 `tmux` / `screen` 内）一键将 `export` 命令、节点分享链接或报错日志直接复制到你本地电脑的剪贴板。
- **原生开机自启与非交互 CLI 子命令**：
  - 自动识别并配置 **Linux `systemd`**、**Linux `OpenRC`**（Alpine / Gentoo）、**FreeBSD `rc.d`** 与 **OpenBSD `rc.d`** 开机自启服务。
  - 提供完整子命令便于脚本调用与 `cron` 定时任务：`start`、`stop`、`restart`、`status`、`mode <rule|global|direct>`、`update`、`env [--unset]`、`reset [--all]`、`wizard`。

## 平台支持与数据目录

| | Linux | FreeBSD / OpenBSD |
| --- | --- | --- |
| 二进制分发 | 原生 `glibc` 单文件（`x86_64`、`aarch64`，兼容 `glibc 2.17+`，无 `libssl`/GUI 依赖） | 原生 `x86_64` 二进制（或源码 `cargo build --release`） |
| 开机自启服务 | `systemd`（`/etc/systemd/system/boxpilot-tui.service`）或 `OpenRC`（`/etc/init.d/boxpilot-tui`） | `/usr/local/etc/rc.d/boxpilot_tui`（FreeBSD）或 `/etc/rc.d/boxpilot_tui`（OpenBSD） |
| TUN 权限授予 | `setcap cap_net_admin,cap_net_raw,cap_net_bind_service+eip`（或 `setuid` root） | Root 运行或通过 `sudo` / `doas` 设为 `setuid` root（`chown 0:0 && chmod u+s`） |
| 终端与容器代理 | `proxy.sh` 智能脚本 + `docker.service.d/boxpilot-proxy.conf` | `proxy.sh` 智能脚本 |
| 默认数据目录 | `$XDG_CONFIG_HOME/boxpilot-tui`（`~/.config/boxpilot-tui`），支持旁置 `./data` 便携模式或 `--data-dir` | `$XDG_CONFIG_HOME/boxpilot-tui`（`~/.config/boxpilot-tui`），支持旁置 `./data` 便携模式或 `--data-dir` |

## 仓库结构与 `boxpilot-core` 同步

| 路径 | 说明 |
| --- | --- |
| `crates/core` | 自包含的 `boxpilot-core` 核心库（订阅转换、配置生成、规则集转换、Clash API、GeoIP、测速探针，以及后台独立宿主与 BSD 适配）。 |
| `crates/tui` | 独立终端前端与 CLI 程序（初始化向导、数字快捷主控台、后台 `sing-box` 进程托管、Shell/Docker/开机服务集成、OSC 52 剪贴板与四语国际化）。 |
| `scripts/sync-core.sh` | 与同级 `../boxpilot/crates/core` 仓库进行三方合并同步的脚本，配合 `scripts/pre-push.hook` 钩子确保推送 GitHub 时 `crates/core` 始终保持同步提交。 |

生成的配置面向 sing-box 1.12+（推荐 1.14）。运行完整单元测试与无头界面冒烟检查：

```sh
cargo test --workspace
cargo run -p boxpilot-tui -- --smoke-test
```

## 许可证

MIT，详见 [LICENSE](LICENSE)。

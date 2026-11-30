# BoxPilot TUI 使用说明

[English](usage.md) · **简体中文** · [Русский](usage.ru.md) · [返回 README](../README.zh-CN.md)

本说明介绍如何在无桌面 Linux 或 BSD 服务器、软路由、容器与 SSH 终端中从零配置 `boxpilot-tui`，轻松解决服务器 `git`、`curl`、`docker pull`、包管理器及外网 API 的代理访问。

## 1. 首次运行与初始化向导

`boxpilot-tui` 是纯独立单文件程序，无需任何外部 `install.sh` 脚本。将二进制上传或下载到服务器后直接赋予执行权限并运行：

```sh
chmod +x boxpilot-tui
./boxpilot-tui
```

当检测到配置目录（默认 `~/.config/boxpilot-tui`）尚未初始化时，会自动进入 **5 步初始化向导**：

1. **选择语言** —— 支持跟随系统、**简体中文**、**English**、**繁體中文**、**Русский**，上下键移动即时预览。
2. **安装到系统路径与创建 `bp` 别名** —— 可一键安装到 `/usr/local/bin`（全系统可用，非 root 时自动弹出 `sudo` 密码框）或 `~/.local/bin`（免 root），并自动创建短命令软链接 **`bp`**。之后在任何目录输入 `bp` 即可打开主控台。
3. **准备 `sing-box` 内核** —— 若系统已通过 `apt` / `pacman` / `pkg` / `pkg_add` 安装了 `sing-box`，会自动识别；若未安装，可先填写 **GitHub 下载镜像前缀**（国内机器如 `https://ghfast.top/`），随后在向导内直接在线下载安装官方内核。
4. **分流预设与代理接入** —— 默认选中 **「服务器 / 开发预设」**，并按空格勾选是否开启智能终端环境变量、Docker 守护进程代理、全局 TUN 或开机自启服务（`systemd` / `OpenRC` / BSD `rc.d`）。
5. **导入首个订阅或节点** —— 直接粘贴机场订阅 URL 或单节点分享链接（`vless://`、`ss://`、`hy2://` 等），回车后自动拉取节点并后台启动 `sing-box`（也可留空回车跳过，进入主控台后再添加）。

随时可通过 `bp wizard` 或 **「[8] 端口、DNS 与高级设置 → 重新运行初始化向导」** 再次调出向导。

## 2. 后台常驻机制

无桌面环境下没有系统托盘，`boxpilot-tui` 将 `sing-box` 放入独立会话（`setsid`）常驻后台，PID 保存在 `~/.config/boxpilot-tui/run/sing-box.pid`：

- 在主菜单按 **`q` 或 `0`**：**仅退出 TUI 界面**，`sing-box` 继续在后台运行，直接关闭 SSH 窗口也不会断连，且 `boxpilot-tui` 自身不占任何后台内存。
- 在主菜单按 **`Q`（`Shift+Q`）**，或选 **`[1] 停止代理服务`**，或执行 `bp stop`：才会停止后台 `sing-box` 进程。
- 下次输入 `bp` 打开界面时，会自动通过 PID 与本地 Clash API 无损连接正在运行的 `sing-box`，不会中断已有连接。

## 3. 主控台与节点/订阅操作

打开主控台后可直接按数字键 `1`–`9`（或 `↑`/`↓`/`j`/`k` + `Enter`，也支持鼠标滚轮）进入对应模块：

- **`[1]` 启动 / 停止代理服务**（按 `r` 热重载重启内核）
- **`[2]` 切换路由分流模式** —— 在 **规则分流 / 全局代理 / 全部直连** 之间即时切换
- **`[3]` 节点选择与延迟测速**
  - `Tab` 或 `←` / `→`：在 `Proxy`（总开关）、`Auto`（自动选优）及各订阅分组之间切换
  - `Enter`：切换到当前高亮节点
  - `t`：并发测试当前分组全部节点的 URL 延迟；`T`：测量经节点的真实 HTTPS 握手延迟
  - `s`：**仅对当前选中的单个节点测下载带宽**（专门针对按流量计费的 VPS 设计，防止误按全量测速跑光流量；测速中再按 `s` 可随时取消）
  - `a`：切换自动组选优策略（**响应最快** / **稳定优先** / **列表顺序** / **带宽优先**）；`g`：限定自动组地区（如仅限 `HK` 或 `JP`）
  - `/`：按名称、协议或国家代码搜索过滤节点；`y`：通过 OSC 52 复制当前节点分享链接
- **`[4]` 订阅与本地节点管理**
  - `a`：添加远程订阅链接（自动识别 v2ray base64、Clash / Clash.Meta YAML、sing-box JSON）
  - `n`：粘贴单条或多条节点分享链接归入 **本地节点**（按 `l` 可进入本地节点明细列表逐条复制或删除）
  - `u` 更新当前订阅，`U` 更新全部订阅；`f` / `x` 设置包含/排除正则过滤（离线即时生效）；`i` 修改自动更新间隔

## 4. 服务器分流规则与 `$EDITOR` 编辑（`[5]`）

规则严格按从上到下顺序匹配：**自定义规则 (`CustomRule.list`) → 外部导入规则集 → 大陆绕过/广告拦截 → 默认兜底**。

- **三套实用预设（按 `1` / `2` / `3` 一键切换）**：
  - **`[1]` 服务器 / 开发预设（推荐）**：专为国内服务器打造——将 Docker Hub、`ghcr.io`、`quay.io`、`gcr.io`、`k8s.io`、`nvcr.io`、GitHub 全家桶、GitLab、HuggingFace、OpenAI / Claude / Gemini 等 AI API、Rust (`crates.io` / `rustup`)、Go、PyPI、npm、Nix 缓存、Telegram 及 `geosite-geolocation-!cn` 路由至代理；同时开启大陆直连并将**其余未匹配流量设为直连**（`final_direct = true`），保证服务器原有国内业务与 SSH 连接稳如磐石。
  - **`[2]` 日常推荐预设**：桌面版经典预设（AI / YouTube / Telegram / GitHub + 广告拦截 + 绕过大陆，其余走代理）。
  - **`[3]` 基础绕过大陆预设**：仅 `geosite-cn` 与 `geoip-cn` 直连，其余全部走代理。
- **调用 `$EDITOR` 编辑自定义规则（按 `e`）**：自动挂起 TUI 界面并调用系统 `$VISUAL` / `$EDITOR`（未设置时依次尝试 `vim`、`nvim`、`nano`、`vi`）打开 `CustomRule.list`，每行一条 `类型,匹配值,去向`（如 `DOMAIN-SUFFIX,huggingface.co,proxy` 或 `IP-CIDR,10.0.0.0/8,direct`），保存退出编辑器后自动恢复界面并触发内核热重载；也可按 `n` 直接在弹窗内快速追加单条规则。
- **导入外部规则集（按 `a`）**：支持从 URL 或本地路径导入 sing-box `.srs` / `.json`、Clash `payload:` YAML 或 ACL4SSR `.list`，按 `t` 切换去向（`proxy` / `direct` / `reject`）。

## 5. 无桌面环境接入代理的三种方式（`[6]`）

进入 **`[6]` 终端环境、Docker 与 TUN 接入**，可按服务器权限与需求自由组合：

1. **智能终端代理（`proxy.sh`）** —— 最轻量，无需 root 或网卡权限：
   - 开启后自动生成 `~/.config/boxpilot-tui/proxy.sh` 并幂等写入 `~/.bashrc`、`~/.zshrc`、`~/.profile`。
   - **停内核绝不断网**：新打开 SSH 终端时会先检查后台 `sing-box` PID 是否存活，**仅在内核正在运行时才自动导出 `http_proxy` / `https_proxy` / `all_proxy`**；一旦停止代理，新终端自动保持直连，绝不会导致 `curl`、`git`、`apt` 报错失联。
   - 在任意已打开的终端中，也可随时输入 `proxy_on`、`proxy_off`、`proxy_status` 手动开关，或执行 `eval "$(bp env)"`。
   - 在 TUI 中按 `c` 键可通过 **OSC 52** 协议隔着 SSH（支持 `tmux` / `screen` 穿透）直接把 `export` 命令复制到你本地电脑的剪贴板。
2. **Docker 守护进程代理** —— 不开 TUN 也能顺畅 `docker pull`：
   - 在部分未开放 `/dev/net/tun` 的云主机或容器环境中，终端里的 `http_proxy` 对后台 `dockerd` 无效。开启此项会自动写入 `/etc/systemd/system/docker.service.d/boxpilot-proxy.conf` 并执行 `daemon-reload` 与重启 Docker，一键打通镜像拉取。
3. **全局 TUN 透明代理** —— 接管全机所有进程的 TCP / UDP 流量：
   - 开启后，Linux 下自动通过 `sudo` 为 `sing-box` 二进制赋予 `cap_net_admin,cap_net_raw,cap_net_bind_service+eip` 权限（无 `setcap` 时自动回退 `setuid` root）；FreeBSD / OpenBSD 下支持通过 `sudo` 或 `doas` 设置 `setuid` root。更新 `sing-box` 内核后重新点一次赋权即可。

## 6. CLI 命令行与定时自动更新

除交互界面外，所有常用操作均可通过命令行直接调用：

```sh
bp start                 # 后台启动 sing-box
bp stop                  # 停止后台 sing-box
bp restart               # 校验配置并重启 sing-box
bp status                # 查看运行状态、PID、当前节点、端口及 TUN/Shell/Docker/自启状态
bp mode rule             # 实时切换分流模式：rule | global | direct
bp update                # 更新全部已启用的订阅与外部规则集（适合写入 cron）
eval "$(bp env)"         # 在当前终端立即生效代理环境变量
eval "$(bp env --unset)" # 清除当前终端的代理环境变量
bp reset                 # 停止内核并清理所有配置文件（加 --all 连同下载的内核一并删除；也可用 --reset）
```

由于关闭 TUI 界面后不驻留额外守护进程，如需后台定期自动更新订阅，只需加一行 `crontab -e`：

```cron
15 */6 * * * /usr/local/bin/boxpilot-tui update >/dev/null 2>&1
```

## 7. 数据目录与常见问题

- **数据隔离**：默认存放在 `$XDG_CONFIG_HOME/boxpilot-tui`（即 `~/.config/boxpilot-tui`），与桌面版 `~/.config/BoxPilot` 完全独立互不干扰；在二进制同级目录创建 `data` 文件夹即为便携模式，也可通过 `--data-dir <路径>` 或 `BOXPILOT_TUI_DATA_DIR` 指定。
- **启动失败排错**：进入 **`[9]` 查看运行日志** 查看 `sing-box` 具体报错（按 `y` 可直接复制报错行）。
- **彻底重置**：进入 **`[8]` 端口、DNS 与高级设置 → 重置全部配置与数据**。

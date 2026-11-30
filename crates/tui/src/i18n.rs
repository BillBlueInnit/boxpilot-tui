//! 4-language internationalization (`English`, `简体中文`, `繁體中文`, `Русский`),
//! aligned with desktop BoxPilot's locale resolution and `Msg` formatting.

use std::collections::HashMap;
use std::sync::LazyLock;
use std::sync::atomic::{AtomicUsize, Ordering};

use boxpilot_core::Msg;
use boxpilot_core::model::Language;

static CURRENT: AtomicUsize = AtomicUsize::new(0);

pub fn set_language(pref: Language) -> Language {
    let lang = match pref {
        Language::System => Language::from_locale(&boxpilot_core::sys::ui_locale()),
        l => l,
    };
    let idx = match lang {
        Language::SimplifiedChinese => 1,
        Language::TraditionalChinese => 2,
        Language::Russian => 3,
        _ => 0,
    };
    CURRENT.store(idx, Ordering::Relaxed);
    lang
}

pub fn tr(key: &'static str) -> &'static str {
    match INDEX.get(key) {
        Some(v) => {
            let s = v[CURRENT.load(Ordering::Relaxed)];
            if s.is_empty() { v[0] } else { s }
        }
        None => key,
    }
}

pub fn tr_dyn(key: &str) -> String {
    INDEX
        .get(key)
        .map(|v| {
            let s = v[CURRENT.load(Ordering::Relaxed)];
            if s.is_empty() { v[0] } else { s }
        })
        .unwrap_or(key)
        .to_string()
}

pub fn fill(template: &str, args: &[&dyn std::fmt::Display]) -> String {
    let mut out = template.to_string();
    for (i, a) in args.iter().enumerate() {
        out = out.replace(&format!("{{{i}}}"), &a.to_string());
    }
    out
}

pub fn format_msg(msg: &Msg) -> String {
    let tpl = tr_dyn(msg.key);
    let args: Vec<&dyn std::fmt::Display> = msg.args.iter().map(|a| a as &dyn std::fmt::Display).collect();
    fill(&tpl, &args)
}

#[macro_export]
macro_rules! t {
    ($key:literal) => {
        $crate::i18n::tr($key)
    };
    ($key:literal, $($arg:expr),+ $(,)?) => {
        $crate::i18n::fill($crate::i18n::tr($key), &[$(&$arg as &dyn ::std::fmt::Display),+])
    };
}

static INDEX: LazyLock<HashMap<&'static str, &'static [&'static str; 4]>> =
    LazyLock::new(|| TABLE.iter().map(|(k, v)| (*k, v)).collect());

/// `[English, 简体中文, 繁體中文, Русский]`
static TABLE: &[(&str, [&str; 4])] = &[
    // Status header
    ("status.running", ["Running", "运行中", "執行中", "Работает"]),
    ("status.starting", ["Starting…", "启动中…", "啟動中…", "Запуск…"]),
    ("status.stopping", ["Stopping…", "停止中…", "停止中…", "Остановка…"]),
    ("status.stopped", ["Stopped", "已停止", "已停止", "Остановлен"]),
    ("status.failed", ["Error", "异常", "錯誤", "Ошибка"]),
    ("status.on", ["ON", "已开启", "已開啟", "ВКЛ"]),
    ("status.off", ["OFF", "关闭", "關閉", "ВЫКЛ"]),
    ("status.na", ["N/A", "不支持", "不支援", "Н/Д"]),
    ("hdr.mode", ["Mode", "模式", "模式", "Режим"]),
    ("hdr.node", ["Node", "当前节点", "目前節點", "Узел"]),
    ("hdr.port", ["Port", "混合端口", "混合連接埠", "Порт"]),
    ("hdr.shell", ["Shell Proxy", "终端代理", "終端代理", "Прокси оболочки"]),
    ("hdr.docker", ["Docker Proxy", "Docker 代理", "Docker 代理", "Прокси Docker"]),
    ("hdr.boot", ["Autostart", "开机自启", "開機自啟", "Автозапуск"]),
    ("hdr.core_missing", ["not installed", "未安装内核", "未安裝核心", "ядро не установлено"]),

    // Modes & Auto strategies
    ("mode.rule", ["Rule", "规则分流", "規則分流", "По правилам"]),
    ("mode.global", ["Global", "全局代理", "全域代理", "Глобальный"]),
    ("mode.direct", ["Direct", "全部直连", "全部直連", "Напрямую"]),
    ("auto.quickest", ["Quickest", "响应最快", "回應最快", "Быстрейший"]),
    ("auto.steady", ["Steady", "稳定优先", "穩定優先", "Стабильный"]),
    ("auto.ordered", ["List Order", "列表顺序", "清單順序", "По списку"]),
    ("auto.bandwidth", ["Bandwidth", "带宽优先", "頻寬優先", "По скорости"]),
    ("auto.all_regions", ["All Regions", "全部地区", "全部地區", "Все регионы"]),

    // Main Console Menu
    ("menu.title", ["Control Menu", "主控菜单", "主控選單", "Главное меню"]),
    ("menu.1.start", ["Start Proxy Service", "启动代理服务", "啟動代理服務", "Запустить прокси-сервис"]),
    ("menu.1.stop", ["Stop Proxy Service", "停止代理服务", "停止代理服務", "Остановить прокси-сервис"]),
    ("menu.1.desc", ["Background sing-box daemon (survives TUI exit & SSH logout)", "管理后台常驻 sing-box 进程（退出界面或断开 SSH 不断连）", "管理背景常駐 sing-box 處理程序（離開介面或斷開 SSH 不斷線）", "Фоновый процесс sing-box (работает после выхода из TUI и SSH)"]),
    ("menu.2", ["Switch Routing Mode", "切换路由分流模式", "切換路由分流模式", "Переключить режим маршрутизации"]),
    ("menu.2.desc", ["Cycle Rule / Global / Direct mode live", "在「规则分流 / 全局代理 / 全部直连」之间即时切换", "在「規則分流 / 全域代理 / 全部直連」之間即時切換", "Мгновенное переключение: Правила / Глобальный / Напрямую"]),
    ("menu.3", ["Select Nodes & Latency Test", "节点选择与延迟测速", "節點選擇與延遲測速", "Выбор узлов и тест задержки"]),
    ("menu.3.desc", ["Switch proxy nodes, Auto strategy, latency & single-node speed test", "切换分组节点、配置自动选优策略、测延迟与单节点按需测速", "切換分組節點、設定自動選優策略、測延遲與單節點按需測速", "Выбор узла, авто-стратегия, пинг и тест скорости одного узла"]),
    ("menu.4", ["Subscriptions & Local Nodes", "订阅与本地节点管理", "訂閱與本地節點管理", "Подписки и локальные узлы"]),
    ("menu.4.desc", ["Import/update v2ray, Clash YAML & sing-box subscriptions or share links", "导入/更新订阅链接、粘贴单节点、查看流量与到期时间", "匯入/更新訂閱連結、貼上單節點、檢視流量與到期時間", "Импорт и обновление подписок (v2ray, Clash, sing-box) и ссылок"]),
    ("menu.5", ["Routing Rules & Server Presets", "分流规则与服务器预设", "分流規則與伺服器預設", "Правила и серверные пресеты"]),
    ("menu.5.desc", ["Server/DevOps preset (Docker, GitHub, AI…), external rule-sets & $EDITOR", "服务器开发预设（Docker/GitHub/AI 等）、外部规则集导入与 $EDITOR 编辑", "伺服器開發預設（Docker/GitHub/AI 等）、外部規則集匯入與 $EDITOR 編輯", "Серверный пресет (Docker, GitHub, AI), внешние списки и $EDITOR"]),
    ("menu.6", ["Shell, Docker & TUN Intake", "终端环境、Docker 与 TUN 接入", "終端環境、Docker 與 TUN 接入", "Интеграция с Shell, Docker и TUN"]),
    ("menu.6.desc", ["Smart shell http_proxy, Docker daemon proxy, TUN privilege & LAN share", "智能终端代理脚本、Docker 拉镜像代理、全局 TUN 授权与局域网共享", "智慧終端代理腳本、Docker 拉映像檔代理、全域 TUN 授權與區網共享", "Умный прокси для shell, прокси демона Docker, права TUN и LAN"]),
    ("menu.7", ["Core, Autostart & Self-Install", "内核管理、开机自启与安装", "核心管理、開機自啟與安裝", "Ядро, автозапуск и установка"]),
    ("menu.7.desc", ["Download/update sing-box, systemd/OpenRC/rc.d boot service & `bp` alias", "在线下载/更新 sing-box 内核、配置开机自启服务与 `bp` 快捷命令", "線上下載/更新 sing-box 核心、設定開機自啟服務與 `bp` 快捷指令", "Загрузка ядра sing-box, служба автозапуска и короткая команда `bp`"]),
    ("menu.8", ["Ports, DNS & Advanced Settings", "端口、DNS 与高级设置", "連接埠、DNS 與進階設定", "Порты, DNS и расширенные настройки"]),
    ("menu.8.desc", ["Mixed port, UDP/QUIC, TUN stack, DoH/DoT/FakeIP, language & reset", "修改端口、UDP/QUIC、TUN 协议栈、DNS/FakeIP、界面语言与重置", "修改連接埠、UDP/QUIC、TUN 協定堆疊、DNS/FakeIP、介面語言與重設", "Порты, UDP/QUIC, стек TUN, DNS/FakeIP, язык интерфейса и сброс"]),
    ("menu.9", ["View Logs", "查看运行日志", "檢視執行日誌", "Просмотр журнала"]),
    ("menu.9.desc", ["Real-time sing-box & application logs with level and search filters", "查看实时与历史内核日志，支持按级别过滤、搜索和复制", "檢視即時與歷史核心日誌，支援依等級過濾、搜尋與複製", "Журнал sing-box в реальном времени с фильтрацией и поиском"]),
    ("menu.0", ["Exit Console (Keep Proxy Running)", "退出面板（保持后台代理运行）", "離開面板（保持背景代理執行）", "Выход (оставить прокси работать в фоне)"]),
    ("menu.0.desc", ["Press q/0 to leave TUI; press Q (Shift+Q) to stop sing-box and quit", "按 q 或 0 仅关闭界面；按大写的 Q 停止后台内核并退出", "按 q 或 0 僅關閉介面；按大寫的 Q 停止背景核心並離開", "q / 0 — закрыть только интерфейс; Shift+Q — остановить ядро и выйти"]),

    // Footers & common hints
    ("hint.main", ["[1-9] Open  [↑/↓/j/k] Move  [Enter] Confirm  [r] Restart Core  [c] Copy export  [q/0] Exit  [Q] Stop & Quit", "[1-9] 快捷直达  [↑/↓/j/k] 移动  [Enter] 确认  [r] 重启内核  [c] 复制代理环境变量  [q/0] 退出界面  [Q] 停内核并退出", "[1-9] 快捷直達  [↑/↓/j/k] 移動  [Enter] 確認  [r] 重啟核心  [c] 複製代理環境變數  [q/0] 離開介面  [Q] 停核心並離開", "[1-9] Быстро  [↑/↓] Выбор  [Enter] ОК  [r] Перезапуск  [c] Копировать export  [q/0] Выход  [Q] Стоп и выход"]),
    ("hint.nodes", ["[Tab/←/→] Group  [↑/↓] Node  [Enter] Select  [t] Delay  [T] Real Delay  [s] Speed(1)  [a] Strategy  [g] Region  [/] Filter  [y] Share  [Esc] Back", "[Tab/←/→] 切换分组  [↑/↓] 选节点  [Enter] 切换  [t] 测延迟  [T] 真实延迟  [s] 单节点测速  [a] 自动策略  [g] 地区  [/] 搜索  [y] 复制链接  [Esc] 返回", "[Tab/←/→] 切換分組  [↑/↓] 選節點  [Enter] 切換  [t] 測延遲  [T] 真實延遲  [s] 單節點測速  [a] 自動策略  [g] 地區  [/] 搜尋  [y] 複製連結  [Esc] 返回", "[Tab/←/→] Группа  [Enter] Выбрать  [t] Пинг  [T] Реал. пинг  [s] Скорость(1)  [a] Стратегия  [g] Регион  [/] Поиск  [y] Ссылка  [Esc] Назад"]),
    ("hint.subs", ["[a] Add Sub URL  [n] Add Share Links  [u] Update  [U] Update All  [Space] Enable/Disable  [e] Edit  [l] Local Nodes  [d] Delete  [Esc] Back", "[a] 添加订阅链接  [n] 粘贴单节点链接  [u] 更新当前  [U] 全部更新  [Space] 启用/停用  [e] 编辑过滤  [l] 管理本地节点  [d] 删除  [Esc] 返回", "[a] 新增訂閱連結  [n] 貼上單節點連結  [u] 更新目前  [U] 全部更新  [Space] 啟用/停用  [e] 編輯過濾  [l] 管理本地節點  [d] 刪除  [Esc] 返回", "[a] Добавить URL  [n] Вставить узлы  [u] Обновить  [U] Обновить все  [Space] Вкл/Выкл  [e] Изм.  [l] Лок. узлы  [d] Удалить  [Esc] Назад"]),
    ("hint.rules", ["[1/2/3] Apply Preset  [e] Edit CustomRule.list ($EDITOR)  [n] Quick Add Rule  [a] Add Rule-Set  [Space] Toggle  [t] Target  [u] Update Sets  [d] Delete  [Esc] Back", "[1/2/3] 一键切换预设  [e] 用 $EDITOR 编辑 CustomRule.list  [n] 快速加规则  [a] 导入外部规则集  [Space] 开关  [t] 切换去向  [u] 更新规则集  [d] 删除  [Esc] 返回", "[1/2/3] 一鍵切換預設  [e] 用 $EDITOR 編輯 CustomRule.list  [n] 快速加規則  [a] 匯入外部規則集  [Space] 開關  [t] 切換去向  [u] 更新規則集  [d] 刪除  [Esc] 返回", "[1/2/3] Пресет  [e] $EDITOR CustomRule.list  [n] +Правило  [a] +Набор правил  [Space] Вкл/Выкл  [t] Цель  [u] Обновить  [d] Удалить  [Esc] Назад"]),
    ("hint.list", ["[↑/↓/j/k] Navigate  [Enter/Space] Toggle / Edit  [Esc/Backspace] Back to Menu", "[↑/↓/j/k] 上下选择  [Enter/Space] 切换或修改  [Esc/Backspace] 返回主菜单", "[↑/↓/j/k] 上下選擇  [Enter/Space] 切換或修改  [Esc/Backspace] 返回主選單", "[↑/↓/j/k] Навигация  [Enter/Space] Изменить  [Esc/Backspace] Назад в меню"]),
    ("hint.logs", ["[↑/↓/PgUp/PgDn] Scroll  [f] Follow  [l] Level Filter  [/] Search  [y] Copy Line  [c] Clear  [Esc] Back", "[↑/↓/PgUp/PgDn] 滚动  [f] 自动跟随  [l] 级别筛选  [/] 关键词搜索  [y] 复制当前行  [c] 清空  [Esc] 返回", "[↑/↓/PgUp/PgDn] 捲動  [f] 自動跟隨  [l] 等級篩選  [/] 關鍵詞搜尋  [y] 複製目前行  [c] 清空  [Esc] 返回", "[↑/↓/PgUp/PgDn] Прокрутка  [f] Следить  [l] Уровень  [/] Поиск  [y] Копировать  [c] Очистить  [Esc] Назад"]),

    // Presets
    ("preset.server", ["Server & DevOps (Recommended)", "服务器 / 开发预设（推荐）", "伺服器 / 開發預設（推薦）", "Сервер и DevOps (рекомендуется)"]),
    ("preset.server.desc", ["Docker Hub, ghcr.io, quay.io, k8s, GitHub, HuggingFace, AI, Rust/Go/PyPI & overseas via proxy; CN & unmatched direct", "Docker/容器源、GitHub、HuggingFace、AI 接口、各语言包源与海外站点走代理；大陆与未匹配流量直连", "Docker/容器源、GitHub、HuggingFace、AI 介面、各語言套件源與海外站點走代理；大陸與未匹配流量直連", "Docker, ghcr.io, quay.io, k8s, GitHub, HuggingFace, ИИ и пакеты — через прокси; локальный трафик — напрямую"]),
    ("preset.daily", ["Recommended Daily", "日常推荐预设", "日常推薦預設", "Повседневный"]),
    ("preset.daily.desc", ["AI, YouTube, Telegram, GitHub + ad blocking & China bypass; unmatched via proxy", "AI、YouTube、Telegram、GitHub + 广告拦截与绕过大陆，其余流量走代理", "AI、YouTube、Telegram、GitHub + 廣告攔截與繞過大陸，其餘流量走代理", "ИИ, YouTube, Telegram, GitHub + блокировка рекламы; остальное через прокси"]),
    ("preset.minimal", ["Minimal Bypass CN", "基础绕过大陆预设", "基礎繞過大陸預設", "Минимальный обход КНР"]),
    ("preset.minimal.desc", ["Only geosite-cn and geoip-cn go direct; everything else goes via proxy", "仅大陆域名与 IP 直连，其余全部流量走代理", "僅大陸網域與 IP 直連，其餘全部流量走代理", "Только geosite-cn и geoip-cn напрямую; всё остальное через прокси"]),

    // First-Run Setup Wizard
    ("wiz.title", ["First-Run Setup Wizard", "首次运行初始化向导", "首次執行初始化精靈", "Мастер первоначальной настройки"]),
    ("wiz.step1", ["Step 1/5 · Choose Interface Language", "第 1/5 步 · 选择界面语言", "第 1/5 步 · 選擇介面語言", "Шаг 1/5 · Язык интерфейса"]),
    ("wiz.step2", ["Step 2/5 · Install to PATH & `bp` Short Alias", "第 2/5 步 · 安装到系统路径与 `bp` 短命令", "第 2/5 步 · 安裝到系統路徑與 `bp` 短指令", "Шаг 2/5 · Установка в PATH и команда `bp`"]),
    ("wiz.step2.usr", ["Install to /usr/local/bin + create `bp` alias (Recommended)", "安装到 /usr/local/bin 并创建 `bp` 快捷命令（推荐）", "安裝到 /usr/local/bin 並建立 `bp` 快捷指令（推薦）", "Установить в /usr/local/bin и создать алиас `bp` (рекомендуется)"]),
    ("wiz.step2.home", ["Install to ~/.local/bin + create `bp` alias (No root needed)", "安装到 ~/.local/bin 并创建 `bp` 快捷命令（免 root）", "安裝到 ~/.local/bin 並建立 `bp` 快捷指令（免 root）", "Установить в ~/.local/bin и создать алиас `bp` (без root)"]),
    ("wiz.step2.skip", ["Skip (keep running from current location)", "跳过（仅在当前位置运行）", "略過（僅在目前位置執行）", "Пропустить (оставить в текущей папке)"]),
    ("wiz.step3", ["Step 3/5 · Prepare sing-box Core", "第 3/5 步 · 准备 sing-box 内核", "第 3/5 步 · 準備 sing-box 核心", "Шаг 3/5 · Подготовка ядра sing-box"]),
    ("wiz.step3.download", ["Download latest official sing-box from GitHub", "从 GitHub 下载安装最新官方 sing-box 内核", "從 GitHub 下載安裝最新官方 sing-box 核心", "Скачать последнее ядро sing-box с GitHub"]),
    ("wiz.step3.mirror", ["Set GitHub Mirror Prefix (for mainland servers, e.g. https://ghfast.top/)", "设置 GitHub 下载镜像前缀（国内服务器推荐，如 https://ghfast.top/）", "設定 GitHub 下載鏡像前綴（如 https://ghfast.top/）", "Задать зеркало GitHub (например, https://ghfast.top/)"]),
    ("wiz.step3.continue", ["Continue to next step", "使用已就绪内核，继续下一步", "使用已就緒核心，繼續下一步", "Продолжить к следующему шагу"]),
    ("wiz.step3.skip", ["Skip for now (configure core later)", "暂时跳过（稍后在主菜单下载或指定路径）", "暫時略過（稍後在主選單下載或指定路徑）", "Пропустить сейчас (настроить позже)"]),
    ("wiz.step4", ["Step 4/5 · Routing Preset & Server Proxy Intake", "第 4/5 步 · 分流预设与服务器代理接入", "第 4/5 步 · 分流預設與伺服器代理接入", "Шаг 4/5 · Пресет правил и подключение прокси"]),
    ("wiz.step4.shell", ["Inject smart shell proxy (`proxy_on`/`proxy_off`, active only when core runs)", "向终端注入智能环境变量脚本（提供 proxy_on/off，停内核绝不断网）", "向終端注入智慧環境變數腳本（提供 proxy_on/off，停核心絕不斷網）", "Умный прокси в shell (proxy_on/off, активен только при работающем ядре)"]),
    ("wiz.step4.docker", ["Configure Docker daemon proxy (`docker pull` without TUN)", "配置 Docker 守护进程代理（无需开 TUN 即可顺畅 docker pull）", "設定 Docker 守護行程代理（無需開 TUN 即可順暢 docker pull）", "Настроить прокси для демона Docker (`docker pull` без TUN)"]),
    ("wiz.step4.tun", ["Enable global TUN transparent proxy", "开启全局 TUN 透明代理（接管整机流量）", "開啟全域 TUN 透明代理（接管整機流量）", "Включить глобальный прозрачный прокси TUN"]),
    ("wiz.step4.boot", ["Enable boot autostart service (systemd / OpenRC / rc.d)", "配置开机自启服务（systemd / OpenRC / BSD rc.d）", "設定開機自啟服務（systemd / OpenRC / BSD rc.d）", "Включить службу автозапуска при загрузке ОС"]),
    ("wiz.step4.next", ["Apply & Continue →", "应用以上配置并下一步 →", "套用以上設定並下一步 →", "Применить и продолжить →"]),
    ("wiz.step5", ["Step 5/5 · Import Subscription or Node (Optional)", "第 5/5 步 · 导入订阅链接或节点（可选）", "第 5/5 步 · 匯入訂閱連結或節點（可選）", "Шаг 5/5 · Импорт подписки или узла (необязательно)"]),
    ("wiz.step5.desc", ["Paste a subscription URL (v2ray / Clash YAML / sing-box JSON) or node share link (`vless://`, `ss://`, `hy2://`…). Leave empty to finish and open the console.", "可直接粘贴机场订阅链接（支持 v2ray / Clash YAML / sing-box）或单条分享链接（vless://、ss://、hy2:// 等）；直接留空回车即可完成向导进入主控台。", "可直接貼上訂閱連結（支援 v2ray / Clash YAML / sing-box）或單條分享連結；直接留空按 Enter 即可完成精靈進入主控台。", "Вставьте URL подписки или ссылку узла (vless://, ss://, hy2://…). Оставьте пустым и нажмите Enter для завершения."]),
    ("wiz.hint", ["[↑/↓] Select  [Space] Toggle  [Enter] Confirm / Next  [Backspace] Previous  [Esc] Skip Wizard", "[↑/↓] 上下选择  [Space] 勾选开关  [Enter] 确认/下一步  [Backspace] 上一步  [Esc] 跳过向导", "[↑/↓] 上下選擇  [Space] 勾選開關  [Enter] 確認/下一步  [Backspace] 上一步  [Esc] 略過精靈", "[↑/↓] Выбор  [Space] Перекл.  [Enter] Далее  [Backspace] Назад  [Esc] Пропустить"]),

    // Notices & prompts
    ("prompt.sudo", ["Administrator password for sudo:", "请输入 sudo 管理员密码：", "請輸入 sudo 管理員密碼：", "Пароль администратора для sudo:"]),
    ("msg.copied_env", ["Copied shell proxy export commands to clipboard (OSC 52).", "已通过 OSC 52 复制终端代理 export 命令到剪贴板。", "已透過 OSC 52 複製終端代理 export 指令到剪貼簿。", "Команды export скопированы в буфер обмена (OSC 52)."]),
    ("msg.copied_share", ["Copied share link to clipboard (OSC 52).", "已复制节点分享链接到剪贴板。", "已複製節點分享連結到剪貼簿。", "Ссылка узла скопирована в буфер обмена."]),
    ("msg.copied_line", ["Copied log line to clipboard.", "已复制日志内容到剪贴板。", "已複製日誌內容到剪貼簿。", "Строка журнала скопирована."]),
    ("notice.start_core_first", ["Start the proxy service first.", "请先启动代理服务。", "請先啟動代理服務。", "Сначала запустите прокси-сервис."]),
    ("notice.sub_updated", ["Updated {0} ({1} nodes).", "订阅「{0}」已更新（共 {1} 个节点）。", "訂閱「{0}」已更新（共 {1} 個節點）。", "Подписка «{0}» обновлена ({1} узлов)."]),
    ("notice.sub_update_failed", ["Subscription {0} failed: {1}", "订阅「{0}」更新失败：{1}", "訂閱「{0}」更新失敗：{1}", "Ошибка подписки «{0}»: {1}"]),
    ("notice.core_installed", ["sing-box {0} installed.", "sing-box {0} 安装成功。", "sing-box {0} 安裝成功。", "Установлено ядро sing-box {0}."]),
    ("notice.core_download_failed", ["Core download failed: {0}", "内核下载失败：{0}", "核心下載失敗：{0}", "Ошибка загрузки ядра: {0}"]),
    ("notice.core_exited", ["Core exited: {0}", "内核意外退出：{0}", "核心意外結束：{0}", "Ядро завершилось: {0}"]),
    ("notice.select_failed", ["Could not select {0}: {1}", "切换节点 {0} 失败：{1}", "切換節點 {0} 失敗：{1}", "Не удалось выбрать {0}: {1}"]),
    ("notice.save_failed", ["Save failed: {0}", "保存失败：{0}", "儲存失敗：{0}", "Ошибка сохранения: {0}"]),
    ("notice.mode_failed", ["Mode switch failed: {0}", "模式切换失败：{0}", "模式切換失敗：{0}", "Ошибка смены режима: {0}"]),
];

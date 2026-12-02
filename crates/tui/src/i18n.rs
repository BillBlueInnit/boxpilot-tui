//! 4-language internationalization (`English`, `简体中文`, `繁體中文`, `Русский`),
//! covering the status header, main menu, sub-screens, modals, and 6-step setup wizard.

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
    ("status.na", ["N/A", "不可用", "不可用", "Н/Д"]),
    ("hdr.mode", ["Mode", "模式", "模式", "Режим"]),
    ("hdr.node", ["Node", "当前节点", "目前節點", "Узел"]),
    ("hdr.port", ["Port", "混合端口", "混合連接埠", "Порт"]),
    ("hdr.tp", ["Transparent", "透明代理", "透明代理", "Прозрачный"]),
    ("hdr.shell", ["Shell Env", "终端环境", "終端環境", "Среда shell"]),
    ("hdr.docker", ["Docker", "Docker 代理", "Docker 代理", "Docker"]),
    ("hdr.boot", ["Autostart", "开机自启", "開機自啟", "Автозапуск"]),
    ("hdr.preset", ["Preset", "分流预设", "分流預設", "Пресет"]),
    ("hdr.fallback", ["Fallback", "兜底策略", "兜底策略", "Резерв"]),
    ("hdr.nodes_summary", ["Nodes: {0} ({1} subs)", "节点: {0}（{1} 个订阅）", "節點: {0}（{1} 個訂閱）", "Узлы: {0} ({1} подп.)"]),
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
    ("menu.1.desc", ["Background sing-box daemon (survives TUI exit & SSH logout)", "管理后台常驻 sing-box 进程（关闭面板或断开 SSH 后持续运行）", "管理背景常駐 sing-box 處理程序（關閉面板或斷開 SSH 後持續執行）", "Фоновый процесс sing-box (работает после выхода из TUI и SSH)"]),
    ("menu.2", ["Switch Routing Mode", "切换分流模式", "切換分流模式", "Переключить режим маршрутизации"]),
    ("menu.2.desc", ["Cycle Rule / Global / Direct mode live", "在「规则分流 / 全局代理 / 全部直连」之间即时切换", "在「規則分流 / 全域代理 / 全部直連」之間即時切換", "Мгновенное переключение: Правила / Глобальный / Напрямую"]),
    ("menu.3", ["Select Nodes & Latency Test", "节点选择与延迟测速", "節點選擇與延遲測速", "Выбор узлов и тест задержки"]),
    ("menu.3.desc", ["Switch proxy nodes, Auto strategy, latency & single-node speed test", "切换分组节点、配置自动选优策略、测延迟与单节点按需测速", "切換分組節點、設定自動選優策略、測延遲與單節點按需測速", "Выбор узла, авто-стратегия, пинг и тест скорости одного узла"]),
    ("menu.4", ["Subscriptions & Local Nodes", "订阅与本地节点", "訂閱與本地節點", "Подписки и локальные узлы"]),
    ("menu.4.desc", ["Import/update v2ray, Clash YAML & sing-box subscriptions or share links", "导入或更新订阅链接、添加单节点分享链接、查看配额与到期时间", "匯入或更新訂閱連結、新增單節點分享連結、檢視配額與到期時間", "Импорт и обновление подписок (v2ray, Clash, sing-box) и ссылок"]),
    ("menu.5", ["Routing Presets & Fallback Policy", "分流预设与兜底策略", "分流預設與兜底策略", "Пресеты правил и резервная политика"]),
    ("menu.5.desc", ["Rule presets, unified fallback policy, external rule-sets & $EDITOR", "规则预设方案、未匹配流量兜底策略、外部规则集与自定义规则编辑", "規則預設方案、未匹配流量兜底策略、外部規則集與自訂規則編輯", "Пресеты правил, резервная политика, внешние списки и $EDITOR"]),
    ("menu.6", ["Transparent Proxy, Shell & Docker", "透明代理、终端与容器接入", "透明代理、終端與容器接入", "Прозрачный прокси, Shell и Docker"]),
    ("menu.6.desc", ["Linux TProxy, global TUN, shell proxy script, Docker daemon & LAN access", "配置 Linux TProxy / TUN 透明代理、终端环境变量、Docker 代理与局域网共享", "設定 Linux TProxy / TUN 透明代理、終端環境變數、Docker 代理與區網共享", "Linux TProxy, TUN, прокси для shell, демон Docker и доступ из LAN"]),
    ("menu.7", ["Core, Autostart & Installation", "内核管理、自启与系统安装", "核心管理、自啟與系統安裝", "Ядро, автозапуск и установка"]),
    ("menu.7.desc", ["Download/update sing-box core, boot service & `bp` command installation", "在线下载或更新 sing-box 内核、配置系统开机自启与 `bp` 快捷命令", "線上下載或更新 sing-box 核心、設定系統開機自啟與 `bp` 快捷指令", "Загрузка ядра sing-box, служба автозапуска и короткая команда `bp`"]),
    ("menu.8", ["Ports, DNS & Advanced Settings", "端口、DNS 与高级设置", "連接埠、DNS 與進階設定", "Порты, DNS и расширенные настройки"]),
    ("menu.8.desc", ["Listen ports, UDP/QUIC, TUN stack, DoH/DoT/FakeIP, language & reset", "修改监听端口、UDP/QUIC、TUN 协议栈、DNS/FakeIP、界面语言与配置重置", "修改監聽連接埠、UDP/QUIC、TUN 協定堆疊、DNS/FakeIP、介面語言與重設", "Порты, UDP/QUIC, стек TUN, DNS/FakeIP, язык интерфейса и сброс"]),
    ("menu.9", ["View Logs", "查看运行日志", "檢視執行日誌", "Просмотр журнала"]),
    ("menu.9.desc", ["Real-time sing-box & application logs with level and search filters", "查看实时与历史内核日志，支持按级别筛选、关键词搜索与单行复制", "檢視即時與歷史核心日誌，支援依等級篩選、關鍵詞搜尋與單行複製", "Журнал sing-box в реальном времени с фильтрацией и поиском"]),
    ("menu.0", ["Exit Console (Keep Running)", "退出面板（保持后台运行）", "離開面板（保持背景執行）", "Выход (оставить работать в фоне)"]),
    ("menu.0.desc", ["Press q/0 to close TUI only; press Q (Shift+Q) to stop proxy and quit", "按 q 或 0 仅关闭管理面板；按大写 Q 停止代理服务并清理环境后退出", "按 q 或 0 僅關閉管理面板；按大寫 Q 停止代理服務並清理環境後離開", "q / 0 — закрыть только панель; Shift+Q — остановить прокси и выйти"]),

    // Footers & common hints
    ("hint.main", ["[1-9] Open  [↑/↓] Move  [Enter] Confirm  [r] Restart  [c] Copy export  [q/0] Exit  [Q] Stop & Quit", "[1-9] 快捷进入  [↑/↓] 选择  [Enter] 确认  [r] 重启服务  [c] 复制环境变量  [q/0] 退出面板  [Q] 停止并退出", "[1-9] 快捷進入  [↑/↓] 選擇  [Enter] 確認  [r] 重啟服務  [c] 複製環境變數  [q/0] 離開面板  [Q] 停止並離開", "[1-9] Открыть  [↑/↓] Выбор  [Enter] ОК  [r] Рестарт  [c] Копир. export  [q/0] Выход  [Q] Стоп и выход"]),
    ("hint.nodes", ["[Tab/←/→] Group  [↑/↓] Node  [Enter] Select  [t] Delay  [T] Real  [s] Speed(1)  [a] Strategy  [g] Region  [/] Filter  [y] Link  [Esc] Back", "[Tab/←/→] 切换分组  [↑/↓] 选节点  [Enter] 切换  [t] 测延迟  [T] 真延迟  [s] 单点测速  [a] 策略  [g] 地区  [/] 搜索  [y] 复制链接  [Esc] 返回", "[Tab/←/→] 切換分組  [↑/↓] 選節點  [Enter] 切換  [t] 測延遲  [T] 真延遲  [s] 單點測速  [a] 策略  [g] 地區  [/] 搜尋  [y] 複製連結  [Esc] 返回", "[Tab/←/→] Группа  [Enter] Выбрать  [t] Пинг  [T] Реал  [s] Скорость  [a] Стратегия  [g] Регион  [/] Поиск  [y] Ссылка  [Esc] Назад"]),
    ("hint.subs", ["[a] Add Sub  [n] Add Links  [u] Update  [U] Update All  [Space] Toggle  [e] Rename  [f/x] Filter  [l] Local  [d] Delete  [Esc] Back", "[a] 添加订阅  [n] 粘贴节点  [u] 更新  [U] 全部更新  [Space] 启用/停用  [e] 重命名  [f/x] 过滤  [l] 本地节点  [d] 删除  [Esc] 返回", "[a] 新增訂閱  [n] 貼上節點  [u] 更新  [U] 全部更新  [Space] 啟用/停用  [e] 重新命名  [f/x] 過濾  [l] 本地節點  [d] 刪除  [Esc] 返回", "[a] +URL  [n] +Узлы  [u] Обновить  [U] Все  [Space] Вкл/Выкл  [e] Имя  [f/x] Фильтр  [l] Лок.  [d] Удалить  [Esc] Назад"]),
    ("hint.rules", ["[1/2/3] Preset  [f] Fallback  [e] $EDITOR Rules  [n] +Rule  [a] +Rule-Set  [Space] Toggle  [t] Target  [u] Update  [d] Del  [Esc] Back", "[1/2/3] 切换预设  [f] 切换兜底  [e] 编辑自定义规则  [n] 添加规则  [a] 导入规则集  [Space] 开关  [t] 去向  [u] 更新  [d] 删除  [Esc] 返回", "[1/2/3] 切換預設  [f] 切換兜底  [e] 編輯自訂規則  [n] 新增規則  [a] 匯入規則集  [Space] 開關  [t] 去向  [u] 更新  [d] 刪除  [Esc] 返回", "[1/2/3] Пресет  [f] Резерв  [e] $EDITOR  [n] +Правило  [a] +Набор  [Space] Вкл/Выкл  [t] Цель  [u] Обновить  [d] Удал.  [Esc] Назад"]),
    ("hint.list", ["[↑/↓/j/k] Navigate  [Enter/Space] Select or Edit  [Esc/Backspace] Back to Menu", "[↑/↓/j/k] 上下选择  [Enter/Space] 切换或修改  [Esc/Backspace] 返回主菜单", "[↑/↓/j/k] 上下選擇  [Enter/Space] 切換或修改  [Esc/Backspace] 返回主選單", "[↑/↓/j/k] Навигация  [Enter/Space] Изменить  [Esc/Backspace] Назад в меню"]),
    ("hint.logs", ["[↑/↓/PgUp/PgDn] Scroll  [f] Follow  [l] Level  [/] Search  [y] Copy Line  [c] Clear  [Esc] Back", "[↑/↓/PgUp/PgDn] 滚动  [f] 自动跟随  [l] 级别筛选  [/] 搜索  [y] 复制单行  [c] 清空  [Esc] 返回", "[↑/↓/PgUp/PgDn] 捲動  [f] 自動跟隨  [l] 等級篩選  [/] 搜尋  [y] 複製單行  [c] 清空  [Esc] 返回", "[↑/↓/PgUp/PgDn] Прокрутка  [f] Следить  [l] Уровень  [/] Поиск  [y] Копировать  [c] Очистить  [Esc] Назад"]),

    // Presets & Unified Fallback Policy
    ("preset.server", ["Server & DevOps (Recommended)", "服务器 / 开发预设（推荐）", "伺服器 / 開發預設（推薦）", "Сервер и DevOps (рекомендуется)"]),
    ("preset.server.desc", ["Container registries, GitHub, HuggingFace, AI APIs & package managers via proxy", "容器镜像源、GitHub、HuggingFace、AI 接口与包管理器走代理", "容器映像檔源、GitHub、HuggingFace、AI 介面與套件管理器走代理", "Реестры контейнеров, GitHub, HuggingFace, API ИИ и пакетные менеджеры"]),
    ("preset.daily", ["General Daily Preset", "日常综合预设", "日常綜合預設", "Повседневный пресет"]),
    ("preset.daily.desc", ["AI, YouTube, Google, Telegram, GitHub via proxy + ad blocking", "AI 服务、YouTube、Google、Telegram、GitHub 走代理，并开启广告拦截", "AI 服務、YouTube、Google、Telegram、GitHub 走代理，並開啟廣告攔截", "ИИ, YouTube, Google, Telegram, GitHub через прокси + блокировка рекламы"]),
    ("preset.custom", ["Custom Rules Only", "仅自定义规则", "僅自訂規則", "Только свои правила"]),
    ("preset.custom.desc", ["No built-in rule-sets; relies on CustomRule.list and the fallback policy below", "不加载内置规则集，仅由自定义规则与下方兜底策略决定", "不載入內建規則集，僅由自訂規則與下方兜底策略決定", "Без встроенных наборов; только CustomRule.list и резервная политика"]),

    ("fallback.bypass_cn", ["Bypass Mainland China (CN Direct · Others via Proxy)", "绕过中国大陆（大陆域名与 IP 直连，其余流量走代理）", "繞過中國大陸（大陸網域與 IP 直連，其餘流量走代理）", "Обход материкового Китая (КНР напрямую · остальное через прокси)"]),
    ("fallback.bypass_cn.short", ["Bypass CN", "绕过中国大陆", "繞過中國大陸", "Обход КНР"]),
    ("fallback.direct", ["Matched Rules Only (Unmatched Traffic Direct)", "仅代理命中规则（未匹配流量保持直连）", "僅代理命中規則（未匹配流量保持直連）", "Только по правилам (несовпавший трафик напрямую)"]),
    ("fallback.direct.short", ["Unmatched Direct", "未匹配直连", "未匹配直連", "Несовпавшее напрямую"]),
    ("fallback.proxy", ["All Unmatched via Proxy", "未匹配流量全部走代理", "未匹配流量全部走代理", "Весь несовпавший трафик через прокси"]),
    ("fallback.proxy.short", ["Unmatched Proxy", "未匹配走代理", "未匹配走代理", "Несовпавшее в прокси"]),

    // [5] Rules screen
    ("rules.sec.preset", ["── Rule Preset (combines with the Fallback Policy below) ──", "── 上层分流预设（与下方兜底策略配合生效）──", "── 上層分流預設（與下方兜底策略配合生效）──", "── Пресет правил (работает совместно с резервной политикой ниже) ──"]),
    ("rules.sec.fallback", ["── Fallback Policy (for traffic not matched by upper rules) ──", "── 兜底分流策略（上层规则未命中时的处理方式）──", "── 兜底分流策略（上層規則未命中時的處理方式）──", "── Резервная политика (для несовпавшего трафика) ──"]),
    ("rules.ads", ["Block Ads & Trackers (geosite-category-ads-all -> reject)", "拦截广告与追踪域名 (geosite-category-ads-all -> reject)", "攔截廣告與追蹤網域 (geosite-category-ads-all -> reject)", "Блокировать рекламу и трекеры (geosite-category-ads-all -> reject)"]),
    ("rules.edit_custom", ["» Edit CustomRule.list in $EDITOR ({0} active rules)", "» 使用 $EDITOR 编辑 CustomRule.list（当前 {0} 条自定义规则）", "» 使用 $EDITOR 編輯 CustomRule.list（目前 {0} 條自訂規則）", "» Открыть CustomRule.list в $EDITOR (активных правил: {0})"]),
    ("rules.import_set", ["» Import External Rule-Set (.srs / .json / Clash YAML / .list)", "» 导入外部规则集（支持 .srs / .json / Clash YAML / .list）", "» 匯入外部規則集（支援 .srs / .json / Clash YAML / .list）", "» Импорт внешнего набора правил (.srs / .json / Clash YAML / .list)"]),
    ("rules.provider_item", ["Rule-Set: {0} -> [{1}] ({2})", "规则集: {0} -> [{1}] ({2})", "規則集: {0} -> [{1}] ({2})", "Набор: {0} -> [{1}] ({2})"]),

    // [6] Transparent Proxy & Intake screen
    ("tp.tproxy", ["Linux TProxy (Recommended: kernel TCP/UDP transparent proxy; ICMP ping is not proxied)", "Linux TProxy 透明代理（推荐：内核级接管 TCP/UDP 流量；ICMP ping 不走代理）", "Linux TProxy 透明代理（推薦：核心級接管 TCP/UDP 流量；ICMP ping 不走代理）", "Linux TProxy (рекомендуется: перехват TCP/UDP; ICMP ping идёт напрямую)"]),
    ("tp.tun", ["TUN Virtual Interface (L3 virtual adapter for TCP/UDP & ICMP ping; stack: {0}, privilege: {1})", "TUN 虚拟网卡透明代理（三层虚拟网卡，接管 TCP/UDP 与 ICMP ping；协议栈: {0}，权限: {1}）", "TUN 虛擬網卡透明代理（三層虛擬網卡，接管 TCP/UDP 與 ICMP ping；協定堆疊: {0}，權限: {1}）", "Виртуальный интерфейс TUN (TCP/UDP и ICMP ping; стек: {0}, права: {1})"]),
    ("tp.off", ["Off (Listen on local HTTP/SOCKS5 port only)", "关闭透明代理（仅监听本地 HTTP/SOCKS5 端口，配合环境变量使用）", "關閉透明代理（僅監聽本地 HTTP/SOCKS5 連接埠，配合環境變數使用）", "Выкл (только локальный порт HTTP/SOCKS5)"]),
    ("tp.priv.ok", ["ready", "已就绪", "已就緒", "готово"]),
    ("tp.priv.need", ["needs grant", "待授权", "待授權", "нужны права"]),
    ("intake.sec.tp", ["── Transparent Proxy Mode ──", "── 透明代理模式（三选一）──", "── 透明代理模式（三選一）──", "── Режим прозрачного прокси ──"]),
    ("intake.sec.env", ["── Shell Environment, Docker & LAN ──", "── 终端环境、Docker 与局域网共享 ──", "── 終端環境、Docker 與區網共享 ──", "── Среда Shell, Docker и локальная сеть ──"]),
    ("intake.shell", ["Shell Proxy Script (`proxy_on`/`proxy_off`, active only while core runs)", "注入终端代理脚本（提供 proxy_on/off，仅在内核运行时自动生效）", "注入終端代理腳本（提供 proxy_on/off，僅在核心執行時自動生效）", "Скрипт прокси для Shell (proxy_on/off, активен только при работающем ядре)"]),
    ("intake.copy_env", ["» Copy `export http_proxy=http://127.0.0.1:{0}` to Clipboard (OSC 52)", "» 复制 `export http_proxy=http://127.0.0.1:{0}` 到剪贴板（OSC 52）", "» 複製 `export http_proxy=http://127.0.0.1:{0}` 到剪貼簿（OSC 52）", "» Скопировать `export http_proxy=http://127.0.0.1:{0}` в буфер (OSC 52)"]),
    ("intake.docker.on", ["Docker Daemon Proxy (active: {0})", "Docker 守护进程代理（已生效: {0}）", "Docker 守護行程代理（已生效: {0}）", "Прокси демона Docker (активен: {0})"]),
    ("intake.docker.off", ["Docker Daemon Proxy (configure systemd docker.service drop-in)", "Docker 守护进程代理（配置 systemd docker.service 环境变量）", "Docker 守護行程代理（設定 systemd docker.service 環境變數）", "Прокси демона Docker (настроить systemd drop-in)"]),
    ("intake.docker.na", ["Docker Daemon Proxy (systemd docker.service not found)", "Docker 守护进程代理（未检测到 systemd docker.service）", "Docker 守護行程代理（未偵測到 systemd docker.service）", "Прокси демона Docker (служба docker.service не найдена)"]),
    ("intake.grant_tun", ["» Grant Network Capabilities (`CAP_NET_ADMIN`) to sing-box ({0})", "» 为 sing-box 授予网络管理权限 CAP_NET_ADMIN（{0}）", "» 為 sing-box 授予網路管理權限 CAP_NET_ADMIN（{0}）", "» Выдать права сети (`CAP_NET_ADMIN`) для sing-box ({0})"]),
    ("intake.lan", ["Allow LAN Connections (listen on 0.0.0.0:{0})", "允许局域网连接（监听 0.0.0.0:{0}）", "允許區域網路連線（監聽 0.0.0.0:{0}）", "Разрешить подключения из локальной сети (0.0.0.0:{0})"]),

    // [7] Core, Autostart & Installation
    ("core.box_title", [" Core Binary ", " 内核状态 ", " 核心狀態 ", " Ядро sing-box "]),
    ("core.download", ["» Download / Update Official sing-box from GitHub", "» 从 GitHub 下载或更新官方 sing-box 内核", "» 從 GitHub 下載或更新官方 sing-box 核心", "» Скачать / обновить официальное ядро sing-box с GitHub"]),
    ("core.prerelease", ["Include Pre-release Versions (alpha/beta builds with latest protocol support)", "包含预发布版本（Pre-release，获取最新协议特性与上游修复）", "包含預發佈版本（Pre-release，取得最新協定特性與上游修復）", "Включать пре-релизы (alpha/beta сборки с новейшими исправлениями)"]),
    ("core.check", ["» Check for sing-box Updates", "» 检查 sing-box 内核更新", "» 檢查 sing-box 核心更新", "» Проверить обновления sing-box"]),
    ("core.detect", ["» Detect System-Installed sing-box (/usr/local/bin, /usr/bin, $PATH)", "» 检测系统已安装的 sing-box（/usr/local/bin、/usr/bin、$PATH）", "» 偵測系統已安裝的 sing-box（/usr/local/bin、/usr/bin、$PATH）", "» Найти системный sing-box (/usr/local/bin, /usr/bin, $PATH)"]),
    ("core.custom_path", ["Custom sing-box Path: {0}", "自定义内核路径: {0}", "自訂核心路徑: {0}", "Путь к sing-box: {0}"]),
    ("core.managed_default", ["(managed default)", "（默认托管路径）", "（預設託管路徑）", "(по умолчанию)"]),
    ("core.mirror", ["GitHub Download Mirror: {0}", "GitHub 下载镜像前缀: {0}", "GitHub 下載鏡像前綴: {0}", "Зеркало загрузки GitHub: {0}"]),
    ("core.direct", ["Direct GitHub", "直连 GitHub", "直連 GitHub", "Прямое подключение"]),
    ("core.boot", ["Boot Autostart Service ({0})", "开机自启服务（{0}）", "開機自啟服務（{0}）", "Служба автозапуска ({0})"]),
    ("core.install_path", ["» Install to PATH + Create `bp` Alias (in PATH: {0}, bp: {1})", "» 安装到系统路径并创建 `bp` 命令（已入 PATH: {0}，bp: {1}）", "» 安裝到系統路徑並建立 `bp` 指令（已入 PATH: {0}，bp: {1}）", "» Установить в PATH и создать алиас `bp` (PATH: {0}, bp: {1})"]),
    ("core.self_update", ["» Check / Install boxpilot-tui Update ({0})", "» 检查并更新 boxpilot-tui（{0}）", "» 檢查並更新 boxpilot-tui（{0}）", "» Проверить / установить обновление boxpilot-tui ({0})"]),
    ("common.yes", ["yes", "是", "是", "да"]),
    ("common.no", ["no", "否", "否", "нет"]),

    // [8] Settings
    ("set.mixed_port", ["Mixed Port (HTTP & SOCKS5):     {0}", "混合监听端口（HTTP & SOCKS5）:   {0}", "混合監聽連接埠（HTTP & SOCKS5）: {0}", "Смешанный порт (HTTP/SOCKS5):   {0}"]),
    ("set.tproxy_port", ["Linux TProxy Listen Port:       {0}", "Linux TProxy 透明代理端口:       {0}", "Linux TProxy 透明代理連接埠:     {0}", "Порт Linux TProxy:              {0}"]),
    ("set.api_port", ["Clash API Controller Port:      {0}", "本地控制接口端口（Clash API）:   {0}", "本地控制介面連接埠（Clash API）: {0}", "Порт контроллера Clash API:     {0}"]),
    ("set.udp", ["UDP Through Proxy:              {0}", "转发 UDP 流量:                   {0}", "轉發 UDP 流量:                   {0}", "UDP через прокси:               {0}"]),
    ("set.block_quic", ["Block QUIC (Force HTTP/2):      {0}", "阻断 QUIC（回退至 HTTP/2）:      {0}", "阻斷 QUIC（回退至 HTTP/2）:      {0}", "Блокировать QUIC (HTTP/2):      {0}"]),
    ("set.tun_stack", ["TUN Stack:                      {0}", "TUN 网络协议栈:                  {0}", "TUN 網路協定堆疊:                {0}", "Стек TUN:                       {0}"]),
    ("set.tun_strict", ["TUN Strict Route:               {0}", "TUN 严格路由:                    {0}", "TUN 嚴格路由:                    {0}", "Строгая маршрутизация TUN:      {0}"]),
    ("set.tun_mtu", ["TUN MTU:                        {0}", "TUN 最大传输单元（MTU）:         {0}", "TUN 最大傳輸單元（MTU）:         {0}", "MTU интерфейса TUN:             {0}"]),
    ("set.dns_remote", ["Remote DNS (via Proxy):         {0}", "远程 DNS（经代理解析）:          {0}", "遠端 DNS（經代理解析）:          {0}", "Удалённый DNS (через прокси):   {0}"]),
    ("set.dns_direct", ["Direct DNS (Domestic):          {0}", "直连 DNS（解析国内与节点域名）:  {0}", "直連 DNS（解析國內與節點網域）:  {0}", "Прямой DNS (локальный):         {0}"]),
    ("set.fakeip", ["FakeIP DNS:                     {0}", "FakeIP 虚拟地址解析:             {0}", "FakeIP 虛擬位址解析:             {0}", "FakeIP DNS:                     {0}"]),
    ("set.ipv6", ["IPv6 Support:                   {0}", "启用 IPv6 支持:                  {0}", "啟用 IPv6 支援:                  {0}", "Поддержка IPv6:                 {0}"]),
    ("set.lang", ["Interface Language:             {0}", "界面语言:                        {0}", "介面語言:                        {0}", "Язык интерфейса:                {0}"]),
    ("set.wizard", ["» Re-open Setup Wizard", "» 重新打开初始化配置向导", "» 重新開啟初始化設定精靈", "» Открыть мастер настройки заново"]),
    ("set.reset", ["» Reset All Configuration ({0})", "» 清空并重置所有配置（{0}）", "» 清空並重設所有設定（{0}）", "» Сбросить все настройки ({0})"]),

    // Empty states & info bars
    ("nodes.empty", ["No nodes available yet. Open [4] Subscriptions to import one.", "暂无可用节点，请前往「[4] 订阅与本地节点」导入订阅。", "暫無可用節點，請前往「[4] 訂閱與本地節點」匯入訂閱。", "Нет доступных узлов. Откройте [4] Подписки для импорта."]),
    ("nodes.bar", [" Auto Strategy [a]: {0}   |   Region [g]: {1}{2}", " 自动选优策略 [a]: {0}   |   地区筛选 [g]: {1}{2}", " 自動選優策略 [a]: {0}   |   地區篩選 [g]: {1}{2}", " Авто-стратегия [a]: {0}   |   Регион [g]: {1}{2}"]),
    ("subs.empty", ["No subscriptions yet.\n  Press [a] to add a subscription URL, or [n] to paste share links.", "当前暂无订阅。\n  按 [a] 添加订阅链接，或按 [n] 粘贴单节点分享链接。", "目前暫無訂閱。\n  按 [a] 新增訂閱連結，或按 [n] 貼上單節點分享連結。", "Подписок пока нет.\n  Нажмите [a] для добавления URL подписки или [n] для вставки ссылок."]),
    ("local.empty", ["No local nodes. Press [a] to paste share links.", "暂无本地节点，按 [a] 粘贴节点分享链接。", "暫無本地節點，按 [a] 貼上節點分享連結。", "Нет локальных узлов. Нажмите [a], чтобы вставить ссылку."]),

    // 6-Step Setup Wizard
    ("wiz.title", ["Setup Wizard", "初始化配置向导", "初始化設定精靈", "Мастер настройки"]),
    ("wiz.step1", ["Step 1/6 · Interface Language", "第 1/6 步 · 选择界面语言", "第 1/6 步 · 選擇介面語言", "Шаг 1/6 · Язык интерфейса"]),
    ("wiz.step2", ["Step 2/6 · Install to PATH & `bp` Command", "第 2/6 步 · 安装到系统路径与 `bp` 快捷命令", "第 2/6 步 · 安裝到系統路徑與 `bp` 快捷指令", "Шаг 2/6 · Установка в PATH и команда `bp`"]),
    ("wiz.step2.cur", ["Current binary: {0}", "当前程序路径: {0}", "目前程式路徑: {0}", "Текущий файл: {0}"]),
    ("wiz.step2.usr", ["» Install to /usr/local/bin + create `bp` command (Recommended)", "» 安装到 /usr/local/bin 并创建 `bp` 快捷命令（推荐）", "» 安裝到 /usr/local/bin 並建立 `bp` 快捷指令（推薦）", "» Установить в /usr/local/bin и создать алиас `bp` (рекомендуется)"]),
    ("wiz.step2.home", ["» Install to ~/.local/bin + create `bp` command (No root needed)", "» 安装到 ~/.local/bin 并创建 `bp` 快捷命令（无需 root）", "» 安裝到 ~/.local/bin 並建立 `bp` 快捷指令（無需 root）", "» Установить в ~/.local/bin и создать алиас `bp` (без root)"]),
    ("wiz.step2.skip", ["» Skip (run from current path)", "» 跳过（保持在当前路径运行）", "» 略過（保持在目前路徑執行）", "» Пропустить (оставить в текущей папке)"]),
    ("wiz.step3", ["Step 3/6 · Prepare sing-box Core", "第 3/6 步 · 准备 sing-box 内核", "第 3/6 步 · 準備 sing-box 核心", "Шаг 3/6 · Подготовка ядра sing-box"]),
    ("wiz.step3.mirror_cur", ["Download source: {0}", "当前下载源: {0}", "目前下載源: {0}", "Источник загрузки: {0}"]),
    ("wiz.step3.mirror_edit", ["Mirror prefix: {0}▌  (Press Enter to save, Esc to cancel)", "镜像前缀: {0}▌  （按 Enter 保存，Esc 取消）", "鏡像前綴: {0}▌  （按 Enter 儲存，Esc 取消）", "Префикс зеркала: {0}▌  (Enter — сохранить, Esc — отмена)"]),
    ("wiz.step3.downloading", ["Downloading sing-box… {0}%", "正在下载 sing-box… {0}%", "正在下載 sing-box… {0}%", "Загрузка sing-box… {0}%"]),
    ("wiz.step3.working", ["Processing… please wait", "正在处理，请稍候…", "正在處理，請稍候…", "Обработка… пожалуйста, подождите"]),
    ("wiz.step3.ready", ["✓ sing-box {0} is ready", "✓ sing-box {0} 已安装就绪", "✓ sing-box {0} 已安裝就緒", "✓ sing-box {0} готов к работе"]),
    ("wiz.step3.download", ["» Download & install official sing-box from GitHub", "» 从 GitHub 在线下载并安装 sing-box 内核", "» 從 GitHub 線上下載並安裝 sing-box 核心", "» Скачать и установить sing-box с GitHub"]),
    ("wiz.step3.prerelease", ["Include pre-release versions (alpha/beta builds with latest protocol support)", "包含预发布版本（Pre-release，获取最新协议特性与上游修复）", "包含預發佈版本（Pre-release，取得最新協定特性與上游修復）", "Включать пре-релизы (alpha/beta сборки с новейшими исправлениями)"]),
    ("wiz.step3.mirror", ["» Set GitHub mirror prefix (optional, e.g. https://ghfast.top/)", "» 设置 GitHub 下载镜像前缀（可选，例如 https://ghfast.top/）", "» 設定 GitHub 下載鏡像前綴（可選，例如 https://ghfast.top/）", "» Задать префикс зеркала GitHub (необязательно)"]),
    ("wiz.step3.continue", ["» Continue with current core →", "» 使用当前内核，继续下一步 →", "» 使用目前核心，繼續下一步 →", "» Продолжить с текущим ядром →"]),
    ("wiz.step3.skip", ["» Skip for now (configure later)", "» 暂时跳过（稍后在主菜单中配置）", "» 暫時略過（稍後在主選單中設定）", "» Пропустить (настроить позже)"]),
    ("wiz.step4", ["Step 4/6 · Routing Preset & Fallback Policy", "第 4/6 步 · 选择分流预设与兜底策略", "第 4/6 步 · 選擇分流預設與兜底策略", "Шаг 4/6 · Пресет правил и резервная политика"]),
    ("wiz.step4.next", ["» Confirm Routing & Continue →", "» 确认分流配置并下一步 →", "» 確認分流設定並下一步 →", "» Подтвердить правила и далее →"]),
    ("wiz.step5", ["Step 5/6 · Transparent Proxy & System Integration", "第 5/6 步 · 透明代理模式与系统接入", "第 5/6 步 · 透明代理模式與系統接入", "Шаг 5/6 · Прозрачный прокси и интеграция"]),
    ("wiz.step5.tp_tproxy", ["Linux TProxy (Recommended: kernel TCP/UDP transparent proxy; ICMP ping is not proxied)", "Linux TProxy 透明代理（默认推荐：内核级接管 TCP/UDP 流量；ICMP ping 不走代理）", "Linux TProxy 透明代理（預設推薦：核心級接管 TCP/UDP 流量；ICMP ping 不走代理）", "Linux TProxy (рекомендуется: прозрачный прокси TCP/UDP; без ICMP ping)"]),
    ("wiz.step5.tp_tun", ["TUN Virtual Interface (L3 virtual adapter, handles TCP/UDP & ICMP ping)", "TUN 虚拟网卡透明代理（三层虚拟网卡，同时接管 TCP/UDP 与 ICMP ping）", "TUN 虛擬網卡透明代理（三層虛擬網卡，同時接管 TCP/UDP 與 ICMP ping）", "Виртуальный сетевой интерфейс TUN (TCP/UDP и ICMP ping)"]),
    ("wiz.step5.tp_off", ["Off (Listen on local port only; pair with Shell / Docker environment)", "关闭透明代理（仅监听本地端口，配合终端或 Docker 环境变量使用）", "關閉透明代理（僅監聽本地連接埠，配合終端或 Docker 環境變數使用）", "Выкл (только локальный порт и переменные среды)"]),
    ("wiz.step5.shell", ["Inject shell proxy helpers (`proxy_on`/`proxy_off`, active only while core runs)", "向终端写入代理辅助脚本（提供 proxy_on/off，仅在内核运行时自动生效）", "向終端寫入代理輔助腳本（提供 proxy_on/off，僅在核心執行時自動生效）", "Добавить функции прокси в shell (proxy_on/off, активны при работающем ядре)"]),
    ("wiz.step5.docker", ["Configure Docker daemon proxy (`docker pull` via local proxy)", "配置 Docker 守护进程代理（为 docker pull 自动设置本地代理）", "設定 Docker 守護行程代理（為 docker pull 自動設定本地代理）", "Настроить прокси для демона Docker"]),
    ("wiz.step5.boot", ["Enable boot autostart service ({0})", "启用开机自启服务（{0}）", "啟用開機自啟服務（{0}）", "Включить службу автозапуска ({0})"]),
    ("wiz.step5.next", ["» Apply & Continue →", "» 应用配置并下一步 →", "» 套用設定並下一步 →", "» Применить и продолжить →"]),
    ("wiz.step6", ["Step 6/6 · Import Subscription or Node (Optional)", "第 6/6 步 · 导入订阅或节点（可选）", "第 6/6 步 · 匯入訂閱或節點（可選）", "Шаг 6/6 · Импорт подписки или узла (необязательно)"]),
    ("wiz.step6.desc", ["Paste a subscription URL (v2ray / Clash YAML / sing-box JSON) or share link (`vless://`, `ss://`, `hy2://`…). Leave empty and press Enter to finish.", "粘贴订阅链接（支持 v2ray / Clash YAML / sing-box）或单条节点分享链接（vless://、ss://、hy2:// 等）；留空直接回车即可进入主控台。", "貼上訂閱連結（支援 v2ray / Clash YAML / sing-box）或單條節點分享連結；留空直接按 Enter 即可進入主控台。", "Вставьте URL подписки или ссылку узла (vless://, ss://, hy2://…). Оставьте пустым и нажмите Enter для завершения."]),
    ("wiz.hint", ["[↑/↓] Move  [Space] Toggle  [Enter] Confirm/Next  [Backspace] Back  [Esc] Skip", "[↑/↓] 上下选择  [Space] 切换选项  [Enter] 确认/下一步  [Backspace] 上一步  [Esc] 跳过向导", "[↑/↓] 上下選擇  [Space] 切換選項  [Enter] 確認/下一步  [Backspace] 上一步  [Esc] 略過精靈", "[↑/↓] Выбор  [Space] Перекл.  [Enter] Далее  [Backspace] Назад  [Esc] Пропустить"]),

    // Modals, notices & prompts
    ("prompt.sudo", ["Administrator password for sudo:", "请输入 sudo 管理员密码：", "請輸入 sudo 管理員密碼：", "Пароль администратора для sudo:"]),
    ("prompt.password_field", ["Password", "密码", "密碼", "Пароль"]),
    ("btn.submit", ["Submit", "提交", "提交", "ОК"]),
    ("btn.confirm", ["Confirm", "确认", "確認", "Подтвердить"]),
    ("btn.cancel", ["Cancel", "取消", "取消", "Отмена"]),
    ("msg.copied_env", ["Copied shell proxy export commands to clipboard (OSC 52).", "已复制终端代理环境变量命令到剪贴板（OSC 52）。", "已複製終端代理環境變數指令到剪貼簿（OSC 52）。", "Команды export скопированы в буфер обмена (OSC 52)."]),
    ("msg.copied_share", ["Copied share link to clipboard (OSC 52).", "已复制节点分享链接到剪贴板。", "已複製節點分享連結到剪貼簿。", "Ссылка узла скопирована в буфер обмена."]),
    ("msg.copied_line", ["Copied log line to clipboard.", "已复制日志行到剪贴板。", "已複製日誌行到剪貼簿。", "Строка журнала скопирована."]),
    ("notice.start_core_first", ["Start the proxy service first.", "请先启动代理服务。", "請先啟動代理服務。", "Сначала запустите прокси-сервис."]),
    ("notice.sub_updated", ["Updated {0} ({1} nodes).", "订阅「{0}」已更新（共 {1} 个节点）。", "訂閱「{0}」已更新（共 {1} 個節點）。", "Подписка «{0}» обновлена ({1} узлов)."]),
    ("notice.sub_failed", ["Subscription {0} failed: {1}", "订阅「{0}」更新失败：{1}", "訂閱「{0}」更新失敗：{1}", "Ошибка подписки «{0}»: {1}"]),
    ("notice.sub_update_failed", ["Subscription {0} failed: {1}", "订阅「{0}」更新失败：{1}", "訂閱「{0}」更新失敗：{1}", "Ошибка подписки «{0}»: {1}"]),
    ("notice.core_installed", ["sing-box {0} installed.", "sing-box {0} 安装完成。", "sing-box {0} 安裝完成。", "Установлено ядро sing-box {0}."]),
    ("notice.core_download_failed", ["Core download failed: {0}", "内核下载失败：{0}", "核心下載失敗：{0}", "Ошибка загрузки ядра: {0}"]),
    ("notice.core_exited", ["Core exited: {0}", "内核进程退出：{0}", "核心處理程序結束：{0}", "Ядро завершилось: {0}"]),
    ("notice.select_failed", ["Could not select {0}: {1}", "切换节点 {0} 失败：{1}", "切換節點 {0} 失敗：{1}", "Не удалось выбрать {0}: {1}"]),
    ("notice.save_failed", ["Save failed: {0}", "保存失败：{0}", "儲存失敗：{0}", "Ошибка сохранения: {0}"]),
    ("notice.mode_failed", ["Mode switch failed: {0}", "模式切换失败：{0}", "模式切換失敗：{0}", "Ошибка смены режима: {0}"]),
];

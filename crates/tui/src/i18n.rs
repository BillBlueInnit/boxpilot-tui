//! 4-language internationalization (`English`, `简体中文`, `繁體中文`, `Русский`),
//! covering the status header, main menu, all sub-screens, modals, and 6-step setup wizard.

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
    ("hdr.tp", ["Transparent", "透明代理", "透明代理", "Прозрачный"]),
    ("hdr.shell", ["Shell Env", "终端代理", "終端代理", "Прокси shell"]),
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
    ("menu.1.desc", ["Background sing-box daemon (survives TUI exit & SSH logout)", "管理后台常驻 sing-box 进程（退出界面或断开 SSH 不断连）", "管理背景常駐 sing-box 處理程序（離開介面或斷開 SSH 不斷線）", "Фоновый процесс sing-box (работает после выхода из TUI и SSH)"]),
    ("menu.2", ["Switch Routing Mode", "切换路由分流模式", "切換路由分流模式", "Переключить режим маршрутизации"]),
    ("menu.2.desc", ["Cycle Rule / Global / Direct mode live", "在「规则分流 / 全局代理 / 全部直连」之间即时切换", "在「規則分流 / 全域代理 / 全部直連」之間即時切換", "Мгновенное переключение: Правила / Глобальный / Напрямую"]),
    ("menu.3", ["Select Nodes & Latency Test", "节点选择与延迟测速", "節點選擇與延遲測速", "Выбор узлов и тест задержки"]),
    ("menu.3.desc", ["Switch proxy nodes, Auto strategy, latency & single-node speed test", "切换分组节点、自动选优策略、测延迟与单节点按需测速", "切換分組節點、自動選優策略、測延遲與單節點按需測速", "Выбор узла, авто-стратегия, пинг и тест скорости одного узла"]),
    ("menu.4", ["Subscriptions & Local Nodes", "订阅与本地节点管理", "訂閱與本地節點管理", "Подписки и локальные узлы"]),
    ("menu.4.desc", ["Import/update v2ray, Clash YAML & sing-box subscriptions or share links", "导入/更新订阅链接、粘贴单节点、查看流量与到期时间", "匯入/更新訂閱連結、貼上單節點、檢視流量與到期時間", "Импорт и обновление подписок (v2ray, Clash, sing-box) и ссылок"]),
    ("menu.5", ["Routing Presets & Fallback Policy", "分流预设与兜底策略", "分流預設與兜底策略", "Пресеты правил и резервная политика"]),
    ("menu.5.desc", ["Server/Daily/Pure presets, unified China-bypass fallback, rule-sets & $EDITOR", "服务器/日常/纯净预设、绕过大陆统一兜底选项、外部规则集与 $EDITOR 编辑", "伺服器/日常/純淨預設、繞過大陸統一兜底選項、外部規則集與 $EDITOR 編輯", "Серверный/повседневный пресеты, обход КНР, внешние списки и $EDITOR"]),
    ("menu.6", ["Transparent Proxy (TProxy/TUN), Shell & Docker", "透明代理（TProxy/TUN）、终端与 Docker 接入", "透明代理（TProxy/TUN）、終端與 Docker 接入", "Прозрачный прокси (TProxy/TUN), Shell и Docker"]),
    ("menu.6.desc", ["Linux TProxy, global TUN, smart shell http_proxy, Docker daemon & LAN share", "Linux TProxy 内核转发、TUN 虚拟网卡、智能终端代理、Docker 代理与局域网共享", "Linux TProxy 核心轉發、TUN 虛擬網卡、智慧終端代理、Docker 代理與區網共享", "Linux TProxy, TUN, прокси для shell, демон Docker и доступ из LAN"]),
    ("menu.7", ["Core, Autostart & Self-Install", "内核管理、开机自启与安装", "核心管理、開機自啟與安裝", "Ядро, автозапуск и установка"]),
    ("menu.7.desc", ["Download/update sing-box (stable/1.15-alpha), boot service & `bp` alias", "在线下载/切换 sing-box 内核（含 1.15 预发布版）、开机自启服务与 `bp` 命令", "線上下載/切換 sing-box 核心（含 1.15 預發佈版）、開機自啟服務與 `bp` 指令", "Загрузка ядра sing-box, служба автозапуска и короткая команда `bp`"]),
    ("menu.8", ["Ports, DNS & Advanced Settings", "端口、DNS 与高级设置", "連接埠、DNS 與進階設定", "Порты, DNS и расширенные настройки"]),
    ("menu.8.desc", ["Mixed/TProxy port, UDP/QUIC, TUN stack, DoH/DoT/FakeIP, language & reset", "混合端口/TProxy 端口、UDP/QUIC、TUN 栈、DNS/FakeIP、界面语言与重置", "混合連接埠/TProxy 連接埠、UDP/QUIC、TUN 堆疊、DNS/FakeIP、介面語言與重設", "Порты, UDP/QUIC, стек TUN, DNS/FakeIP, язык интерфейса и сброс"]),
    ("menu.9", ["View Logs", "查看运行日志", "檢視執行日誌", "Просмотр журнала"]),
    ("menu.9.desc", ["Real-time sing-box & application logs with level and search filters", "查看实时与历史内核日志，支持按级别过滤、搜索和复制", "檢視即時與歷史核心日誌，支援依等級過濾、搜尋與複製", "Журнал sing-box в реальном времени с фильтрацией и поиском"]),
    ("menu.0", ["Exit Console (Keep Proxy Running)", "退出面板（保持后台代理运行）", "離開面板（保持背景代理執行）", "Выход (оставить прокси работать в фоне)"]),
    ("menu.0.desc", ["Press q/0 to leave TUI; press Q (Shift+Q) to stop sing-box and quit", "按 q 或 0 仅关闭界面；按大写的 Q 停止后台内核并退出", "按 q 或 0 僅關閉介面；按大寫的 Q 停止背景核心並離開", "q / 0 — закрыть только интерфейс; Shift+Q — остановить ядро и выйти"]),

    // Footers & common hints (concise, auto-wrapped, bright keycap badges)
    ("hint.main", ["[1-9] Open  [↑/↓] Move  [Enter] Confirm  [r] Restart  [c] Copy export  [q/0] Exit  [Q] Stop & Quit", "[1-9] 快捷直达  [↑/↓] 移动  [Enter] 确认  [r] 重启内核  [c] 复制环境变量  [q/0] 退出界面  [Q] 停内核退出", "[1-9] 快捷直達  [↑/↓] 移動  [Enter] 確認  [r] 重啟核心  [c] 複製環境變數  [q/0] 離開介面  [Q] 停核心離開", "[1-9] Открыть  [↑/↓] Выбор  [Enter] ОК  [r] Рестарт  [c] Копир. export  [q/0] Выход  [Q] Стоп и выход"]),
    ("hint.nodes", ["[Tab/←/→] Group  [↑/↓] Node  [Enter] Select  [t] Delay  [T] Real  [s] Speed(1)  [a] Strategy  [g] Region  [/] Filter  [y] Link  [Esc] Back", "[Tab/←/→] 切换分组  [↑/↓] 选节点  [Enter] 切换  [t] 测延迟  [T] 真延迟  [s] 单点测速  [a] 策略  [g] 地区  [/] 搜索  [y] 复制链接  [Esc] 返回", "[Tab/←/→] 切換分組  [↑/↓] 選節點  [Enter] 切換  [t] 測延遲  [T] 真延遲  [s] 單點測速  [a] 策略  [g] 地區  [/] 搜尋  [y] 複製連結  [Esc] 返回", "[Tab/←/→] Группа  [Enter] Выбрать  [t] Пинг  [T] Реал  [s] Скорость  [a] Стратегия  [g] Регион  [/] Поиск  [y] Ссылка  [Esc] Назад"]),
    ("hint.subs", ["[a] Add Sub  [n] Add Links  [u] Update  [U] Update All  [Space] Toggle  [e] Rename  [f/x] Filter  [l] Local  [d] Delete  [Esc] Back", "[a] 加订阅  [n] 贴节点  [u] 更新  [U] 全更新  [Space] 启用/停用  [e] 改名  [f/x] 过滤  [l] 本地节点  [d] 删除  [Esc] 返回", "[a] 加訂閱  [n] 貼節點  [u] 更新  [U] 全更新  [Space] 啟用/停用  [e] 改名  [f/x] 過濾  [l] 本地節點  [d] 刪除  [Esc] 返回", "[a] +URL  [n] +Узлы  [u] Обновить  [U] Все  [Space] Вкл/Выкл  [e] Имя  [f/x] Фильтр  [l] Лок.  [d] Удалить  [Esc] Назад"]),
    ("hint.rules", ["[1/2/3] Preset  [f] Cycle Fallback  [e] $EDITOR Rules  [n] +Rule  [a] +Rule-Set  [Space] Toggle  [t] Target  [u] Update  [d] Del  [Esc] Back", "[1/2/3] 切换预设  [f] 切换兜底策略  [e] 编辑自定义规则  [n] 快加规则  [a] 导入规则集  [Space] 开关  [t] 去向  [u] 更新  [d] 删除  [Esc] 返回", "[1/2/3] 切換預設  [f] 切換兜底策略  [e] 編輯自訂規則  [n] 快加規則  [a] 匯入規則集  [Space] 開關  [t] 去向  [u] 更新  [d] 刪除  [Esc] 返回", "[1/2/3] Пресет  [f] Резерв  [e] $EDITOR  [n] +Правило  [a] +Набор  [Space] Вкл/Выкл  [t] Цель  [u] Обновить  [d] Удал.  [Esc] Назад"]),
    ("hint.list", ["[↑/↓/j/k] Navigate  [Enter/Space] Toggle or Edit  [Esc/Backspace] Back to Menu", "[↑/↓/j/k] 上下移动  [Enter/Space] 切换或修改  [Esc/Backspace] 返回主菜单", "[↑/↓/j/k] 上下移動  [Enter/Space] 切換或修改  [Esc/Backspace] 返回主選單", "[↑/↓/j/k] Навигация  [Enter/Space] Изменить  [Esc/Backspace] Назад в меню"]),
    ("hint.logs", ["[↑/↓/PgUp/PgDn] Scroll  [f] Follow  [l] Level  [/] Search  [y] Copy Line  [c] Clear  [Esc] Back", "[↑/↓/PgUp/PgDn] 滚动  [f] 自动跟随  [l] 级别筛选  [/] 搜索  [y] 复制当前行  [c] 清空  [Esc] 返回", "[↑/↓/PgUp/PgDn] 捲動  [f] 自動跟隨  [l] 等級篩選  [/] 搜尋  [y] 複製目前行  [c] 清空  [Esc] 返回", "[↑/↓/PgUp/PgDn] Прокрутка  [f] Следить  [l] Уровень  [/] Поиск  [y] Копировать  [c] Очистить  [Esc] Назад"]),

    // Presets & Unified Fallback Policy
    ("preset.server", ["Server & DevOps (Recommended)", "服务器 / 开发预设（推荐）", "伺服器 / 開發預設（推薦）", "Сервер и DevOps (рекомендуется)"]),
    ("preset.server.desc", ["Docker/OCI, GitHub, HuggingFace, AI APIs & package managers via proxy", "Docker/容器源、GitHub、HuggingFace、AI 接口与各语言包源走代理", "Docker/容器源、GitHub、HuggingFace、AI 介面與各語言套件源走代理", "Docker, GitHub, HuggingFace, ИИ и пакетные менеджеры через прокси"]),
    ("preset.daily", ["Daily Full Preset", "日常全能预设", "日常全能預設", "Повседневный пресет"]),
    ("preset.daily.desc", ["AI, YouTube, Google, Telegram, GitHub via proxy + ad blocking", "AI、YouTube、Google、Telegram、GitHub 走代理 + 常见广告拦截", "AI、YouTube、Google、Telegram、GitHub 走代理 + 常見廣告攔截", "ИИ, YouTube, Google, Telegram, GitHub + блокировка рекламы"]),
    ("preset.custom", ["Pure / Custom Only", "纯净模式（无内置列表）", "純淨模式（無內建清單）", "Чистый режим (без пресетов)"]),
    ("preset.custom.desc", ["No preset lists; relies only on CustomRule.list & fallback policy", "不加载预设列表，仅由自定义规则与下方兜底策略决定", "不載入預設清單，僅由自訂規則與下方兜底策略決定", "Без пресетов; только CustomRule.list и резервная политика"]),

    ("fallback.bypass_cn", ["Bypass Mainland China (CN Direct · Overseas Proxy)", "绕过中国大陆（大陆域名与 IP 直连，其余海外流量走代理）", "繞過中國大陸（大陸網域與 IP 直連，其餘海外流量走代理）", "Обход КНР (Китай напрямую · остальное через прокси)"]),
    ("fallback.bypass_cn.short", ["Bypass CN", "绕过中国大陆", "繞過中國大陸", "Обход КНР"]),
    ("fallback.direct", ["Whitelist Direct (Only Matched Rules Proxy · Unmatched Direct)", "白名单保守直连（仅命中上层规则走代理，未匹配流量一律直连）", "白名單保守直連（僅命中上層規則走代理，未匹配流量一律直連）", "Белый список (только совпавшие правила через прокси, остальное напрямую)"]),
    ("fallback.direct.short", ["Whitelist Direct", "未命中直连", "未命中直連", "Белый список"]),
    ("fallback.proxy", ["Proxy All Unmatched (Global Proxy Fallback)", "全局代理兜底（未命中直连规则的流量一律走代理）", "全域代理兜底（未命中直連規則的流量一律走代理）", "Всё несовпавшее через прокси"]),
    ("fallback.proxy.short", ["Proxy All", "未命中走代理", "未命中走代理", "Всё через прокси"]),

    // [5] Rules screen localized rows
    ("rules.sec.preset", ["── Upper-Layer Rule Preset (coexists with Fallback Policy below) ──", "── 上层分流规则预设（与下方兜底策略自由组合、互不冲突）──", "── 上層分流規則預設（與下方兜底策略自由組合、互不衝突）──", "── Пресет правил верхнего уровня (совместим с резервной политикой ниже) ──"]),
    ("rules.sec.fallback", ["── Unified Fallback Policy (for traffic unmatched by upper rules) ──", "── 兜底分流策略（上层规则未命中时的最终处理方式 · 三选一）──", "── 兜底分流策略（上層規則未命中時的最終處理方式 · 三選一）──", "── Резервная политика (для трафика, не совпавшего с правилами выше) ──"]),
    ("rules.ads", ["Block Ads & Trackers (geosite-category-ads-all -> reject)", "拦截常见广告与追踪域名 (geosite-category-ads-all -> reject)", "攔截常見廣告與追蹤網域 (geosite-category-ads-all -> reject)", "Блокировать рекламу и трекеры (geosite-category-ads-all -> reject)"]),
    ("rules.edit_custom", ["» Edit CustomRule.list in $EDITOR ({0} active rules)", "» 使用 $EDITOR 编辑 CustomRule.list（当前 {0} 条自定义规则）", "» 使用 $EDITOR 編輯 CustomRule.list（目前 {0} 條自訂規則）", "» Открыть CustomRule.list в $EDITOR (активных правил: {0})"]),
    ("rules.import_set", ["» Import External Rule-Set (.srs / .json / Clash YAML / ACL4SSR .list)", "» 导入外部规则集（支持 .srs / .json / Clash YAML / ACL4SSR .list）", "» 匯入外部規則集（支援 .srs / .json / Clash YAML / ACL4SSR .list）", "» Импорт внешнего набора правил (.srs / .json / Clash YAML / .list)"]),
    ("rules.provider_item", ["Rule-Set: {0} -> [{1}] ({2})", "规则集: {0} -> [{1}] ({2})", "規則集: {0} -> [{1}] ({2})", "Набор: {0} -> [{1}] ({2})"]),

    // [6] Transparent Proxy & Intake localized rows
    ("tp.tproxy", ["Linux TProxy (Recommended: kernel transparent proxy for host & containers, SSH-safe)", "Linux TProxy 透明代理（推荐：内核级转发接管整机与容器流量，自动保护 SSH）", "Linux TProxy 透明代理（推薦：核心級轉發接管整機與容器流量，自動保護 SSH）", "Linux TProxy (рекомендуется: прозрачный прокси ядра, безопасен для SSH)"]),
    ("tp.tun", ["Global TUN Virtual Interface (stack: {0}, privilege: {1})", "TUN 虚拟网卡透明代理（协议栈: {0}，权限: {1}）", "TUN 虛擬網卡透明代理（協定堆疊: {0}，權限: {1}）", "Виртуальный интерфейс TUN (стек: {0}, права: {1})"]),
    ("tp.off", ["Off (Listen on local HTTP/SOCKS5 port only; use with Shell / Docker env)", "关闭透明代理（仅监听本地端口，配合终端或 Docker 环境变量使用）", "關閉透明代理（僅監聽本地連接埠，配合終端或 Docker 環境變數使用）", "Выкл (только локальный порт HTTP/SOCKS5 и переменные среды)"]),
    ("tp.priv.ok", ["ready", "已就绪", "已就緒", "готово"]),
    ("tp.priv.need", ["needs grant", "需授权", "需授權", "нужны права"]),
    ("intake.sec.tp", ["── Transparent Proxy Mode (mutually exclusive) ──", "── 全局透明代理模式（三选一，Linux 推荐使用 TProxy）──", "── 全域透明代理模式（三選一，Linux 推薦使用 TProxy）──", "── Режим прозрачного прокси (взаимоисключающий выбор) ──"]),
    ("intake.sec.env", ["── Shell Environment, Docker & LAN Access ──", "── 终端环境变量、Docker 守护进程与局域网接入 ──", "── 終端環境變數、Docker 守護行程與區網接入 ──", "── Среда Shell, демон Docker и доступ из локальной сети ──"]),
    ("intake.shell", ["Smart Shell Proxy Auto-Injection (~/.bashrc, ~/.zshrc, ~/.profile — active only when core runs)", "向终端注入智能代理脚本（提供 proxy_on/off，仅内核运行时生效、停内核不断网）", "向終端注入智慧代理腳本（提供 proxy_on/off，僅核心執行時生效、停核心不斷網）", "Авто-прокси для Shell (~/.bashrc, ~/.zshrc — активен только при работающем ядре)"]),
    ("intake.copy_env", ["» Copy `export http_proxy=http://127.0.0.1:{0}` Commands to Clipboard (OSC 52)", "» 复制 `export http_proxy=http://127.0.0.1:{0}` 命令到剪贴板（支持 SSH OSC 52）", "» 複製 `export http_proxy=http://127.0.0.1:{0}` 指令到剪貼簿（支援 SSH OSC 52）", "» Скопировать команды `export http_proxy=http://127.0.0.1:{0}` (OSC 52)"]),
    ("intake.docker.on", ["Docker Daemon Proxy (active: {0})", "Docker 守护进程代理（已生效: {0}）", "Docker 守護行程代理（已生效: {0}）", "Прокси демона Docker (активен: {0})"]),
    ("intake.docker.off", ["Docker Daemon Proxy (configure systemd docker.service drop-in)", "配置 Docker 守护进程代理（写入 systemd docker.service 环境变量）", "設定 Docker 守護行程代理（寫入 systemd docker.service 環境變數）", "Прокси демона Docker (настроить systemd drop-in)"]),
    ("intake.docker.na", ["Docker Daemon Proxy (systemd docker.service not detected)", "Docker 守护进程代理（未检测到 systemd docker.service）", "Docker 守護行程代理（未偵測到 systemd docker.service）", "Прокси демона Docker (служба docker.service не найдена)"]),
    ("intake.grant_tun", ["» Grant Network Capabilities (`CAP_NET_ADMIN`) to sing-box Binary ({0})", "» 为 sing-box 内核授予网络管理权限 CAP_NET_ADMIN（{0}）", "» 為 sing-box 核心授予網路管理權限 CAP_NET_ADMIN（{0}）", "» Выдать права сети (`CAP_NET_ADMIN`) бинарнику sing-box ({0})"]),
    ("intake.lan", ["Allow LAN Connections (listen on 0.0.0.0:{0})", "允许局域网设备连接（监听 0.0.0.0:{0}）", "允許區域網路設備連線（監聽 0.0.0.0:{0}）", "Разрешить подключения из локальной сети (0.0.0.0:{0})"]),

    // [7] Core, Autostart & Self-Install localized rows
    ("core.box_title", [" Core Binary ", " 内核二进制状态 ", " 核心二進位狀態 ", " Ядро sing-box "]),
    ("core.download", ["» Download / Install Official sing-box from GitHub", "» 从 GitHub 在线下载 / 更新官方 sing-box 内核", "» 從 GitHub 線上下載 / 更新官方 sing-box 核心", "» Скачать / обновить официальное ядро sing-box с GitHub"]),
    ("core.prerelease", ["Include Pre-Release Core (1.15-alpha — fixes latest Xray REALITY handshake)", "包含预发布版内核（1.15-alpha，修复新版 Xray REALITY 节点握手超时）", "包含預發佈版核心（1.15-alpha，修復新版 Xray REALITY 節點握手逾時）", "Включать пре-релизы ядра (1.15-alpha — исправляет новый REALITY)"]),
    ("core.check", ["» Check for sing-box Core Updates", "» 检查 sing-box 内核新版本", "» 檢查 sing-box 核心新版本", "» Проверить обновления ядра sing-box"]),
    ("core.detect", ["» Auto-Detect Pre-Installed System sing-box (/usr/local/bin, /usr/bin, $PATH)", "» 自动探测系统已安装的 sing-box（/usr/local/bin、/usr/bin、$PATH）", "» 自動偵測系統已安裝的 sing-box（/usr/local/bin、/usr/bin、$PATH）", "» Найти системный sing-box (/usr/local/bin, /usr/bin, $PATH)"]),
    ("core.custom_path", ["Custom sing-box Path: {0}", "自定义 sing-box 内核路径: {0}", "自訂 sing-box 核心路徑: {0}", "Путь к sing-box: {0}"]),
    ("core.managed_default", ["(managed default)", "（默认托管目录）", "（預設託管目錄）", "(по умолчанию)"]),
    ("core.mirror", ["GitHub Download Mirror: {0}", "GitHub 下载加速镜像前缀: {0}", "GitHub 下載加速鏡像前綴: {0}", "Зеркало загрузки GitHub: {0}"]),
    ("core.direct", ["(direct)", "（直连 GitHub）", "（直連 GitHub）", "(напрямую)"]),
    ("core.boot", ["Boot Autostart Service ({0})", "开机自启服务（{0}）", "開機自啟服務（{0}）", "Служба автозапуска ({0})"]),
    ("core.install_path", ["» Install boxpilot-tui to PATH + Create `bp` Alias (in PATH: {0}, bp: {1})", "» 安装 boxpilot-tui 到系统路径并创建 `bp` 快捷命令（已入 PATH: {0}，bp: {1}）", "» 安裝 boxpilot-tui 到系統路徑並建立 `bp` 快捷指令（已入 PATH: {0}，bp: {1}）", "» Установить boxpilot-tui в PATH и создать алиас `bp` (PATH: {0}, bp: {1})"]),
    ("core.self_update", ["» Check / Install boxpilot-tui Self-Update ({0})", "» 检查并更新 boxpilot-tui 自身版本（{0}）", "» 檢查並更新 boxpilot-tui 自身版本（{0}）", "» Проверить / установить обновление boxpilot-tui ({0})"]),
    ("common.yes", ["yes", "是", "是", "да"]),
    ("common.no", ["no", "否", "否", "нет"]),

    // [8] Settings localized rows
    ("set.mixed_port", ["Mixed Port (HTTP & SOCKS5):     {0}", "混合代理端口（HTTP & SOCKS5）:   {0}", "混合代理連接埠（HTTP & SOCKS5）: {0}", "Смешанный порт (HTTP/SOCKS5):   {0}"]),
    ("set.tproxy_port", ["Linux TProxy Listen Port:       {0}", "Linux TProxy 透明代理端口:       {0}", "Linux TProxy 透明代理連接埠:     {0}", "Порт Linux TProxy:              {0}"]),
    ("set.api_port", ["Clash API Controller Port:      {0}", "本地控制接口端口（Clash API）:   {0}", "本地控制介面連接埠（Clash API）: {0}", "Порт контроллера Clash API:     {0}"]),
    ("set.udp", ["UDP Through Proxy:              {0}", "转发 UDP 流量（游戏/语音/QUIC）: {0}", "轉發 UDP 流量（遊戲/語音/QUIC）: {0}", "UDP через прокси:               {0}"]),
    ("set.block_quic", ["Block QUIC (Force HTTP/2):      {0}", "屏蔽 QUIC（强制回退 HTTP/2）:    {0}", "封鎖 QUIC（強制回退 HTTP/2）:    {0}", "Блокировать QUIC (HTTP/2):      {0}"]),
    ("set.tun_stack", ["TUN Stack:                      {0}", "TUN 网络协议栈:                  {0}", "TUN 網路協定堆疊:                {0}", "Стек TUN:                       {0}"]),
    ("set.tun_strict", ["TUN Strict Route:               {0}", "TUN 严格路由（防流量泄漏）:      {0}", "TUN 嚴格路由（防流量洩漏）:      {0}", "Строгая маршрутизация TUN:      {0}"]),
    ("set.tun_mtu", ["TUN MTU:                        {0}", "TUN 最大传输单元（MTU）:         {0}", "TUN 最大傳輸單元（MTU）:         {0}", "MTU интерфейса TUN:             {0}"]),
    ("set.dns_remote", ["Remote DNS (via Proxy):         {0}", "远程安全 DNS（走代理防污染）:    {0}", "遠端安全 DNS（走代理防污染）:    {0}", "Удалённый DNS (через прокси):   {0}"]),
    ("set.dns_direct", ["Direct DNS (Domestic):          {0}", "国内直连 DNS（解析大陆与节点）:  {0}", "國內直連 DNS（解析大陸與節點）:  {0}", "Прямой DNS (локальный):         {0}"]),
    ("set.fakeip", ["FakeIP DNS:                     {0}", "FakeIP 虚拟 IP 解析:             {0}", "FakeIP 虛擬 IP 解析:             {0}", "FakeIP DNS:                     {0}"]),
    ("set.ipv6", ["IPv6 Support:                   {0}", "启用 IPv6 双栈支持:              {0}", "啟用 IPv6 雙棧支援:              {0}", "Поддержка IPv6:                 {0}"]),
    ("set.lang", ["Interface Language:             {0}", "界面显示语言:                    {0}", "介面顯示語言:                    {0}", "Язык интерфейса:                {0}"]),
    ("set.wizard", ["» Re-run Setup Wizard", "» 重新打开首次引导配置向导", "» 重新開啟首次引導設定精靈", "» Запустить мастер настройки заново"]),
    ("set.reset", ["» Reset All Configuration & Data ({0})", "» 清空重置所有配置与订阅数据（{0}）", "» 清空重設所有設定與訂閱資料（{0}）", "» Сбросить все настройки и данные ({0})"]),

    // [3] & [4] empty states & headers
    ("nodes.empty", ["No nodes available yet. Press Esc and open [4] Subscriptions to import one.", "暂无可用节点。请按 Esc 返回并打开「[4] 订阅与本地节点管理」导入订阅。", "暫無可用節點。請按 Esc 返回並開啟「[4] 訂閱與本地節點管理」匯入訂閱。", "Нет доступных узлов. Нажмите Esc и откройте [4] Подписки для импорта."]),
    ("nodes.bar", [" Auto Strategy [a]: {0}   |   Region [g]: {1}{2}", " 自动选优策略 [a]: {0}   |   地区筛选 [g]: {1}{2}", " 自動選優策略 [a]: {0}   |   地區篩選 [g]: {1}{2}", " Авто-стратегия [a]: {0}   |   Регион [g]: {1}{2}"]),
    ("subs.empty", ["No subscriptions yet.\n  Press [a] to add a subscription URL, or [n] to paste node share links.", "当前还没有任何订阅。\n  按 [a] 添加机场订阅链接，或按 [n] 直接粘贴单条节点分享链接。", "目前還沒有任何訂閱。\n  按 [a] 新增訂閱連結，或按 [n] 直接貼上單條節點分享連結。", "Подписок пока нет.\n  Нажмите [a] для добавления URL подписки или [n] для вставки ссылок."]),
    ("local.empty", ["No local nodes. Press [a] to paste share links.", "暂无本地单节点。按 [a] 粘贴节点分享链接。", "暫無本地單節點。按 [a] 貼上節點分享連結。", "Нет локальных узлов. Нажмите [a], чтобы вставить ссылку."]),

    // 6-Step First-Run Setup Wizard
    ("wiz.title", ["First-Run Setup Wizard", "首次运行初始化向导", "首次執行初始化精靈", "Мастер первоначальной настройки"]),
    ("wiz.step1", ["Step 1/6 · Choose Interface Language", "第 1/6 步 · 选择界面语言", "第 1/6 步 · 選擇介面語言", "Шаг 1/6 · Язык интерфейса"]),
    ("wiz.step2", ["Step 2/6 · Install to PATH & `bp` Short Alias", "第 2/6 步 · 安装到系统路径与 `bp` 短命令", "第 2/6 步 · 安裝到系統路徑與 `bp` 短指令", "Шаг 2/6 · Установка в PATH и команда `bp`"]),
    ("wiz.step2.cur", ["Current binary: {0}", "当前程序位置: {0}", "目前程式位置: {0}", "Текущий файл: {0}"]),
    ("wiz.step2.usr", ["Install to /usr/local/bin + create `bp` alias (Recommended)", "安装到 /usr/local/bin 并创建 `bp` 快捷命令（推荐）", "安裝到 /usr/local/bin 並建立 `bp` 快捷指令（推薦）", "Установить в /usr/local/bin и создать алиас `bp` (рекомендуется)"]),
    ("wiz.step2.home", ["Install to ~/.local/bin + create `bp` alias (No root needed)", "安装到 ~/.local/bin 并创建 `bp` 快捷命令（免 root）", "安裝到 ~/.local/bin 並建立 `bp` 快捷指令（免 root）", "Установить в ~/.local/bin и создать алиас `bp` (без root)"]),
    ("wiz.step2.skip", ["Skip (keep running from current location)", "跳过（仅在当前目录运行）", "略過（僅在目前目錄執行）", "Пропустить (оставить в текущей папке)"]),
    ("wiz.step3", ["Step 3/6 · Prepare sing-box Core", "第 3/6 步 · 准备 sing-box 内核", "第 3/6 步 · 準備 sing-box 核心", "Шаг 3/6 · Подготовка ядра sing-box"]),
    ("wiz.step3.download", ["Download & install sing-box from GitHub", "从 GitHub 下载安装 sing-box 内核", "從 GitHub 下載安裝 sing-box 核心", "Скачать и установить sing-box с GitHub"]),
    ("wiz.step3.prerelease", ["Use 1.15-alpha Pre-Release (Recommended if using Xray REALITY / JMS VLESS)", "下载 1.15-alpha 预发布内核（使用新版 VLESS REALITY / 搬瓦工 JMS 节点建议勾选）", "下載 1.15-alpha 預發佈核心（使用新版 VLESS REALITY 節點建議勾選）", "Использовать пре-релиз 1.15-alpha (рекомендуется для новых узлов REALITY)"]),
    ("wiz.step3.mirror", ["Set GitHub Mirror Prefix (e.g. https://ghfast.top/)", "设置 GitHub 下载加速镜像前缀（国内云主机推荐，如 https://ghfast.top/）", "設定 GitHub 下載鏡像前綴（如 https://ghfast.top/）", "Задать зеркало GitHub (например, https://ghfast.top/)"]),
    ("wiz.step3.continue", ["Continue with ready core →", "使用已就绪内核，继续下一步 →", "使用已就緒核心，繼續下一步 →", "Продолжить с готовым ядром →"]),
    ("wiz.step3.skip", ["Skip for now (configure core later)", "暂时跳过（稍后在主菜单下载或指定路径）", "暫時略過（稍後在主選單下載或指定路徑）", "Пропустить сейчас (настроить позже)"]),
    ("wiz.step4", ["Step 4/6 · Routing Preset & Fallback Policy", "第 4/6 步 · 分流规则预设与兜底策略", "第 4/6 步 · 分流規則預設與兜底策略", "Шаг 4/6 · Пресет правил и резервная политика"]),
    ("wiz.step4.next", ["Confirm Routing & Next Step →", "确认分流方案并下一步 →", "確認分流方案並下一步 →", "Подтвердить правила и далее →"]),
    ("wiz.step5", ["Step 5/6 · Transparent Proxy & System Intake", "第 5/6 步 · 透明代理模式与系统接入", "第 5/6 步 · 透明代理模式與系統接入", "Шаг 5/6 · Прозрачный прокси и интеграция"]),
    ("wiz.step5.tp_tproxy", ["Linux TProxy (Recommended: kernel transparent proxy, auto SSH bypass)", "Linux TProxy 透明代理（默认推荐：内核级接管整机与容器，自动保护 SSH）", "Linux TProxy 透明代理（預設推薦：核心級接管整機與容器，自動保護 SSH）", "Linux TProxy (рекомендуется: прозрачный прокси ядра, защита SSH)"]),
    ("wiz.step5.tp_tun", ["TUN Virtual NIC (Global virtual network adapter)", "TUN 虚拟网卡透明代理（创建虚拟网卡接管整机流量）", "TUN 虛擬網卡透明代理（建立虛擬網卡接管整機流量）", "Виртуальный сетевой адаптер TUN"]),
    ("wiz.step5.tp_off", ["Off (Local port 7890 + Shell/Docker environment variables only)", "关闭透明代理（仅监听本地端口，配合下方终端/Docker 变量使用）", "關閉透明代理（僅監聽本地連接埠，配合下方終端/Docker 變數使用）", "Выкл (только локальный порт и переменные среды)"]),
    ("wiz.step5.shell", ["Inject smart shell proxy (`proxy_on`/`proxy_off`, active only when core runs)", "注入智能终端环境变量脚本（提供 proxy_on/off，停内核绝不断网）", "注入智慧終端環境變數腳本（提供 proxy_on/off，停核心絕不斷網）", "Умный прокси в shell (proxy_on/off, активен только при работающем ядре)"]),
    ("wiz.step5.docker", ["Configure Docker daemon proxy (`docker pull` via local proxy)", "配置 Docker 守护进程代理（systemd docker.service 拉镜像加速）", "設定 Docker 守護行程代理（systemd docker.service 拉映像檔加速）", "Настроить прокси для демона Docker"]),
    ("wiz.step5.boot", ["Enable boot autostart service ({0})", "配置开机自启服务（{0}）", "設定開機自啟服務（{0}）", "Включить службу автозапуска ({0})"]),
    ("wiz.step5.next", ["Apply & Continue →", "应用接入配置并下一步 →", "套用接入設定並下一步 →", "Применить и продолжить →"]),
    ("wiz.step6", ["Step 6/6 · Import Subscription or Node (Optional)", "第 6/6 步 · 导入订阅链接或节点（可选）", "第 6/6 步 · 匯入訂閱連結或節點（可選）", "Шаг 6/6 · Импорт подписки или узла (необязательно)"]),
    ("wiz.step6.desc", ["Paste a subscription URL (v2ray / Clash YAML / sing-box JSON) or node share link (`vless://`, `ss://`, `hy2://`…). Leave empty and press Enter to finish.", "可直接粘贴机场订阅链接（支持 v2ray / Clash YAML / sing-box）或单条分享链接（vless://、ss://、hy2:// 等）；留空直接回车即可进入主控台。", "可直接貼上訂閱連結（支援 v2ray / Clash YAML / sing-box）或單條分享連結；留空直接按 Enter 即可進入主控台。", "Вставьте URL подписки или ссылку узла (vless://, ss://, hy2://…). Оставьте пустым и нажмите Enter для завершения."]),
    ("wiz.hint", ["[↑/↓] Move  [Space] Select  [Enter] Confirm/Next  [Backspace] Back  [Esc] Skip", "[↑/↓] 上下选择  [Space] 切换选项  [Enter] 确认/下一步  [Backspace] 上一步  [Esc] 跳过向导", "[↑/↓] 上下選擇  [Space] 切換選項  [Enter] 確認/下一步  [Backspace] 上一步  [Esc] 略過精靈", "[↑/↓] Выбор  [Space] Перекл.  [Enter] Далее  [Backspace] Назад  [Esc] Пропустить"]),

    // Notices & prompts
    ("prompt.sudo", ["Administrator password for sudo:", "请输入 sudo 管理员密码：", "請輸入 sudo 管理員密碼：", "Пароль администратора для sudo:"]),
    ("msg.copied_env", ["Copied shell proxy export commands to clipboard (OSC 52).", "已通过 OSC 52 复制终端代理 export 命令到剪贴板。", "已透過 OSC 52 複製終端代理 export 指令到剪貼簿。", "Команды export скопированы в буфер обмена (OSC 52)."]),
    ("msg.copied_share", ["Copied share link to clipboard (OSC 52).", "已复制节点分享链接到剪贴板。", "已複製節點分享連結到剪貼簿。", "Ссылка узла скопирована в буфер обмена."]),
    ("msg.copied_line", ["Copied log line to clipboard.", "已复制日志内容到剪贴板。", "已複製日誌內容到剪貼簿。", "Строка журнала скопирована."]),
    ("notice.start_core_first", ["Start the proxy service first.", "请先启动代理服务。", "請先啟動代理服務。", "Сначала запустите прокси-сервис."]),
    ("notice.sub_updated", ["Updated {0} ({1} nodes).", "订阅「{0}」已更新（共 {1} 个节点）。", "訂閱「{0}」已更新（共 {1} 個節點）。", "Подписка «{0}» обновлена ({1} узлов)."]),
    ("notice.sub_failed", ["Subscription {0} failed: {1}", "订阅「{0}」更新失败：{1}", "訂閱「{0}」更新失敗：{1}", "Ошибка подписки «{0}»: {1}"]),
    ("notice.sub_update_failed", ["Subscription {0} failed: {1}", "订阅「{0}」更新失败：{1}", "訂閱「{0}」更新失敗：{1}", "Ошибка подписки «{0}»: {1}"]),
    ("notice.core_installed", ["sing-box {0} installed.", "sing-box {0} 安装成功。", "sing-box {0} 安裝成功。", "Установлено ядро sing-box {0}."]),
    ("notice.core_download_failed", ["Core download failed: {0}", "内核下载失败：{0}", "核心下載失敗：{0}", "Ошибка загрузки ядра: {0}"]),
    ("notice.core_exited", ["Core exited: {0}", "内核意外退出：{0}", "核心意外結束：{0}", "Ядро завершилось: {0}"]),
    ("notice.select_failed", ["Could not select {0}: {1}", "切换节点 {0} 失败：{1}", "切換節點 {0} 失敗：{1}", "Не удалось выбрать {0}: {1}"]),
    ("notice.save_failed", ["Save failed: {0}", "保存失败：{0}", "儲存失敗：{0}", "Ошибка сохранения: {0}"]),
    ("notice.mode_failed", ["Mode switch failed: {0}", "模式切换失败：{0}", "模式切換失敗：{0}", "Ошибка смены режима: {0}"]),
];

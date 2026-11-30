//! Ratatui application state, keyboard/mouse event handling, `$EDITOR` suspension,
//! and interactive console workflow orchestration.

pub mod render;
pub mod wizard;

use std::io::{self, Stdout, stdout};
use std::path::Path;
use std::process::Command;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::{Duration, Instant};

pub(crate) static TERM_SIGNALLED: AtomicBool = AtomicBool::new(false);

extern "C" fn on_term_signal(_sig: libc::c_int) {
    TERM_SIGNALLED.store(true, Ordering::Relaxed);
}

fn install_signal_handlers() {
    TERM_SIGNALLED.store(false, Ordering::Relaxed);
    unsafe {
        libc::signal(libc::SIGTERM, on_term_signal as *const () as libc::sighandler_t);
        libc::signal(libc::SIGINT, on_term_signal as *const () as libc::sighandler_t);
        libc::signal(libc::SIGHUP, on_term_signal as *const () as libc::sighandler_t);
    }
}

use anyhow::Result;
use boxpilot_core::clash_api::Traffic;
use boxpilot_core::model::{
    AutoStrategy, LOCAL_NODES_ID, Language, ProxyMode, Subscription, TunStack, UpdateMode,
};
use boxpilot_core::process::{LogLevel, parse_log_line};
use boxpilot_core::rules::{RuleFormat, RuleProvider};
use boxpilot_core::sys::{NEEDS_PASSWORD, WRONG_PASSWORD};
use boxpilot_core::{Engine, Event as EngineEvent, NoticeKind, ProxyGroup, ResetScope};
use crossterm::{
    event::{
        self, DisableMouseCapture, EnableMouseCapture, Event as TermEvent, KeyCode, KeyEvent,
        KeyEventKind, KeyModifiers, MouseButton, MouseEvent, MouseEventKind,
    },
    execute,
    terminal::{EnterAlternateScreen, LeaveAlternateScreen, disable_raw_mode, enable_raw_mode},
};
use ratatui::{Terminal, backend::CrosstermBackend};
use tokio::sync::mpsc::UnboundedReceiver;

use crate::clipboard::copy_to_clipboard;
use crate::host::{running_pid, stop_detached, tail_persistent_logs};
use crate::i18n::{format_msg, set_language};
use crate::paths::{clear_initialized, find_system_singbox};
use crate::self_update::{TuiRelease, check_latest, download_and_install, is_newer};
use crate::server::{
    DockerProxyState, FallbackPolicy, InstallTarget, TuiRulePreset, active_preset,
    apply_fallback_policy, apply_tui_preset, detect_init_system, docker_proxy_state,
    env_export_snippet, install_self_binary, is_boot_service_enabled, is_shell_proxy_enabled,
    set_boot_service, set_docker_proxy, set_shell_proxy_enabled, write_proxy_script,
};
use crate::t;
use crate::tproxy::{TransparentMode, cleanup_tproxy_quiet, is_tproxy_supported, prepare_tproxy_privileges};

pub type AppTerminal = Terminal<CrosstermBackend<Stdout>>;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Screen {
    Main,
    Nodes,
    Subs,
    LocalNodes,
    Rules,
    Intake,
    CoreService,
    Settings,
    Logs,
}

#[derive(Debug, Clone)]
pub enum InputKind {
    AddSubUrl,
    AddSubName { url: String },
    EditSubName { id: String },
    EditSubFilter { id: String, include: bool },
    EditSubInterval { id: String },
    AddLocalNodes,
    AddRuleSetSource,
    AddRuleSetName { source: String },
    QuickCustomRule,
    NodeFilter,
    LogSearch,
    GithubMirror,
    CustomCorePath,
    MixedPort,
    TproxyPort,
    ClashApiPort,
    TunMtu,
    RemoteDns,
    DirectDns,
}

#[derive(Debug, Clone)]
pub enum SudoAction {
    GrantTun { start_after: bool },
    PrepareTproxy { start_after: bool },
    ToggleDockerProxy(bool),
    ToggleBootService(bool),
    InstallUsrLocalBin,
}

#[derive(Debug, Clone)]
pub enum ConfirmKind {
    DeleteSub(String),
    DeleteLocalNode(usize),
    DeleteRuleSet(String),
    ResetAll,
}

#[derive(Debug, Clone)]
pub enum Modal {
    Input {
        title: String,
        prompt: String,
        value: String,
        kind: InputKind,
    },
    Sudo {
        action: SudoAction,
        password: String,
        error: Option<String>,
    },
    Confirm {
        title: String,
        prompt: String,
        kind: ConfirmKind,
    },
}

#[derive(Debug, Clone)]
pub struct Toast {
    pub kind: NoticeKind,
    pub text: String,
    pub at: Instant,
}

pub struct App {
    pub engine: Arc<Engine>,
    events: UnboundedReceiver<EngineEvent>,
    pub screen: Screen,
    pub should_quit: bool,
    pub stop_on_quit: bool,
    pub run_wizard_next: bool,

    // Main menu & sub-screen cursors
    pub main_cursor: usize,
    pub group_idx: usize,
    pub node_cursor: usize,
    pub node_filter: String,
    pub sub_cursor: usize,
    pub local_cursor: usize,
    pub rules_cursor: usize,
    pub intake_cursor: usize,
    pub core_cursor: usize,
    pub settings_cursor: usize,
    pub log_scroll: usize,
    pub log_follow: bool,
    pub log_min_level: LogLevel,
    pub log_search: String,

    // Cached state for fast rendering
    pub traffic: Traffic,
    pub disk_logs: Vec<String>,
    pub toast: Option<Toast>,
    pub modal: Option<Modal>,
    pub pending_editor: Option<std::path::PathBuf>,
    pub self_update_status: String,
    pub latest_tui_release: Option<TuiRelease>,
    last_disk_refresh: Instant,
}

impl App {
    pub fn new(engine: Arc<Engine>, events: UnboundedReceiver<EngineEvent>) -> Self {
        let disk_logs = tail_persistent_logs(engine.paths(), 200);
        Self {
            engine,
            events,
            screen: Screen::Main,
            should_quit: false,
            stop_on_quit: false,
            run_wizard_next: false,
            main_cursor: 0,
            group_idx: 0,
            node_cursor: 0,
            node_filter: String::new(),
            sub_cursor: 0,
            local_cursor: 0,
            rules_cursor: 0,
            intake_cursor: 0,
            core_cursor: 0,
            settings_cursor: 0,
            log_scroll: 0,
            log_follow: true,
            log_min_level: LogLevel::Info,
            log_search: String::new(),
            traffic: Traffic::default(),
            disk_logs,
            toast: None,
            modal: None,
            pending_editor: None,
            self_update_status: String::new(),
            latest_tui_release: None,
            last_disk_refresh: Instant::now(),
        }
    }

    pub fn notify(&mut self, kind: NoticeKind, text: impl Into<String>) {
        self.toast = Some(Toast {
            kind,
            text: text.into(),
            at: Instant::now(),
        });
    }

    pub fn drain_engine_events(&mut self) {
        while let Ok(ev) = self.events.try_recv() {
            match ev {
                EngineEvent::Traffic(t) => self.traffic = t,
                EngineEvent::Notice(kind, msg) => {
                    self.notify(kind, format_msg(&msg));
                }
                EngineEvent::Settings => {
                    set_language(self.engine.settings().language);
                }
                _ => {}
            }
        }
        if let Some(t) = &self.toast
            && t.at.elapsed() > Duration::from_secs(6)
        {
            self.toast = None;
        }
        if self.screen == Screen::Logs && self.last_disk_refresh.elapsed() > Duration::from_secs(2) {
            self.disk_logs = tail_persistent_logs(self.engine.paths(), 200);
            self.last_disk_refresh = Instant::now();
        }
    }

    pub fn visible_groups(&self) -> Vec<ProxyGroup> {
        let live = self.engine.groups();
        if !live.is_empty() {
            return live;
        }
        let mut members = Vec::new();
        for sub in self.engine.subscriptions().into_iter().filter(|s| s.enabled) {
            for node in self.engine.nodes(&sub.id) {
                members.push(boxpilot_core::ProxyMember {
                    name: node.name,
                    protocol: node.protocol,
                    is_group: false,
                });
            }
        }
        if members.is_empty() {
            Vec::new()
        } else {
            vec![ProxyGroup {
                name: boxpilot_core::config::TAG_PROXY.into(),
                kind: "Selector".into(),
                now: String::new(),
                members,
            }]
        }
    }

    pub fn filtered_members<'a>(&self, group: &'a ProxyGroup) -> Vec<&'a boxpilot_core::ProxyMember> {
        let q = self.node_filter.trim().to_ascii_lowercase();
        group
            .members
            .iter()
            .filter(|m| {
                q.is_empty()
                    || m.name.to_ascii_lowercase().contains(&q)
                    || m.protocol.to_ascii_lowercase().contains(&q)
                    || self
                        .engine
                        .country(&m.name)
                        .is_some_and(|c| c.code.to_ascii_lowercase().contains(&q))
            })
            .collect()
    }

    pub fn merged_logs(&self) -> Vec<(LogLevel, String)> {
        let mut out: Vec<(LogLevel, String)> = self
            .disk_logs
            .iter()
            .map(|raw| {
                let l = parse_log_line(raw);
                (l.level, format!("{} {:5} {}", l.clock(), l.level.label(), l.message))
            })
            .collect();
        for l in self.engine.logs() {
            let line = format!("{} {:5} {}", l.clock(), l.level.label(), l.message);
            if out.last().map(|(_, s)| s) != Some(&line) {
                out.push((l.level, line));
            }
        }
        let q = self.log_search.trim().to_ascii_lowercase();
        out.into_iter()
            .filter(|(lvl, text)| {
                *lvl >= self.log_min_level && (q.is_empty() || text.to_ascii_lowercase().contains(&q))
            })
            .collect()
    }

    pub fn handle_term_event(&mut self, ev: TermEvent) {
        match ev {
            TermEvent::Key(key) if key.kind == KeyEventKind::Press => {
                if self.modal.is_some() {
                    self.handle_modal_key(key);
                } else {
                    self.handle_screen_key(key);
                }
            }
            TermEvent::Mouse(mouse) if self.modal.is_none() => {
                self.handle_mouse(mouse);
            }
            _ => {}
        }
    }

    fn handle_mouse(&mut self, mouse: MouseEvent) {
        match mouse.kind {
            MouseEventKind::ScrollUp => self.move_cursor(-1),
            MouseEventKind::ScrollDown => self.move_cursor(1),
            MouseEventKind::Down(MouseButton::Right) if self.screen != Screen::Main => {
                self.screen = Screen::Main;
            }
            _ => {}
        }
    }

    fn move_cursor(&mut self, delta: isize) {
        let step = |cur: &mut usize, len: usize| {
            if len == 0 {
                *cur = 0;
            } else {
                *cur = (*cur as isize + delta).clamp(0, len as isize - 1) as usize;
            }
        };
        match self.screen {
            Screen::Main => step(&mut self.main_cursor, 10),
            Screen::Nodes => {
                let groups = self.visible_groups();
                let len = groups
                    .get(self.group_idx)
                    .map(|g| self.filtered_members(g).len())
                    .unwrap_or(0);
                step(&mut self.node_cursor, len);
            }
            Screen::Subs => step(&mut self.sub_cursor, self.engine.subscriptions().len()),
            Screen::LocalNodes => step(&mut self.local_cursor, self.engine.nodes(LOCAL_NODES_ID).len()),
            Screen::Rules => step(&mut self.rules_cursor, 9 + self.engine.rule_providers().len()),
            Screen::Intake => step(&mut self.intake_cursor, 8),
            Screen::CoreService => step(&mut self.core_cursor, 9),
            Screen::Settings => step(&mut self.settings_cursor, 15),
            Screen::Logs => {
                self.log_follow = false;
                let total = self.merged_logs().len();
                step(&mut self.log_scroll, total);
            }
        }
    }

    fn handle_screen_key(&mut self, key: KeyEvent) {
        if key.modifiers.contains(KeyModifiers::CONTROL) && key.code == KeyCode::Char('c') {
            self.should_quit = true;
            return;
        }
        match self.screen {
            Screen::Main => self.handle_main_key(key),
            Screen::Nodes => self.handle_nodes_key(key),
            Screen::Subs => self.handle_subs_key(key),
            Screen::LocalNodes => self.handle_local_nodes_key(key),
            Screen::Rules => self.handle_rules_key(key),
            Screen::Intake => self.handle_intake_key(key),
            Screen::CoreService => self.handle_core_key(key),
            Screen::Settings => self.handle_settings_key(key),
            Screen::Logs => self.handle_logs_key(key),
        }
    }

    fn handle_main_key(&mut self, key: KeyEvent) {
        match key.code {
            KeyCode::Char('q') | KeyCode::Char('0') | KeyCode::Esc => {
                self.should_quit = true;
            }
            KeyCode::Char('Q') => {
                self.stop_on_quit = true;
                self.should_quit = true;
            }
            KeyCode::Up | KeyCode::Char('k') => self.move_cursor(-1),
            KeyCode::Down | KeyCode::Char('j') => self.move_cursor(1),
            KeyCode::Char('r') => {
                self.restart_service();
            }
            KeyCode::Char('c') => {
                let s = self.engine.settings();
                let snippet = env_export_snippet(s.mixed_port, &s.sysproxy_bypass, false);
                copy_to_clipboard(snippet.trim());
                self.notify(NoticeKind::Success, t!("msg.copied_env"));
            }
            KeyCode::Char(d @ '1'..='9') => {
                let idx = (d as usize) - ('1' as usize);
                self.main_cursor = idx;
                self.activate_main_item(idx);
            }
            KeyCode::Enter | KeyCode::Char(' ') => {
                self.activate_main_item(self.main_cursor);
            }
            _ => {}
        }
    }

    fn activate_main_item(&mut self, idx: usize) {
        match idx {
            0 => self.toggle_service(),
            1 => self.cycle_mode(),
            2 => {
                self.engine.clone().refresh_proxies();
                self.screen = Screen::Nodes;
            }
            3 => self.screen = Screen::Subs,
            4 => self.screen = Screen::Rules,
            5 => self.screen = Screen::Intake,
            6 => self.screen = Screen::CoreService,
            7 => self.screen = Screen::Settings,
            8 => {
                self.disk_logs = tail_persistent_logs(self.engine.paths(), 200);
                self.screen = Screen::Logs;
            }
            _ => self.should_quit = true,
        }
    }

    fn toggle_service(&mut self) {
        if self.engine.status().is_running() || running_pid(self.engine.paths()).is_some() {
            self.engine.clone().stop();
            stop_detached(self.engine.paths());
            self.notify(NoticeKind::Info, t!("status.stopped"));
        } else {
            if !self.engine.core_installed() {
                if let Some(sys_bin) = find_system_singbox(&self.engine.paths().default_core_path()) {
                    let p = sys_bin.to_string_lossy().into_owned();
                    self.engine.clone().update_settings(|s| s.core_path = p);
                } else {
                    self.notify(NoticeKind::Warning, t!("hdr.core_missing"));
                    self.screen = Screen::CoreService;
                    return;
                }
            }
            if self.engine.total_nodes() == 0 {
                self.notify(NoticeKind::Warning, t!("nodes.empty"));
                self.screen = Screen::Subs;
                return;
            }
            let s = self.engine.settings();
            if s.tun_enabled && !self.engine.tun_permitted() {
                self.request_tun_grant(true);
                return;
            }
            if s.tproxy_enabled && is_tproxy_supported() && !boxpilot_core::sys::is_elevated() {
                match prepare_tproxy_privileges(&self.engine.core_path(), None) {
                    Ok(()) => {}
                    Err(e) if e.to_string() == NEEDS_PASSWORD => {
                        self.modal = Some(Modal::Sudo {
                            action: SudoAction::PrepareTproxy { start_after: true },
                            password: String::new(),
                            error: None,
                        });
                        return;
                    }
                    Err(e) => {
                        self.notify(NoticeKind::Error, format!("{e:#}"));
                        return;
                    }
                }
            }
            self.engine.clone().start();
            let _ = write_proxy_script(self.engine.paths(), s.mixed_port, &s.sysproxy_bypass);
        }
    }

    fn restart_service(&mut self) {
        if !self.engine.core_installed() {
            self.notify(NoticeKind::Warning, t!("hdr.core_missing"));
            return;
        }
        self.engine.clone().restart();
        let s = self.engine.settings();
        let _ = write_proxy_script(self.engine.paths(), s.mixed_port, &s.sysproxy_bypass);
        self.notify(NoticeKind::Info, t!("status.starting"));
    }

    fn cycle_mode(&mut self) {
        let cur = self.engine.settings().mode;
        let next = match cur {
            ProxyMode::Rule => ProxyMode::Global,
            ProxyMode::Global => ProxyMode::Direct,
            ProxyMode::Direct => ProxyMode::Rule,
        };
        self.engine.clone().set_mode(next);
    }

    // ------------------------------------------------------------ [3] Nodes

    fn handle_nodes_key(&mut self, key: KeyEvent) {
        let groups = self.visible_groups();
        if self.group_idx >= groups.len() {
            self.group_idx = 0;
        }
        match key.code {
            KeyCode::Esc | KeyCode::Backspace | KeyCode::Char('q') => {
                self.screen = Screen::Main;
            }
            KeyCode::Tab | KeyCode::Right | KeyCode::Char('l') | KeyCode::Char(']') => {
                if !groups.is_empty() {
                    self.group_idx = (self.group_idx + 1) % groups.len();
                    self.node_cursor = 0;
                }
            }
            KeyCode::BackTab | KeyCode::Left | KeyCode::Char('h') | KeyCode::Char('[') => {
                if !groups.is_empty() {
                    self.group_idx = (self.group_idx + groups.len() - 1) % groups.len();
                    self.node_cursor = 0;
                }
            }
            KeyCode::Up | KeyCode::Char('k') => self.move_cursor(-1),
            KeyCode::Down | KeyCode::Char('j') => self.move_cursor(1),
            KeyCode::Char('/') => {
                self.modal = Some(Modal::Input {
                    title: "Filter Nodes".into(),
                    prompt: "Keyword or country code (e.g. HK, JP, US — empty to clear):".into(),
                    value: self.node_filter.clone(),
                    kind: InputKind::NodeFilter,
                });
            }
            KeyCode::Enter | KeyCode::Char(' ') => {
                if let Some(g) = groups.get(self.group_idx) {
                    let members = self.filtered_members(g);
                    if let Some(m) = members.get(self.node_cursor) {
                        if !self.engine.status().is_running() {
                            self.notify(NoticeKind::Warning, t!("notice.start_core_first"));
                            return;
                        }
                        if g.selectable() {
                            self.engine.clone().select_proxy(&g.name, &m.name);
                        } else {
                            self.engine
                                .clone()
                                .select_proxy(boxpilot_core::config::TAG_PROXY, &m.name);
                        }
                    }
                }
            }
            KeyCode::Char('t') => {
                if let Some(g) = groups.get(self.group_idx) {
                    let names: Vec<String> = self
                        .filtered_members(g)
                        .into_iter()
                        .filter(|m| !m.is_group)
                        .map(|m| m.name.clone())
                        .collect();
                    self.engine.clone().test_delays(names);
                }
            }
            KeyCode::Char('T') => {
                if let Some(g) = groups.get(self.group_idx) {
                    let names: Vec<String> = self
                        .filtered_members(g)
                        .into_iter()
                        .filter(|m| !m.is_group)
                        .map(|m| m.name.clone())
                        .collect();
                    self.engine.clone().test_real_latency(names);
                }
            }
            KeyCode::Char('s') => {
                if self.engine.any_speed_testing() {
                    self.engine.cancel_speed_test();
                    self.notify(NoticeKind::Info, "Speed test cancelled.");
                } else if let Some(g) = groups.get(self.group_idx) {
                    let members = self.filtered_members(g);
                    if let Some(m) = members.get(self.node_cursor)
                        && !m.is_group
                    {
                        self.engine.clone().speed_test(vec![m.name.clone()]);
                    }
                }
            }
            KeyCode::Char('a') => {
                let cur = self.engine.settings().auto_strategy;
                let idx = AutoStrategy::ALL.iter().position(|x| *x == cur).unwrap_or(0);
                let next = AutoStrategy::ALL[(idx + 1) % AutoStrategy::ALL.len()];
                self.engine.clone().update_settings(|s| s.auto_strategy = next);
            }
            KeyCode::Char('g') => {
                let countries: Vec<String> = std::iter::once(String::new())
                    .chain(self.engine.country_counts().into_iter().map(|(c, _)| c))
                    .collect();
                let cur = self.engine.settings().auto_region;
                let idx = countries.iter().position(|c| *c == cur).unwrap_or(0);
                let next = countries[(idx + 1) % countries.len()].clone();
                self.engine.clone().update_settings(|s| s.auto_region = next);
            }
            KeyCode::Char('y') => {
                if let Some(g) = groups.get(self.group_idx) {
                    let members = self.filtered_members(g);
                    if let Some(m) = members.get(self.node_cursor) {
                        match self.engine.share_link_for(&m.name) {
                            Ok(link) => {
                                copy_to_clipboard(&link);
                                self.notify(NoticeKind::Success, t!("msg.copied_share"));
                            }
                            Err(e) => self.notify(NoticeKind::Warning, format!("{e:#}")),
                        }
                    }
                }
            }
            _ => {}
        }
    }

    // ------------------------------------------------------------ [4] Subscriptions

    fn handle_subs_key(&mut self, key: KeyEvent) {
        let subs = self.engine.subscriptions();
        if self.sub_cursor >= subs.len() && !subs.is_empty() {
            self.sub_cursor = subs.len() - 1;
        }
        match key.code {
            KeyCode::Esc | KeyCode::Backspace | KeyCode::Char('q') => self.screen = Screen::Main,
            KeyCode::Up | KeyCode::Char('k') => self.move_cursor(-1),
            KeyCode::Down | KeyCode::Char('j') => self.move_cursor(1),
            KeyCode::Char('a') => {
                self.modal = Some(Modal::Input {
                    title: "Add Subscription".into(),
                    prompt: "Paste subscription URL (v2ray / Clash YAML / sing-box JSON):".into(),
                    value: String::new(),
                    kind: InputKind::AddSubUrl,
                });
            }
            KeyCode::Char('n') => {
                self.modal = Some(Modal::Input {
                    title: "Import Share Link(s)".into(),
                    prompt: "Paste node share link (vless://, vmess://, ss://, hy2://, trojan://, tuic://…):".into(),
                    value: String::new(),
                    kind: InputKind::AddLocalNodes,
                });
            }
            KeyCode::Char('l') => {
                self.local_cursor = 0;
                self.screen = Screen::LocalNodes;
            }
            KeyCode::Char('u') => {
                if let Some(sub) = subs.get(self.sub_cursor)
                    && sub.is_remote()
                {
                    self.engine.clone().update_subscription(&sub.id);
                }
            }
            KeyCode::Char('U') => {
                self.engine.clone().update_all();
            }
            KeyCode::Char(' ') | KeyCode::Enter => {
                if let Some(sub) = subs.get(self.sub_cursor) {
                    if sub.is_local_nodes() && key.code == KeyCode::Enter {
                        self.local_cursor = 0;
                        self.screen = Screen::LocalNodes;
                    } else {
                        self.engine.clone().set_subscription_enabled(&sub.id, !sub.enabled);
                    }
                }
            }
            KeyCode::Char('e') => {
                if let Some(sub) = subs.get(self.sub_cursor) {
                    self.modal = Some(Modal::Input {
                        title: "Rename Subscription".into(),
                        prompt: "Subscription display name:".into(),
                        value: sub.name.clone(),
                        kind: InputKind::EditSubName { id: sub.id.clone() },
                    });
                }
            }
            KeyCode::Char('f') => {
                if let Some(sub) = subs.get(self.sub_cursor) {
                    self.modal = Some(Modal::Input {
                        title: "Include Regex Filter".into(),
                        prompt: "Keep only nodes matching regex (empty for all, e.g. HK|JP|SG):".into(),
                        value: sub.include.clone(),
                        kind: InputKind::EditSubFilter { id: sub.id.clone(), include: true },
                    });
                }
            }
            KeyCode::Char('x') => {
                if let Some(sub) = subs.get(self.sub_cursor) {
                    self.modal = Some(Modal::Input {
                        title: "Exclude Regex Filter".into(),
                        prompt: "Drop nodes matching regex (e.g. 到期|剩余|官网):".into(),
                        value: sub.exclude.clone(),
                        kind: InputKind::EditSubFilter { id: sub.id.clone(), include: false },
                    });
                }
            }
            KeyCode::Char('i') => {
                if let Some(sub) = subs.get(self.sub_cursor)
                    && sub.is_remote()
                {
                    self.modal = Some(Modal::Input {
                        title: "Update Interval (minutes)".into(),
                        prompt: "Auto-update interval in minutes (0 to disable):".into(),
                        value: sub.interval_min.to_string(),
                        kind: InputKind::EditSubInterval { id: sub.id.clone() },
                    });
                }
            }
            KeyCode::Char('d') => {
                if let Some(sub) = subs.get(self.sub_cursor) {
                    self.modal = Some(Modal::Confirm {
                        title: "Delete Subscription".into(),
                        prompt: format!("Delete `{}` and all its nodes?", sub.name),
                        kind: ConfirmKind::DeleteSub(sub.id.clone()),
                    });
                }
            }
            _ => {}
        }
    }

    fn handle_local_nodes_key(&mut self, key: KeyEvent) {
        let nodes = self.engine.nodes(LOCAL_NODES_ID);
        if self.local_cursor >= nodes.len() && !nodes.is_empty() {
            self.local_cursor = nodes.len() - 1;
        }
        match key.code {
            KeyCode::Esc | KeyCode::Backspace | KeyCode::Char('q') => self.screen = Screen::Subs,
            KeyCode::Up | KeyCode::Char('k') => self.move_cursor(-1),
            KeyCode::Down | KeyCode::Char('j') => self.move_cursor(1),
            KeyCode::Char('a') | KeyCode::Char('n') => {
                self.modal = Some(Modal::Input {
                    title: "Add Local Node".into(),
                    prompt: "Paste node share link:".into(),
                    value: String::new(),
                    kind: InputKind::AddLocalNodes,
                });
            }
            KeyCode::Char('y') => {
                if let Some(n) = nodes.get(self.local_cursor) {
                    if let Ok(link) = boxpilot_core::convert::share_link(n) {
                        copy_to_clipboard(&link);
                        self.notify(NoticeKind::Success, t!("msg.copied_share"));
                    }
                }
            }
            KeyCode::Char('d') => {
                if let Some(n) = nodes.get(self.local_cursor) {
                    self.modal = Some(Modal::Confirm {
                        title: "Delete Local Node".into(),
                        prompt: format!("Delete node `{}`?", n.name),
                        kind: ConfirmKind::DeleteLocalNode(self.local_cursor),
                    });
                }
            }
            _ => {}
        }
    }

    // ------------------------------------------------------------ [5] Rules & Unified Fallback

    fn handle_rules_key(&mut self, key: KeyEvent) {
        let providers = self.engine.rule_providers();
        match key.code {
            KeyCode::Esc | KeyCode::Backspace | KeyCode::Char('q') => self.screen = Screen::Main,
            KeyCode::Up | KeyCode::Char('k') => self.move_cursor(-1),
            KeyCode::Down | KeyCode::Char('j') => self.move_cursor(1),
            KeyCode::Char('1') => self.apply_preset(TuiRulePreset::ServerDevOps),
            KeyCode::Char('2') => self.apply_preset(TuiRulePreset::Daily),
            KeyCode::Char('3') => self.apply_preset(TuiRulePreset::CustomOnly),
            KeyCode::Char('f') => {
                let next = FallbackPolicy::from_settings(&self.engine.settings()).next();
                apply_fallback_policy(&self.engine, next);
            }
            KeyCode::Char('e') => {
                if let Ok(path) = self.engine.custom_rules_file() {
                    self.pending_editor = Some(path);
                }
            }
            KeyCode::Char('n') => {
                self.modal = Some(Modal::Input {
                    title: "Quick Add Custom Rule".into(),
                    prompt: "Enter TYPE,VALUE,TARGET (e.g. DOMAIN-SUFFIX,huggingface.co,proxy or IP-CIDR,1.1.1.1/32,proxy):".into(),
                    value: "DOMAIN-SUFFIX,".into(),
                    kind: InputKind::QuickCustomRule,
                });
            }
            KeyCode::Char('a') => {
                self.modal = Some(Modal::Input {
                    title: "Import Rule-Set (.srs / .json / Clash YAML / .list)".into(),
                    prompt: "Enter HTTP(S) URL or local file path:".into(),
                    value: String::new(),
                    kind: InputKind::AddRuleSetSource,
                });
            }
            KeyCode::Char('u') => {
                self.engine.clone().update_all_rule_providers();
                self.notify(NoticeKind::Info, "Updating rule-sets…");
            }
            KeyCode::Char('t') if self.rules_cursor >= 9 => {
                let idx = self.rules_cursor - 9;
                if let Some(p) = providers.get(idx) {
                    let next = match p.target.as_str() {
                        "proxy" => "direct",
                        "direct" => "reject",
                        _ => "proxy",
                    };
                    self.engine.clone().set_rule_provider_target(&p.id, next.into(), false);
                }
            }
            KeyCode::Char('d') if self.rules_cursor >= 9 => {
                let idx = self.rules_cursor - 9;
                if let Some(p) = providers.get(idx) {
                    self.modal = Some(Modal::Confirm {
                        title: "Remove Rule-Set".into(),
                        prompt: format!("Remove rule-set `{}`?", p.name),
                        kind: ConfirmKind::DeleteRuleSet(p.id.clone()),
                    });
                }
            }
            KeyCode::Enter | KeyCode::Char(' ') => match self.rules_cursor {
                0 => self.apply_preset(TuiRulePreset::ServerDevOps),
                1 => self.apply_preset(TuiRulePreset::Daily),
                2 => self.apply_preset(TuiRulePreset::CustomOnly),
                3 => apply_fallback_policy(&self.engine, FallbackPolicy::BypassCn),
                4 => apply_fallback_policy(&self.engine, FallbackPolicy::DirectOnly),
                5 => apply_fallback_policy(&self.engine, FallbackPolicy::ProxyAll),
                6 => self.engine.clone().update_settings(|s| s.block_ads = !s.block_ads),
                7 => {
                    if let Ok(path) = self.engine.custom_rules_file() {
                        self.pending_editor = Some(path);
                    }
                }
                8 => {
                    self.modal = Some(Modal::Input {
                        title: "Import Rule-Set".into(),
                        prompt: "Enter HTTP(S) URL or local file path:".into(),
                        value: String::new(),
                        kind: InputKind::AddRuleSetSource,
                    });
                }
                row => {
                    if let Some(p) = providers.get(row - 9) {
                        self.engine.clone().set_rule_provider_enabled(&p.id, !p.enabled);
                    }
                }
            },
            _ => {}
        }
    }

    fn apply_preset(&mut self, preset: TuiRulePreset) {
        match apply_tui_preset(&self.engine, preset, None) {
            Ok(()) => self.notify(NoticeKind::Success, active_preset_label(&self.engine)),
            Err(e) => self.notify(NoticeKind::Error, format!("{e:#}")),
        }
    }

    // ------------------------------------------------------------ [6] Transparent Proxy (TProxy/TUN), Shell & Docker

    fn handle_intake_key(&mut self, key: KeyEvent) {
        match key.code {
            KeyCode::Esc | KeyCode::Backspace | KeyCode::Char('q') => self.screen = Screen::Main,
            KeyCode::Up | KeyCode::Char('k') => self.move_cursor(-1),
            KeyCode::Down | KeyCode::Char('j') => self.move_cursor(1),
            KeyCode::Char('c') => {
                let s = self.engine.settings();
                let snippet = env_export_snippet(s.mixed_port, &s.sysproxy_bypass, false);
                copy_to_clipboard(snippet.trim());
                self.notify(NoticeKind::Success, t!("msg.copied_env"));
            }
            KeyCode::Enter | KeyCode::Char(' ') => match self.intake_cursor {
                0 => self.select_transparent_mode(TransparentMode::Tproxy),
                1 => self.select_transparent_mode(TransparentMode::Tun),
                2 => self.select_transparent_mode(TransparentMode::Off),
                3 => {
                    let s = self.engine.settings();
                    let next = !is_shell_proxy_enabled(self.engine.paths());
                    match set_shell_proxy_enabled(self.engine.paths(), s.mixed_port, &s.sysproxy_bypass, next) {
                        Ok(files) => self.notify(
                            NoticeKind::Success,
                            format!(
                                "Shell proxy {} ({} file(s) updated).",
                                if next { "enabled" } else { "disabled" },
                                files.len()
                            ),
                        ),
                        Err(e) => self.notify(NoticeKind::Error, format!("{e:#}")),
                    }
                }
                4 => {
                    let s = self.engine.settings();
                    let snippet = env_export_snippet(s.mixed_port, &s.sysproxy_bypass, false);
                    copy_to_clipboard(snippet.trim());
                    self.notify(NoticeKind::Success, t!("msg.copied_env"));
                }
                5 => {
                    let state = docker_proxy_state();
                    if state == DockerProxyState::Unavailable {
                        self.notify(NoticeKind::Warning, t!("intake.docker.na"));
                        return;
                    }
                    let want = matches!(state, DockerProxyState::Disabled);
                    let s = self.engine.settings();
                    match set_docker_proxy(want, s.mixed_port, &s.sysproxy_bypass, None) {
                        Ok(()) => self.notify(
                            NoticeKind::Success,
                            format!("Docker proxy {}.", if want { "enabled" } else { "removed" }),
                        ),
                        Err(e) if e.to_string() == NEEDS_PASSWORD => {
                            self.modal = Some(Modal::Sudo {
                                action: SudoAction::ToggleDockerProxy(want),
                                password: String::new(),
                                error: None,
                            });
                        }
                        Err(e) => self.notify(NoticeKind::Error, format!("{e:#}")),
                    }
                }
                6 => self.request_tun_grant(false),
                7 => {
                    self.engine.clone().update_settings(|s| s.allow_lan = !s.allow_lan);
                }
                _ => {}
            },
            _ => {}
        }
    }

    fn select_transparent_mode(&mut self, mode: TransparentMode) {
        match mode {
            TransparentMode::Tproxy => {
                if !is_tproxy_supported() {
                    self.notify(NoticeKind::Warning, "Linux TProxy is only available on Linux kernels.");
                    return;
                }
                if !boxpilot_core::sys::is_elevated() {
                    match prepare_tproxy_privileges(&self.engine.core_path(), None) {
                        Ok(()) => {}
                        Err(e) if e.to_string() == NEEDS_PASSWORD => {
                            self.engine.clone().update_settings(|s| {
                                s.tproxy_enabled = true;
                                s.tun_enabled = false;
                            });
                            self.modal = Some(Modal::Sudo {
                                action: SudoAction::PrepareTproxy { start_after: false },
                                password: String::new(),
                                error: None,
                            });
                            return;
                        }
                        Err(e) => {
                            self.notify(NoticeKind::Error, format!("{e:#}"));
                            return;
                        }
                    }
                }
                self.engine.clone().update_settings(|s| {
                    s.tproxy_enabled = true;
                    s.tun_enabled = false;
                });
            }
            TransparentMode::Tun => {
                cleanup_tproxy_quiet();
                self.engine.clone().update_settings(|s| {
                    s.tun_enabled = true;
                    s.tproxy_enabled = false;
                });
                if self.engine.core_installed() && !self.engine.tun_permitted() {
                    self.request_tun_grant(false);
                }
            }
            TransparentMode::Off => {
                cleanup_tproxy_quiet();
                self.engine.clone().update_settings(|s| {
                    s.tun_enabled = false;
                    s.tproxy_enabled = false;
                });
            }
        }
    }

    fn request_tun_grant(&mut self, start_after: bool) {
        let eng = self.engine.clone();
        let res = tokio::task::block_in_place(|| eng.runtime().block_on(eng.grant_tun_privilege()));
        match res {
            Ok(()) => {
                self.notify(NoticeKind::Success, "Granted CAP_NET_ADMIN privilege to sing-box.");
                if start_after {
                    self.engine.clone().start();
                }
            }
            Err(e) if e.to_string() == NEEDS_PASSWORD => {
                self.modal = Some(Modal::Sudo {
                    action: SudoAction::GrantTun { start_after },
                    password: String::new(),
                    error: None,
                });
            }
            Err(e) => self.notify(NoticeKind::Error, format!("{e:#}")),
        }
    }

    // ------------------------------------------------------------ [7] Core, Autostart & Install

    fn handle_core_key(&mut self, key: KeyEvent) {
        match key.code {
            KeyCode::Esc | KeyCode::Backspace | KeyCode::Char('q') => self.screen = Screen::Main,
            KeyCode::Up | KeyCode::Char('k') => self.move_cursor(-1),
            KeyCode::Down | KeyCode::Char('j') => self.move_cursor(1),
            KeyCode::Enter | KeyCode::Char(' ') => match self.core_cursor {
                0 => self.engine.clone().install_core(),
                1 => {
                    self.engine
                        .clone()
                        .update_settings(|s| s.core_prerelease = !s.core_prerelease);
                }
                2 => self.engine.clone().check_core_update(),
                3 => {
                    if let Some(bin) = find_system_singbox(&self.engine.paths().default_core_path()) {
                        let p = bin.to_string_lossy().into_owned();
                        self.engine.clone().update_settings(|s| s.core_path = p.clone());
                        self.notify(NoticeKind::Success, format!("Using system sing-box: {p}"));
                    } else {
                        self.notify(NoticeKind::Warning, "No system sing-box found in PATH.");
                    }
                }
                4 => {
                    self.modal = Some(Modal::Input {
                        title: "Custom sing-box Path".into(),
                        prompt: "Path to sing-box binary (leave empty to use managed core):".into(),
                        value: self.engine.settings().core_path,
                        kind: InputKind::CustomCorePath,
                    });
                }
                5 => {
                    self.modal = Some(Modal::Input {
                        title: "GitHub Mirror Prefix".into(),
                        prompt: "Mirror URL prefix (e.g. https://ghfast.top/ — empty for direct):".into(),
                        value: self.engine.settings().github_mirror,
                        kind: InputKind::GithubMirror,
                    });
                }
                6 => {
                    if detect_init_system().is_none() {
                        self.notify(NoticeKind::Warning, "No supported init system detected.");
                        return;
                    }
                    let want = !is_boot_service_enabled();
                    match set_boot_service(want, self.engine.paths(), None) {
                        Ok(init) => self.notify(
                            NoticeKind::Success,
                            format!("{} boot service {}.", init.label(), if want { "enabled" } else { "disabled" }),
                        ),
                        Err(e) if e.to_string() == NEEDS_PASSWORD => {
                            self.modal = Some(Modal::Sudo {
                                action: SudoAction::ToggleBootService(want),
                                password: String::new(),
                                error: None,
                            });
                        }
                        Err(e) => self.notify(NoticeKind::Error, format!("{e:#}")),
                    }
                }
                7 => match install_self_binary(InstallTarget::UsrLocalBin, true, None) {
                    Ok(p) => self.notify(NoticeKind::Success, format!("Installed to {} (+ `bp` alias).", p.display())),
                    Err(e) if e.to_string() == NEEDS_PASSWORD => {
                        self.modal = Some(Modal::Sudo {
                            action: SudoAction::InstallUsrLocalBin,
                            password: String::new(),
                            error: None,
                        });
                    }
                    Err(_) => match install_self_binary(InstallTarget::HomeLocalBin, true, None) {
                        Ok(p) => self.notify(NoticeKind::Success, format!("Installed to {} (+ `bp` alias).", p.display())),
                        Err(e) => self.notify(NoticeKind::Error, format!("{e:#}")),
                    },
                },
                8 => self.check_or_install_self_update(),
                _ => {}
            },
            _ => {}
        }
    }

    fn check_or_install_self_update(&mut self) {
        let s = self.engine.settings();
        let proxy = self.engine.status().is_running().then_some(s.mixed_port);
        if let Some(rel) = self.latest_tui_release.clone()
            && is_newer(&rel.version)
        {
            let res = tokio::task::block_in_place(|| {
                self.engine.runtime().block_on(download_and_install(&rel, proxy))
            });
            match res {
                Ok(p) => {
                    self.self_update_status = format!("Updated to v{} (restart TUI)", rel.version);
                    self.notify(NoticeKind::Success, format!("Installed boxpilot-tui v{} to {}", rel.version, p.display()));
                }
                Err(e) => self.notify(NoticeKind::Error, format!("Update failed: {e:#}")),
            }
            return;
        }

        let res = tokio::task::block_in_place(|| {
            self.engine.runtime().block_on(check_latest(proxy, &s.github_mirror))
        });
        match res {
            Ok(Some(rel)) if is_newer(&rel.version) => {
                self.self_update_status = format!("v{} available (Enter again to install)", rel.version);
                self.latest_tui_release = Some(rel);
            }
            Ok(_) => {
                self.self_update_status = format!("v{} is up to date", env!("CARGO_PKG_VERSION"));
                self.notify(NoticeKind::Info, &self.self_update_status.clone());
            }
            Err(e) => {
                self.self_update_status = "check failed".into();
                self.notify(NoticeKind::Warning, format!("Update check: {e:#}"));
            }
        }
    }

    // ------------------------------------------------------------ [8] Settings

    fn handle_settings_key(&mut self, key: KeyEvent) {
        match key.code {
            KeyCode::Esc | KeyCode::Backspace | KeyCode::Char('q') => self.screen = Screen::Main,
            KeyCode::Up | KeyCode::Char('k') => self.move_cursor(-1),
            KeyCode::Down | KeyCode::Char('j') => self.move_cursor(1),
            KeyCode::Enter | KeyCode::Char(' ') => {
                let s = self.engine.settings();
                match self.settings_cursor {
                    0 => {
                        self.modal = Some(Modal::Input {
                            title: "Mixed Port (HTTP + SOCKS5)".into(),
                            prompt: "Port number (1024–65535):".into(),
                            value: s.mixed_port.to_string(),
                            kind: InputKind::MixedPort,
                        });
                    }
                    1 => {
                        self.modal = Some(Modal::Input {
                            title: "Linux TProxy Port".into(),
                            prompt: "Local TProxy inbound port (1024–65535):".into(),
                            value: s.tproxy_port.to_string(),
                            kind: InputKind::TproxyPort,
                        });
                    }
                    2 => {
                        self.modal = Some(Modal::Input {
                            title: "Clash Controller Port".into(),
                            prompt: "Local controller port (1024–65535):".into(),
                            value: s.clash_api_port.to_string(),
                            kind: InputKind::ClashApiPort,
                        });
                    }
                    3 => self.engine.clone().update_settings(|x| x.proxy_udp = !x.proxy_udp),
                    4 => self.engine.clone().update_settings(|x| x.block_quic = !x.block_quic),
                    5 => {
                        let idx = TunStack::ALL.iter().position(|t| *t == s.tun_stack).unwrap_or(0);
                        let next = TunStack::ALL[(idx + 1) % TunStack::ALL.len()];
                        self.engine.clone().update_settings(|x| x.tun_stack = next);
                    }
                    6 => self.engine.clone().update_settings(|x| x.tun_strict_route = !x.tun_strict_route),
                    7 => {
                        self.modal = Some(Modal::Input {
                            title: "TUN MTU".into(),
                            prompt: "MTU bytes (e.g. 9000 or 1500):".into(),
                            value: s.tun_mtu.to_string(),
                            kind: InputKind::TunMtu,
                        });
                    }
                    8 => {
                        self.modal = Some(Modal::Input {
                            title: "Remote DNS (via Proxy)".into(),
                            prompt: "DoH / DoT / DoQ / UDP server:".into(),
                            value: s.dns_remote,
                            kind: InputKind::RemoteDns,
                        });
                    }
                    9 => {
                        self.modal = Some(Modal::Input {
                            title: "Direct DNS (Domestic)".into(),
                            prompt: "DoH / DoT / UDP server:".into(),
                            value: s.dns_direct,
                            kind: InputKind::DirectDns,
                        });
                    }
                    10 => self.engine.clone().update_settings(|x| x.fake_ip = !x.fake_ip),
                    11 => self.engine.clone().update_settings(|x| x.ipv6 = !x.ipv6),
                    12 => {
                        let idx = Language::ALL.iter().position(|l| *l == s.language).unwrap_or(0);
                        let next = Language::ALL[(idx + 1) % Language::ALL.len()];
                        set_language(next);
                        self.engine.clone().update_settings(|x| {
                            x.language = next;
                            x.update_mode = UpdateMode::Off;
                        });
                    }
                    13 => {
                        self.run_wizard_next = true;
                    }
                    14 => {
                        self.modal = Some(Modal::Confirm {
                            title: "Reset BoxPilot TUI".into(),
                            prompt: "Stop sing-box and clear all settings, subscriptions, and rule-sets?".into(),
                            kind: ConfirmKind::ResetAll,
                        });
                    }
                    _ => {}
                }
            }
            _ => {}
        }
    }

    // ------------------------------------------------------------ [9] Logs

    fn handle_logs_key(&mut self, key: KeyEvent) {
        let logs = self.merged_logs();
        match key.code {
            KeyCode::Esc | KeyCode::Backspace | KeyCode::Char('q') => self.screen = Screen::Main,
            KeyCode::Up | KeyCode::Char('k') => self.move_cursor(-1),
            KeyCode::Down | KeyCode::Char('j') => self.move_cursor(1),
            KeyCode::PageUp => {
                self.log_follow = false;
                self.log_scroll = self.log_scroll.saturating_sub(15);
            }
            KeyCode::PageDown => {
                self.log_follow = false;
                self.log_scroll = (self.log_scroll + 15).min(logs.len().saturating_sub(1));
            }
            KeyCode::Char('f') => self.log_follow = !self.log_follow,
            KeyCode::Char('l') => {
                let idx = LogLevel::ALL.iter().position(|x| *x == self.log_min_level).unwrap_or(2);
                self.log_min_level = LogLevel::ALL[(idx + 1) % LogLevel::ALL.len()];
            }
            KeyCode::Char('/') => {
                self.modal = Some(Modal::Input {
                    title: "Filter Logs".into(),
                    prompt: "Search keyword (empty to clear):".into(),
                    value: self.log_search.clone(),
                    kind: InputKind::LogSearch,
                });
            }
            KeyCode::Char('y') => {
                let idx = if self.log_follow {
                    logs.len().saturating_sub(1)
                } else {
                    self.log_scroll.min(logs.len().saturating_sub(1))
                };
                if let Some((_, line)) = logs.get(idx) {
                    copy_to_clipboard(line);
                    self.notify(NoticeKind::Success, t!("msg.copied_line"));
                }
            }
            KeyCode::Char('c') => {
                self.engine.clear_logs();
                self.disk_logs.clear();
                let _ = std::fs::write(crate::host::DetachedCoreHost::log_file(self.engine.paths()), b"");
            }
            _ => {}
        }
    }

    // ------------------------------------------------------------ Modals

    fn handle_modal_key(&mut self, key: KeyEvent) {
        let Some(modal) = self.modal.take() else { return };
        match modal {
            Modal::Input { title, prompt, mut value, kind } => match key.code {
                KeyCode::Esc => {}
                KeyCode::Backspace => {
                    value.pop();
                    self.modal = Some(Modal::Input { title, prompt, value, kind });
                }
                KeyCode::Char(c) => {
                    value.push(c);
                    self.modal = Some(Modal::Input { title, prompt, value, kind });
                }
                KeyCode::Enter => self.submit_input(kind, value),
                _ => self.modal = Some(Modal::Input { title, prompt, value, kind }),
            },
            Modal::Sudo { action, mut password, .. } => match key.code {
                KeyCode::Esc => {}
                KeyCode::Backspace => {
                    password.pop();
                    self.modal = Some(Modal::Sudo { action, password, error: None });
                }
                KeyCode::Char(c) => {
                    password.push(c);
                    self.modal = Some(Modal::Sudo { action, password, error: None });
                }
                KeyCode::Enter => {
                    if let Err(e) = self.execute_sudo(&action, &password) {
                        if e.to_string() == WRONG_PASSWORD {
                            self.modal = Some(Modal::Sudo {
                                action,
                                password: String::new(),
                                error: Some("Incorrect password, try again.".into()),
                            });
                        } else {
                            self.notify(NoticeKind::Error, format!("{e:#}"));
                        }
                    }
                }
                _ => self.modal = Some(Modal::Sudo { action, password, error: None }),
            },
            Modal::Confirm { kind, .. } => match key.code {
                KeyCode::Enter | KeyCode::Char('y') | KeyCode::Char('Y') => self.submit_confirm(kind),
                KeyCode::Esc | KeyCode::Char('n') | KeyCode::Char('N') => {}
                _ => {}
            },
        }
    }

    fn submit_input(&mut self, kind: InputKind, raw: String) {
        let val = raw.trim().to_string();
        match kind {
            InputKind::AddSubUrl => {
                if !val.is_empty() {
                    let default_name = val
                        .split("://")
                        .nth(1)
                        .and_then(|s| s.split('/').next())
                        .unwrap_or("Subscription")
                        .to_string();
                    self.modal = Some(Modal::Input {
                        title: "Subscription Name".into(),
                        prompt: "Display name for this subscription:".into(),
                        value: default_name,
                        kind: InputKind::AddSubName { url: val },
                    });
                }
            }
            InputKind::AddSubName { url } => {
                let sub = Subscription {
                    name: if val.is_empty() { "Subscription".into() } else { val },
                    url,
                    interval_min: self.engine.settings().sub_default_interval_min,
                    ..Default::default()
                };
                match self.engine.clone().add_subscription(sub, None) {
                    Ok(id) => self.engine.clone().update_subscription(&id),
                    Err(e) => self.notify(NoticeKind::Error, format!("{e:#}")),
                }
            }
            InputKind::EditSubName { id } => {
                if let Some(mut sub) = self.engine.subscription(&id)
                    && !val.is_empty()
                {
                    sub.name = val;
                    let _ = self.engine.clone().save_subscription(sub, None);
                }
            }
            InputKind::EditSubFilter { id, include } => {
                if let Some(mut sub) = self.engine.subscription(&id) {
                    if include {
                        sub.include = val;
                    } else {
                        sub.exclude = val;
                    }
                    let _ = self.engine.clone().save_subscription(sub, None);
                }
            }
            InputKind::EditSubInterval { id } => {
                if let Some(mut sub) = self.engine.subscription(&id)
                    && let Ok(mins) = val.parse::<u32>()
                {
                    sub.interval_min = mins;
                    sub.auto_update = mins > 0;
                    let _ = self.engine.clone().save_subscription(sub, None);
                }
            }
            InputKind::AddLocalNodes => {
                if !val.is_empty() {
                    match self.engine.clone().add_local_nodes(&val) {
                        Ok((added, warnings)) => {
                            let extra = if warnings.is_empty() {
                                String::new()
                            } else {
                                format!(" ({} warning(s))", warnings.len())
                            };
                            self.notify(NoticeKind::Success, format!("Added {added} local node(s){extra}."));
                        }
                        Err(e) => self.notify(NoticeKind::Error, format!("{e:#}")),
                    }
                }
            }
            InputKind::AddRuleSetSource => {
                if !val.is_empty() {
                    let stem = val
                        .rsplit(['/', '\\'])
                        .next()
                        .unwrap_or("RuleSet")
                        .split(['?', '#'])
                        .next()
                        .unwrap_or("RuleSet")
                        .to_string();
                    self.modal = Some(Modal::Input {
                        title: "Rule-Set Name".into(),
                        prompt: "Display name for this rule-set:".into(),
                        value: stem,
                        kind: InputKind::AddRuleSetName { source: val },
                    });
                }
            }
            InputKind::AddRuleSetName { source } => {
                let p = RuleProvider {
                    name: if val.is_empty() { "Custom Rule-Set".into() } else { val },
                    source,
                    format: RuleFormat::Auto,
                    target: "proxy".into(),
                    enabled: true,
                    ..Default::default()
                };
                let id = self.engine.clone().save_rule_provider(p);
                self.engine.clone().update_rule_provider(&id);
            }
            InputKind::QuickCustomRule => {
                if !val.is_empty() {
                    match self.engine.clone().add_custom_rule(&val) {
                        Ok(_) => self.notify(NoticeKind::Success, format!("Added rule: {val}")),
                        Err(e) => self.notify(NoticeKind::Error, format!("{e:#}")),
                    }
                }
            }
            InputKind::NodeFilter => {
                self.node_filter = val;
                self.node_cursor = 0;
            }
            InputKind::LogSearch => {
                self.log_search = val;
                self.log_scroll = 0;
            }
            InputKind::GithubMirror => {
                self.engine.clone().update_settings(|s| s.github_mirror = val);
            }
            InputKind::CustomCorePath => {
                self.engine.clone().update_settings(|s| s.core_path = val);
            }
            InputKind::MixedPort => {
                if let Ok(port) = val.parse::<u16>()
                    && port >= 1024
                {
                    let bypass = self.engine.settings().sysproxy_bypass;
                    self.engine.clone().update_settings(|s| s.mixed_port = port);
                    let _ = write_proxy_script(self.engine.paths(), port, &bypass);
                } else {
                    self.notify(NoticeKind::Warning, "Enter a valid port (1024–65535).");
                }
            }
            InputKind::TproxyPort => {
                if let Ok(port) = val.parse::<u16>()
                    && port >= 1024
                {
                    self.engine.clone().update_settings(|s| s.tproxy_port = port);
                } else {
                    self.notify(NoticeKind::Warning, "Enter a valid port (1024–65535).");
                }
            }
            InputKind::ClashApiPort => {
                if let Ok(port) = val.parse::<u16>()
                    && port >= 1024
                {
                    self.engine.clone().update_settings(|s| s.clash_api_port = port);
                }
            }
            InputKind::TunMtu => {
                if let Ok(mtu) = val.parse::<u32>()
                    && (1280..=65535).contains(&mtu)
                {
                    self.engine.clone().update_settings(|s| s.tun_mtu = mtu);
                }
            }
            InputKind::RemoteDns => {
                if !val.is_empty() {
                    self.engine.clone().update_settings(|s| s.dns_remote = val);
                }
            }
            InputKind::DirectDns => {
                if !val.is_empty() {
                    self.engine.clone().update_settings(|s| s.dns_direct = val);
                }
            }
        }
    }

    fn execute_sudo(&mut self, action: &SudoAction, password: &str) -> Result<()> {
        let s = self.engine.settings();
        match action {
            SudoAction::GrantTun { start_after } => {
                let eng = self.engine.clone();
                let pw = password.to_string();
                tokio::task::block_in_place(|| {
                    eng.runtime().block_on(eng.grant_tun_privilege_with_password(pw))
                })?;
                self.notify(NoticeKind::Success, "Granted CAP_NET_ADMIN privilege to sing-box.");
                if *start_after {
                    self.engine.clone().start();
                }
            }
            SudoAction::PrepareTproxy { start_after } => {
                prepare_tproxy_privileges(&self.engine.core_path(), Some(password))?;
                self.notify(NoticeKind::Success, "Prepared Linux TProxy privileges.");
                if *start_after || self.engine.status().is_running() {
                    self.engine.clone().restart();
                }
            }
            SudoAction::ToggleDockerProxy(want) => {
                set_docker_proxy(*want, s.mixed_port, &s.sysproxy_bypass, Some(password))?;
                self.notify(
                    NoticeKind::Success,
                    format!("Docker daemon proxy {}.", if *want { "enabled" } else { "removed" }),
                );
            }
            SudoAction::ToggleBootService(want) => {
                let init = set_boot_service(*want, self.engine.paths(), Some(password))?;
                self.notify(
                    NoticeKind::Success,
                    format!("{} boot service {}.", init.label(), if *want { "enabled" } else { "disabled" }),
                );
            }
            SudoAction::InstallUsrLocalBin => {
                let dest = install_self_binary(InstallTarget::UsrLocalBin, true, Some(password))?;
                self.notify(NoticeKind::Success, format!("Installed to {} (+ `bp` alias).", dest.display()));
            }
        }
        Ok(())
    }

    fn submit_confirm(&mut self, kind: ConfirmKind) {
        match kind {
            ConfirmKind::DeleteSub(id) => self.engine.clone().remove_subscription(&id),
            ConfirmKind::DeleteLocalNode(idx) => {
                let _ = self.engine.clone().remove_local_node(idx);
            }
            ConfirmKind::DeleteRuleSet(id) => self.engine.clone().remove_rule_provider(&id),
            ConfirmKind::ResetAll => {
                let paths = self.engine.paths().clone();
                let s = self.engine.settings();
                stop_detached(&paths);
                let _ = set_shell_proxy_enabled(&paths, s.mixed_port, &s.sysproxy_bypass, false);
                clear_initialized(&paths);
                self.engine.reset_blocking(ResetScope::ALL);
                for extra in ["proxy.sh", "shell_proxy.enabled", "active_preset.txt"] {
                    let _ = std::fs::remove_file(paths.root.join(extra));
                }
                if !paths.default_core_path().is_file() {
                    let _ = std::fs::remove_dir_all(&paths.root);
                }
                self.should_quit = true;
            }
        }
    }
}

pub fn setup_terminal() -> io::Result<AppTerminal> {
    enable_raw_mode()?;
    let mut out = stdout();
    execute!(out, EnterAlternateScreen, EnableMouseCapture)?;
    Terminal::new(CrosstermBackend::new(out))
}

pub fn restore_terminal(terminal: &mut AppTerminal) -> io::Result<()> {
    let _ = disable_raw_mode();
    let _ = execute!(terminal.backend_mut(), LeaveAlternateScreen, DisableMouseCapture);
    let _ = terminal.show_cursor();
    Ok(())
}

/// Suspends the TUI, launches `$VISUAL` / `$EDITOR` (falling back to `vim`, `vi`, or `nano`),
/// then restores the alternate screen and reloads `CustomRule.list`.
pub fn edit_file_in_editor(terminal: &mut AppTerminal, engine: &Arc<Engine>, path: &Path) -> Result<()> {
    if !path.exists() {
        let header = "# CustomRule.list — one `TYPE,VALUE,TARGET` per line\n\
                      # Examples:\n\
                      #   DOMAIN-SUFFIX,docker.io,proxy\n\
                      #   DOMAIN,internal.company.cn,direct\n\
                      #   IP-CIDR,10.8.0.0/16,direct\n\n";
        let _ = std::fs::write(path, header);
    }

    disable_raw_mode()?;
    execute!(terminal.backend_mut(), LeaveAlternateScreen, DisableMouseCapture)?;
    terminal.show_cursor()?;

    let editor = std::env::var("VISUAL")
        .ok()
        .filter(|s| !s.trim().is_empty())
        .or_else(|| std::env::var("EDITOR").ok().filter(|s| !s.trim().is_empty()));

    let status = if let Some(ed) = editor {
        let mut parts = ed.split_whitespace();
        let bin = parts.next().unwrap_or("vi");
        Command::new(bin).args(parts).arg(path).status()
    } else {
        ["vim", "nvim", "nano", "vi"]
            .iter()
            .find_map(|bin| Command::new(bin).arg(path).status().ok())
            .ok_or_else(|| io::Error::new(io::ErrorKind::NotFound, "no terminal editor found (set $EDITOR)"))
    };

    enable_raw_mode()?;
    execute!(terminal.backend_mut(), EnterAlternateScreen, EnableMouseCapture)?;
    terminal.clear()?;

    status?;
    if let Ok(text) = std::fs::read_to_string(path) {
        engine.clone().set_custom_rules(text)?;
    }
    Ok(())
}

pub fn run_interactive(
    engine: Arc<Engine>,
    events: UnboundedReceiver<EngineEvent>,
    need_wizard: bool,
    skip_wizard: bool,
) -> Result<()> {
    install_signal_handlers();
    let mut terminal = setup_terminal()?;
    let run_res = (|| -> Result<()> {
        if need_wizard && !skip_wizard {
            let mut wiz = wizard::Wizard::new(engine.clone());
            wiz.run(&mut terminal)?;
        }

        let mut app = App::new(engine.clone(), events);
        while !app.should_quit && !TERM_SIGNALLED.load(Ordering::Relaxed) {
            app.drain_engine_events();
            if app.run_wizard_next {
                app.run_wizard_next = false;
                let mut wiz = wizard::Wizard::new(engine.clone());
                wiz.run(&mut terminal)?;
                continue;
            }
            if let Some(path) = app.pending_editor.take() {
                match edit_file_in_editor(&mut terminal, &engine, &path) {
                    Ok(()) => app.notify(NoticeKind::Success, "Saved CustomRule.list and queued reload."),
                    Err(e) => app.notify(NoticeKind::Error, format!("Editor: {e:#}")),
                }
            }
            terminal.draw(|f| render::draw(f, &app))?;
            if event::poll(Duration::from_millis(80))? {
                let ev = event::read()?;
                app.handle_term_event(ev);
            }
        }
        if app.stop_on_quit {
            engine.shutdown_blocking();
            let _ = crate::cli::force_stop_all(engine.paths());
        }
        Ok(())
    })();

    let restore_res = restore_terminal(&mut terminal);
    run_res.and(restore_res.map_err(Into::into))
}

/// CI headless smoke test: renders every TUI screen into an in-memory `TestBackend`
/// without requiring a controlling TTY.
pub fn run_headless_smoke_test(
    engine: Arc<Engine>,
    events: UnboundedReceiver<EngineEvent>,
) -> Result<()> {
    use ratatui::backend::TestBackend;
    for width in [80, 108, 140] {
        let backend = TestBackend::new(width, 32);
        let mut term = Terminal::new(backend)?;
        let mut app = App::new(engine.clone(), events_dummy());
        for screen in [
            Screen::Main,
            Screen::Nodes,
            Screen::Subs,
            Screen::LocalNodes,
            Screen::Rules,
            Screen::Intake,
            Screen::CoreService,
            Screen::Settings,
            Screen::Logs,
        ] {
            app.screen = screen;
            term.draw(|f| render::draw(f, &app))?;
        }
    }
    drop(events);
    println!("tui smoke test: rendered all 9 screens cleanly across 80/108/140 columns");
    Ok(())
}

fn events_dummy() -> UnboundedReceiver<EngineEvent> {
    tokio::sync::mpsc::unbounded_channel().1
}

pub fn active_preset_label(engine: &Engine) -> &'static str {
    match active_preset(engine) {
        TuiRulePreset::ServerDevOps => t!("preset.server"),
        TuiRulePreset::Daily => t!("preset.daily"),
        TuiRulePreset::CustomOnly => t!("preset.custom"),
    }
}

pub fn active_fallback_short(engine: &Engine) -> &'static str {
    match FallbackPolicy::from_settings(&engine.settings()) {
        FallbackPolicy::BypassCn => t!("fallback.bypass_cn.short"),
        FallbackPolicy::DirectOnly => t!("fallback.direct.short"),
        FallbackPolicy::ProxyAll => t!("fallback.proxy.short"),
    }
}

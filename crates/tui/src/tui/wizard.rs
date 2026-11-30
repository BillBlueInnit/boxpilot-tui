//! Interactive 6-step First-Run Setup Wizard built into the standalone binary:
//! 1. Language
//! 2. PATH & `bp` alias
//! 3. `sing-box` Core (stable or 1.15-alpha pre-release + GitHub mirror)
//! 4. Routing Preset & Unified Fallback Policy (coexisting cleanly)
//! 5. Transparent Proxy Mode (`Linux TProxy` default on Linux / `TUN` / `Off`) + Shell/Docker/Autostart
//! 6. Import Subscription or Share Link

use std::sync::Arc;
use std::time::Duration;

use anyhow::Result;
use boxpilot_core::model::{Language, Subscription};
use boxpilot_core::sys::{NEEDS_PASSWORD, WRONG_PASSWORD};
use boxpilot_core::{CoreDownloadState, Engine};
use crossterm::event::{self, Event as TermEvent, KeyCode, KeyEvent, KeyEventKind};
use ratatui::{
    Frame,
    layout::{Alignment, Constraint, Direction, Layout, Rect},
    style::{Color, Modifier, Style},
    text::{Line, Span},
    widgets::{Block, Borders, Clear, Gauge, List, ListItem, Paragraph, Wrap},
};

use crate::i18n::set_language;
use crate::paths::{find_system_singbox, mark_initialized};
use crate::server::{
    DockerProxyState, FallbackPolicy, InstallTarget, TuiRulePreset, apply_tui_preset,
    detect_init_system, docker_proxy_state, install_self_binary, is_installed_in_path,
    set_boot_service, set_docker_proxy, set_shell_proxy_enabled,
};
use crate::t;
use crate::tproxy::{TransparentMode, is_tproxy_supported, prepare_tproxy_privileges};
use crate::tui::AppTerminal;
use crate::tui::render::styled_hint_lines;

#[derive(Clone, Copy, PartialEq, Eq)]
enum Step {
    Language,
    InstallPath,
    Core,
    Routing,
    Intake,
    ImportSub,
}

#[derive(Clone)]
enum PendingSudo {
    InstallUsrLocal,
    TproxyGrant,
    TunGrant,
    DockerProxy,
    BootService,
}

pub struct Wizard {
    engine: Arc<Engine>,
    step: Step,
    cursor: usize,
    preset: TuiRulePreset,
    fallback: FallbackPolicy,
    tp_mode: TransparentMode,
    opt_shell_proxy: bool,
    opt_docker_proxy: bool,
    opt_boot: bool,
    mirror_editing: bool,
    mirror_input: String,
    sub_input: String,
    status_msg: Option<(bool, String)>,
    sudo_modal: Option<(PendingSudo, String, Option<String>)>,
    finished: bool,
}

impl Wizard {
    pub fn new(engine: Arc<Engine>) -> Self {
        let s = engine.settings();
        let tp_mode = if s.tun_enabled {
            TransparentMode::Tun
        } else if s.tproxy_enabled && is_tproxy_supported() {
            TransparentMode::Tproxy
        } else {
            TransparentMode::default_for_platform()
        };
        Self {
            mirror_input: s.github_mirror.clone(),
            preset: TuiRulePreset::ServerDevOps,
            fallback: FallbackPolicy::BypassCn,
            tp_mode,
            opt_shell_proxy: true,
            opt_docker_proxy: false,
            opt_boot: false,
            engine,
            step: Step::Language,
            cursor: 0,
            mirror_editing: false,
            sub_input: String::new(),
            status_msg: None,
            sudo_modal: None,
            finished: false,
        }
    }

    pub fn run(&mut self, terminal: &mut AppTerminal) -> Result<()> {
        while !self.finished && !crate::tui::TERM_SIGNALLED.load(std::sync::atomic::Ordering::Relaxed) {
            terminal.draw(|f| self.draw(f))?;
            if event::poll(Duration::from_millis(80))? {
                if let TermEvent::Key(key) = event::read()? {
                    if key.kind == KeyEventKind::Press {
                        self.on_key(key);
                    }
                }
            }
        }
        if !crate::tui::TERM_SIGNALLED.load(std::sync::atomic::Ordering::Relaxed) {
            mark_initialized(self.engine.paths());
        }
        Ok(())
    }

    fn set_step(&mut self, step: Step) {
        self.step = step;
        self.cursor = 0;
        self.mirror_editing = false;
        self.status_msg = None;
    }

    fn on_key(&mut self, key: KeyEvent) {
        if self.sudo_modal.is_some() {
            self.on_sudo_key(key);
            return;
        }
        if self.mirror_editing {
            match key.code {
                KeyCode::Esc => self.mirror_editing = false,
                KeyCode::Enter => {
                    let m = self.mirror_input.trim().to_string();
                    self.engine.clone().update_settings(|s| s.github_mirror = m);
                    self.mirror_editing = false;
                    self.status_msg = Some((true, "GitHub mirror saved.".into()));
                }
                KeyCode::Backspace => {
                    self.mirror_input.pop();
                }
                KeyCode::Char(c) => self.mirror_input.push(c),
                _ => {}
            }
            return;
        }

        if self.step == Step::ImportSub {
            match key.code {
                KeyCode::Esc => {
                    self.finish_wizard();
                }
                KeyCode::Backspace if self.sub_input.is_empty() => {
                    self.set_step(Step::Intake);
                }
                KeyCode::Backspace => {
                    self.sub_input.pop();
                }
                KeyCode::Enter => {
                    self.submit_import_and_finish();
                }
                KeyCode::Char(c) => {
                    self.sub_input.push(c);
                }
                _ => {}
            }
            return;
        }

        match key.code {
            KeyCode::Esc => {
                self.finished = true;
            }
            KeyCode::Backspace => match self.step {
                Step::Language => {}
                Step::InstallPath => self.set_step(Step::Language),
                Step::Core => {
                    let prev = if is_installed_in_path() { Step::Language } else { Step::InstallPath };
                    self.set_step(prev);
                }
                Step::Routing => self.set_step(Step::Core),
                Step::Intake => self.set_step(Step::Routing),
                Step::ImportSub => self.set_step(Step::Intake),
            },
            KeyCode::Up | KeyCode::Char('k') => {
                self.cursor = self.cursor.saturating_sub(1);
            }
            KeyCode::Down | KeyCode::Char('j') => {
                let max = self.item_count().saturating_sub(1);
                if self.cursor < max {
                    self.cursor += 1;
                }
            }
            KeyCode::Char(' ') => match self.step {
                Step::Core if self.cursor == 1 => {
                    self.engine
                        .clone()
                        .update_settings(|s| s.core_prerelease = !s.core_prerelease);
                }
                Step::Routing => self.activate_routing_row(false),
                Step::Intake => self.activate_intake_row(false),
                _ => {}
            },
            KeyCode::Enter => match self.step {
                Step::Language => {
                    let chosen = Language::ALL[self.cursor.min(Language::ALL.len() - 1)];
                    set_language(chosen);
                    self.engine.clone().update_settings(|s| s.language = chosen);
                    let next = if is_installed_in_path() { Step::Core } else { Step::InstallPath };
                    self.set_step(next);
                }
                Step::InstallPath => match self.cursor {
                    0 => match install_self_binary(InstallTarget::UsrLocalBin, true, None) {
                        Ok(dest) => {
                            self.status_msg = Some((true, format!("Installed to {} (+ bp)", dest.display())));
                            self.set_step(Step::Core);
                        }
                        Err(e) if e.to_string() == NEEDS_PASSWORD => {
                            self.sudo_modal = Some((PendingSudo::InstallUsrLocal, String::new(), None));
                        }
                        Err(e) => self.status_msg = Some((false, format!("{e:#}"))),
                    },
                    1 => match install_self_binary(InstallTarget::HomeLocalBin, true, None) {
                        Ok(dest) => {
                            self.status_msg = Some((true, format!("Installed to {} (+ bp)", dest.display())));
                            self.set_step(Step::Core);
                        }
                        Err(e) => self.status_msg = Some((false, format!("{e:#}"))),
                    },
                    _ => self.set_step(Step::Core),
                },
                Step::Core => self.activate_core_row(),
                Step::Routing => self.activate_routing_row(true),
                Step::Intake => self.activate_intake_row(true),
                Step::ImportSub => {}
            },
            _ => {}
        }

        if self.step == Step::Language {
            let chosen = Language::ALL[self.cursor.min(Language::ALL.len() - 1)];
            set_language(chosen);
        }
    }

    fn on_sudo_key(&mut self, key: KeyEvent) {
        let Some((action, mut pw, _)) = self.sudo_modal.take() else { return };
        match key.code {
            KeyCode::Esc => {}
            KeyCode::Backspace => {
                pw.pop();
                self.sudo_modal = Some((action, pw, None));
            }
            KeyCode::Char(c) => {
                pw.push(c);
                self.sudo_modal = Some((action, pw, None));
            }
            KeyCode::Enter => {
                let res = self.run_sudo_action(&action, &pw);
                match res {
                    Ok(()) => match action {
                        PendingSudo::InstallUsrLocal => self.set_step(Step::Core),
                        PendingSudo::TproxyGrant
                        | PendingSudo::TunGrant
                        | PendingSudo::DockerProxy
                        | PendingSudo::BootService => {
                            // Continue applying any remaining Step 5 tasks now that sudo is cached
                            self.apply_step5();
                            if self.sudo_modal.is_none() {
                                self.set_step(Step::ImportSub);
                            }
                        }
                    },
                    Err(e) if e.to_string() == WRONG_PASSWORD => {
                        self.sudo_modal = Some((action, String::new(), Some("Incorrect password, try again.".into())));
                    }
                    Err(e) => {
                        self.status_msg = Some((false, format!("{e:#}")));
                    }
                }
            }
            _ => {
                self.sudo_modal = Some((action, pw, None));
            }
        }
    }

    fn run_sudo_action(&mut self, action: &PendingSudo, pw: &str) -> Result<()> {
        let s = self.engine.settings();
        match action {
            PendingSudo::InstallUsrLocal => {
                install_self_binary(InstallTarget::UsrLocalBin, true, Some(pw))?;
            }
            PendingSudo::TproxyGrant => {
                prepare_tproxy_privileges(&self.engine.core_path(), Some(pw))?;
            }
            PendingSudo::TunGrant => {
                let eng = self.engine.clone();
                let pass = pw.to_string();
                tokio::task::block_in_place(|| {
                    eng.runtime().block_on(eng.grant_tun_privilege_with_password(pass))
                })?;
            }
            PendingSudo::DockerProxy => {
                set_docker_proxy(true, s.mixed_port, &s.sysproxy_bypass, Some(pw))?;
            }
            PendingSudo::BootService => {
                set_boot_service(true, self.engine.paths(), Some(pw))?;
            }
        }
        Ok(())
    }

    fn item_count(&self) -> usize {
        match self.step {
            Step::Language => Language::ALL.len(),
            Step::InstallPath => 3,
            Step::Core => 4,
            Step::Routing => 7,
            Step::Intake => 7,
            Step::ImportSub => 1,
        }
    }

    fn activate_core_row(&mut self) {
        if self.engine.core_installed() {
            match self.cursor {
                0 => self.set_step(Step::Routing),
                1 => {
                    self.engine
                        .clone()
                        .update_settings(|s| s.core_prerelease = !s.core_prerelease);
                }
                2 => self.mirror_editing = true,
                _ => self.engine.clone().install_core(),
            }
        } else {
            match self.cursor {
                0 => self.engine.clone().install_core(),
                1 => {
                    self.engine
                        .clone()
                        .update_settings(|s| s.core_prerelease = !s.core_prerelease);
                }
                2 => self.mirror_editing = true,
                _ => self.set_step(Step::Routing),
            }
        }
    }

    fn activate_routing_row(&mut self, enter_pressed: bool) {
        match self.cursor {
            0 => self.preset = TuiRulePreset::ServerDevOps,
            1 => self.preset = TuiRulePreset::Daily,
            2 => self.preset = TuiRulePreset::CustomOnly,
            3 => self.fallback = FallbackPolicy::BypassCn,
            4 => self.fallback = FallbackPolicy::DirectOnly,
            5 => self.fallback = FallbackPolicy::ProxyAll,
            6 if enter_pressed => {
                let _ = apply_tui_preset(&self.engine, self.preset, Some(self.fallback));
                self.set_step(Step::Intake);
            }
            _ => {}
        }
    }

    fn activate_intake_row(&mut self, enter_pressed: bool) {
        match self.cursor {
            0 => {
                if is_tproxy_supported() {
                    self.tp_mode = TransparentMode::Tproxy;
                }
            }
            1 => self.tp_mode = TransparentMode::Tun,
            2 => self.tp_mode = TransparentMode::Off,
            3 => self.opt_shell_proxy = !self.opt_shell_proxy,
            4 => {
                if docker_proxy_state() != DockerProxyState::Unavailable {
                    self.opt_docker_proxy = !self.opt_docker_proxy;
                }
            }
            5 => {
                if detect_init_system().is_some() {
                    self.opt_boot = !self.opt_boot;
                }
            }
            6 if enter_pressed => {
                self.apply_step5();
                if self.sudo_modal.is_none() {
                    self.set_step(Step::ImportSub);
                }
            }
            _ => {}
        }
    }

    fn apply_step5(&mut self) {
        let s = self.engine.settings();
        let _ = set_shell_proxy_enabled(
            self.engine.paths(),
            s.mixed_port,
            &s.sysproxy_bypass,
            self.opt_shell_proxy,
        );
        self.engine.clone().update_settings(|st| {
            st.tproxy_enabled = self.tp_mode == TransparentMode::Tproxy && is_tproxy_supported();
            st.tun_enabled = self.tp_mode == TransparentMode::Tun;
            st.system_proxy = false;
            st.launch_at_login = false;
            st.update_mode = boxpilot_core::model::UpdateMode::Off;
        });

        if self.tp_mode == TransparentMode::Tproxy && is_tproxy_supported() && !boxpilot_core::sys::is_elevated() {
            if let Err(e) = prepare_tproxy_privileges(&self.engine.core_path(), None) {
                if e.to_string() == NEEDS_PASSWORD {
                    self.sudo_modal = Some((PendingSudo::TproxyGrant, String::new(), None));
                    return;
                }
                self.status_msg = Some((false, format!("TProxy privilege: {e:#}")));
            }
        }

        if self.tp_mode == TransparentMode::Tun && self.engine.core_installed() && !self.engine.tun_permitted() {
            let eng = self.engine.clone();
            let res = tokio::task::block_in_place(|| eng.runtime().block_on(eng.grant_tun_privilege()));
            if let Err(e) = res {
                if e.to_string() == NEEDS_PASSWORD {
                    self.sudo_modal = Some((PendingSudo::TunGrant, String::new(), None));
                    return;
                }
                self.status_msg = Some((false, format!("TUN privilege: {e:#}")));
            }
        }

        if self.opt_docker_proxy && docker_proxy_state() != DockerProxyState::Unavailable {
            if let Err(e) = set_docker_proxy(true, s.mixed_port, &s.sysproxy_bypass, None) {
                if e.to_string() == NEEDS_PASSWORD {
                    self.sudo_modal = Some((PendingSudo::DockerProxy, String::new(), None));
                    return;
                }
                self.status_msg = Some((false, format!("Docker proxy: {e:#}")));
            }
        }

        if self.opt_boot && detect_init_system().is_some() {
            if let Err(e) = set_boot_service(true, self.engine.paths(), None) {
                if e.to_string() == NEEDS_PASSWORD {
                    self.sudo_modal = Some((PendingSudo::BootService, String::new(), None));
                    return;
                }
                self.status_msg = Some((false, format!("Boot service: {e:#}")));
            }
        }
    }

    fn submit_import_and_finish(&mut self) {
        let raw = self.sub_input.trim().to_string();
        if !raw.is_empty() {
            if raw.starts_with("http://") || raw.starts_with("https://") {
                let sub = Subscription {
                    name: "Default".into(),
                    url: raw,
                    interval_min: self.engine.settings().sub_default_interval_min,
                    ..Default::default()
                };
                if let Ok(id) = self.engine.clone().add_subscription(sub, None) {
                    self.engine.clone().update_subscription(&id);
                    let deadline = std::time::Instant::now() + Duration::from_secs(6);
                    while self.engine.is_updating(&id) && std::time::Instant::now() < deadline {
                        std::thread::sleep(Duration::from_millis(120));
                    }
                }
            } else {
                let _ = self.engine.clone().add_local_nodes(&raw);
            }
        }
        self.finish_wizard();
    }

    fn finish_wizard(&mut self) {
        if self.engine.core_installed() && self.engine.total_nodes() > 0 && !self.engine.status().is_running() {
            self.engine.clone().start();
        }
        self.finished = true;
    }

    fn draw(&self, frame: &mut Frame) {
        let area = centered_rect(94, 24, frame.area());
        frame.render_widget(Clear, area);
        let block = Block::default()
            .borders(Borders::ALL)
            .border_style(Style::default().fg(Color::Cyan))
            .title(Span::styled(
                format!(" {} ", t!("wiz.title")),
                Style::default().fg(Color::Cyan).add_modifier(Modifier::BOLD),
            ));
        let inner = block.inner(area);
        frame.render_widget(block, area);

        let hint_lines = styled_hint_lines(t!("wiz.hint"), inner.width.saturating_sub(2));
        let hint_h = hint_lines.len().max(1) as u16;

        let chunks = Layout::default()
            .direction(Direction::Vertical)
            .margin(1)
            .constraints([
                Constraint::Length(2),
                Constraint::Min(8),
                Constraint::Length(1),
                Constraint::Length(hint_h),
            ])
            .split(inner);

        let step_title = match self.step {
            Step::Language => t!("wiz.step1"),
            Step::InstallPath => t!("wiz.step2"),
            Step::Core => t!("wiz.step3"),
            Step::Routing => t!("wiz.step4"),
            Step::Intake => t!("wiz.step5"),
            Step::ImportSub => t!("wiz.step6"),
        };
        frame.render_widget(
            Paragraph::new(Line::from(Span::styled(
                step_title,
                Style::default().fg(Color::Yellow).add_modifier(Modifier::BOLD),
            ))),
            chunks[0],
        );

        match self.step {
            Step::Language => {
                let items: Vec<ListItem> = Language::ALL
                    .iter()
                    .enumerate()
                    .map(|(i, l)| selectable_row(i == self.cursor, l.native_name().to_string()))
                    .collect();
                frame.render_widget(List::new(items), chunks[1]);
            }
            Step::InstallPath => {
                let exe = std::env::current_exe()
                    .map(|p| p.display().to_string())
                    .unwrap_or_else(|_| "./boxpilot-tui".into());
                let sub = Layout::default()
                    .direction(Direction::Vertical)
                    .constraints([Constraint::Length(2), Constraint::Min(4)])
                    .split(chunks[1]);
                frame.render_widget(
                    Paragraph::new(t!("wiz.step2.cur", exe)).style(Style::default().fg(Color::Indexed(250))),
                    sub[0],
                );
                let labels = [t!("wiz.step2.usr"), t!("wiz.step2.home"), t!("wiz.step2.skip")];
                let items: Vec<ListItem> = labels
                    .iter()
                    .enumerate()
                    .map(|(i, s)| selectable_row(i == self.cursor, (*s).to_string()))
                    .collect();
                frame.render_widget(List::new(items), sub[1]);
            }
            Step::Core => {
                if !self.engine.core_installed()
                    && let Some(sys_bin) = find_system_singbox(&self.engine.paths().default_core_path())
                {
                    let p = sys_bin.to_string_lossy().into_owned();
                    self.engine.clone().update_settings(|s| s.core_path = p);
                }
                let installed = self.engine.core_installed();
                let s = self.engine.settings();
                let ver = self
                    .engine
                    .core_version()
                    .map(|v| format!("v{v}"))
                    .unwrap_or_else(|| "detected".into());
                let core_line = if installed {
                    format!("✓ sing-box ({ver}) -> {}", self.engine.core_path().display())
                } else {
                    format!("○ sing-box {}", t!("hdr.core_missing"))
                };
                let dl = self.engine.download_state();
                let sub = Layout::default()
                    .direction(Direction::Vertical)
                    .constraints([Constraint::Length(2), Constraint::Length(2), Constraint::Min(4)])
                    .split(chunks[1]);
                frame.render_widget(
                    Paragraph::new(core_line).style(Style::default().fg(if installed {
                        Color::Green
                    } else {
                        Color::Yellow
                    })),
                    sub[0],
                );
                match &dl {
                    CoreDownloadState::Downloading { done, total } if *total > 0 => {
                        let pct = ((*done as f64 / *total as f64) * 100.0).clamp(0.0, 100.0) as u16;
                        frame.render_widget(
                            Gauge::default()
                                .gauge_style(Style::default().fg(Color::Cyan))
                                .percent(pct)
                                .label(t!("wiz.step3.downloading", pct)),
                            sub[1],
                        );
                    }
                    CoreDownloadState::Checking | CoreDownloadState::Installing => {
                        frame.render_widget(
                            Paragraph::new(t!("wiz.step3.working")).style(Style::default().fg(Color::Cyan)),
                            sub[1],
                        );
                    }
                    CoreDownloadState::Failed(err) => {
                        frame.render_widget(
                            Paragraph::new(format!("Error: {err}")).style(Style::default().fg(Color::Red)),
                            sub[1],
                        );
                    }
                    CoreDownloadState::UpToDate(v) => {
                        frame.render_widget(
                            Paragraph::new(t!("wiz.step3.ready", v)).style(Style::default().fg(Color::Green)),
                            sub[1],
                        );
                    }
                    _ => {
                        let mirror_disp = if self.mirror_editing {
                            t!("wiz.step3.mirror_edit", self.mirror_input)
                        } else if self.mirror_input.is_empty() {
                            t!("wiz.step3.mirror_cur", t!("core.direct"))
                        } else {
                            t!("wiz.step3.mirror_cur", self.mirror_input)
                        };
                        frame.render_widget(
                            Paragraph::new(mirror_disp).style(Style::default().fg(Color::Indexed(250))),
                            sub[1],
                        );
                    }
                }
                let pre_chk = if s.core_prerelease { "[✓]" } else { "[ ]" };
                let rows = if installed {
                    vec![
                        t!("wiz.step3.continue").to_string(),
                        format!("{pre_chk} {}", t!("wiz.step3.prerelease")),
                        t!("wiz.step3.mirror").to_string(),
                        t!("wiz.step3.download").to_string(),
                    ]
                } else {
                    vec![
                        t!("wiz.step3.download").to_string(),
                        format!("{pre_chk} {}", t!("wiz.step3.prerelease")),
                        t!("wiz.step3.mirror").to_string(),
                        t!("wiz.step3.skip").to_string(),
                    ]
                };
                let items: Vec<ListItem> = rows
                    .into_iter()
                    .enumerate()
                    .map(|(i, s)| selectable_row(i == self.cursor, s))
                    .collect();
                frame.render_widget(List::new(items), sub[2]);
            }
            Step::Routing => {
                let radio = |on: bool| if on { "(●)" } else { "( )" };
                let mut items = Vec::new();
                items.push(section_header(t!("rules.sec.preset")));
                let r0 = format!("{} {} — {}", radio(self.preset == TuiRulePreset::ServerDevOps), t!("preset.server"), t!("preset.server.desc"));
                let r1 = format!("{} {} — {}", radio(self.preset == TuiRulePreset::Daily), t!("preset.daily"), t!("preset.daily.desc"));
                let r2 = format!("{} {} — {}", radio(self.preset == TuiRulePreset::CustomOnly), t!("preset.custom"), t!("preset.custom.desc"));
                items.push(selectable_row(self.cursor == 0, r0));
                items.push(selectable_row(self.cursor == 1, r1));
                items.push(selectable_row(self.cursor == 2, r2));

                items.push(section_header(t!("rules.sec.fallback")));
                let f0 = format!("{} {}", radio(self.fallback == FallbackPolicy::BypassCn), t!("fallback.bypass_cn"));
                let f1 = format!("{} {}", radio(self.fallback == FallbackPolicy::DirectOnly), t!("fallback.direct"));
                let f2 = format!("{} {}", radio(self.fallback == FallbackPolicy::ProxyAll), t!("fallback.proxy"));
                items.push(selectable_row(self.cursor == 3, f0));
                items.push(selectable_row(self.cursor == 4, f1));
                items.push(selectable_row(self.cursor == 5, f2));

                items.push(ListItem::new(Line::from("")));
                items.push(selectable_row(self.cursor == 6, t!("wiz.step4.next").to_string()));
                frame.render_widget(List::new(items), chunks[1]);
            }
            Step::Intake => {
                let docker_avail = docker_proxy_state() != DockerProxyState::Unavailable;
                let init_sys = detect_init_system();
                let init_name = init_sys.map(|i| i.label()).unwrap_or(t!("status.na"));
                let tproxy_ok = is_tproxy_supported();
                let radio = |on: bool, avail: bool| {
                    if !avail {
                        "(-)"
                    } else if on {
                        "(●)"
                    } else {
                        "( )"
                    }
                };
                let check = |on: bool, avail: bool| {
                    if !avail {
                        "[-]"
                    } else if on {
                        "[✓]"
                    } else {
                        "[ ]"
                    }
                };

                let mut items = Vec::new();
                items.push(section_header(t!("intake.sec.tp")));
                items.push(selectable_row(
                    self.cursor == 0,
                    format!("{} {}", radio(self.tp_mode == TransparentMode::Tproxy, tproxy_ok), t!("wiz.step5.tp_tproxy")),
                ));
                items.push(selectable_row(
                    self.cursor == 1,
                    format!("{} {}", radio(self.tp_mode == TransparentMode::Tun, true), t!("wiz.step5.tp_tun")),
                ));
                items.push(selectable_row(
                    self.cursor == 2,
                    format!("{} {}", radio(self.tp_mode == TransparentMode::Off, true), t!("wiz.step5.tp_off")),
                ));

                items.push(section_header(t!("intake.sec.env")));
                items.push(selectable_row(
                    self.cursor == 3,
                    format!("{} {}", check(self.opt_shell_proxy, true), t!("wiz.step5.shell")),
                ));
                items.push(selectable_row(
                    self.cursor == 4,
                    format!("{} {}", check(self.opt_docker_proxy, docker_avail), t!("wiz.step5.docker")),
                ));
                items.push(selectable_row(
                    self.cursor == 5,
                    format!("{} {}", check(self.opt_boot, init_sys.is_some()), t!("wiz.step5.boot", init_name)),
                ));
                items.push(ListItem::new(Line::from("")));
                items.push(selectable_row(self.cursor == 6, t!("wiz.step5.next").to_string()));
                frame.render_widget(List::new(items), chunks[1]);
            }
            Step::ImportSub => {
                let sub = Layout::default()
                    .direction(Direction::Vertical)
                    .constraints([Constraint::Length(3), Constraint::Length(3), Constraint::Min(1)])
                    .split(chunks[1]);
                frame.render_widget(
                    Paragraph::new(t!("wiz.step6.desc"))
                        .wrap(Wrap { trim: true })
                        .style(Style::default().fg(Color::Indexed(252))),
                    sub[0],
                );
                let input_box = Paragraph::new(format!("{}▌", self.sub_input))
                    .block(Block::default().borders(Borders::ALL).title(" URL / Share Link "))
                    .style(Style::default().fg(Color::White));
                frame.render_widget(input_box, sub[1]);
            }
        }

        if let Some((ok, msg)) = &self.status_msg {
            frame.render_widget(
                Paragraph::new(msg.as_str()).style(Style::default().fg(if *ok { Color::Green } else { Color::Red })),
                chunks[2],
            );
        }

        frame.render_widget(
            Paragraph::new(hint_lines).alignment(Alignment::Center),
            chunks[3],
        );

        if let Some((_, pw, err)) = &self.sudo_modal {
            draw_password_modal(frame, pw, err.as_deref());
        }
    }
}

fn section_header(text: &str) -> ListItem<'static> {
    ListItem::new(Line::from(Span::styled(
        format!("  {text}"),
        Style::default().fg(Color::LightBlue).add_modifier(Modifier::BOLD),
    )))
}

fn selectable_row(selected: bool, text: String) -> ListItem<'static> {
    let prefix = if selected { "▸ " } else { "  " };
    let style = if selected {
        Style::default().fg(Color::Black).bg(Color::Cyan).add_modifier(Modifier::BOLD)
    } else {
        Style::default().fg(Color::White)
    };
    ListItem::new(Line::from(Span::styled(format!("{prefix}{text}"), style)))
}

pub fn draw_password_modal(frame: &mut Frame, pw: &str, err: Option<&str>) {
    let area = centered_rect(56, 8, frame.area());
    frame.render_widget(Clear, area);
    let block = Block::default()
        .borders(Borders::ALL)
        .border_style(Style::default().fg(Color::Yellow))
        .title(format!(" {} ", t!("prompt.sudo")));
    let inner = block.inner(area);
    frame.render_widget(block, area);
    let masked = "*".repeat(pw.chars().count());
    let mut lines = vec![
        Line::from(""),
        Line::from(Span::styled(
            format!("  {}: {masked}▌", t!("prompt.password_field")),
            Style::default().fg(Color::White).add_modifier(Modifier::BOLD),
        )),
    ];
    if let Some(e) = err {
        lines.push(Line::from(Span::styled(format!("  {e}"), Style::default().fg(Color::Red))));
    } else {
        lines.push(Line::from(vec![
            Span::raw("  "),
            Span::styled("[Enter]", Style::default().fg(Color::LightCyan).add_modifier(Modifier::BOLD)),
            Span::styled(format!(" {}   ", t!("btn.submit")), Style::default().fg(Color::Indexed(252))),
            Span::styled("[Esc]", Style::default().fg(Color::LightCyan).add_modifier(Modifier::BOLD)),
            Span::styled(format!(" {}", t!("btn.cancel")), Style::default().fg(Color::Indexed(252))),
        ]));
    }
    frame.render_widget(Paragraph::new(lines), inner);
}

pub fn centered_rect(width: u16, height: u16, r: Rect) -> Rect {
    let w = width.min(r.width.saturating_sub(2)).max(24);
    let h = height.min(r.height.saturating_sub(2)).max(8);
    let x = r.x + (r.width.saturating_sub(w)) / 2;
    let y = r.y + (r.height.saturating_sub(h)) / 2;
    Rect { x, y, width: w, height: h }
}

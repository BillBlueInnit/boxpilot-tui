//! Interactive First-Run Setup Wizard built into the standalone binary.
//! Replaces external `install.sh` scripts with a 5-step guided setup.

use std::sync::Arc;
use std::time::Duration;

use anyhow::Result;
use boxpilot_core::{CoreDownloadState, Engine};
use boxpilot_core::model::{Language, Subscription};
use boxpilot_core::sys::{NEEDS_PASSWORD, WRONG_PASSWORD};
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
    DockerProxyState, InstallTarget, TuiRulePreset, apply_tui_preset, detect_init_system,
    docker_proxy_state, install_self_binary, is_installed_in_path, set_boot_service,
    set_docker_proxy, set_shell_proxy_enabled,
};
use crate::t;
use crate::tui::AppTerminal;

#[derive(Clone, Copy, PartialEq, Eq)]
enum Step {
    Language,
    InstallPath,
    Core,
    Intake,
    ImportSub,
}

#[derive(Clone)]
enum PendingSudo {
    InstallUsrLocal,
    DockerProxy,
    BootService,
    TunGrant,
}

pub struct Wizard {
    engine: Arc<Engine>,
    step: Step,
    cursor: usize,
    preset: TuiRulePreset,
    opt_shell_proxy: bool,
    opt_docker_proxy: bool,
    opt_tun: bool,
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
        Self {
            mirror_input: s.github_mirror.clone(),
            opt_shell_proxy: true,
            opt_docker_proxy: false,
            opt_tun: s.tun_enabled,
            opt_boot: false,
            preset: TuiRulePreset::ServerDevOps,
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
        while !self.finished {
            terminal.draw(|f| self.draw(f))?;
            if event::poll(Duration::from_millis(80))? {
                if let TermEvent::Key(key) = event::read()? {
                    if key.kind == KeyEventKind::Press {
                        self.on_key(key);
                    }
                }
            }
        }
        mark_initialized(self.engine.paths());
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
                Step::Core => self.set_step(Step::InstallPath),
                Step::Intake => self.set_step(Step::Core),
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
            KeyCode::Char(' ') if self.step == Step::Intake => {
                self.activate_intake_row(false);
            }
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
                Step::Intake => self.activate_intake_row(true),
                Step::ImportSub => {}
            },
            _ => {}
        }

        // Live preview language when navigating Step 1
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
                    Ok(()) => {
                        if matches!(action, PendingSudo::InstallUsrLocal) {
                            self.set_step(Step::Core);
                        }
                    }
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
            PendingSudo::DockerProxy => {
                set_docker_proxy(true, s.mixed_port, &s.sysproxy_bypass, Some(pw))?;
            }
            PendingSudo::BootService => {
                set_boot_service(true, self.engine.paths(), Some(pw))?;
            }
            PendingSudo::TunGrant => {
                #[cfg(all(unix, not(target_os = "macos")))]
                {
                    let eng = self.engine.clone();
                    let pass = pw.to_string();
                    tokio::task::block_in_place(|| {
                        eng.runtime().block_on(eng.grant_tun_privilege_with_password(pass))
                    })?;
                }
            }
        }
        Ok(())
    }

    fn item_count(&self) -> usize {
        match self.step {
            Step::Language => Language::ALL.len(),
            Step::InstallPath => 3,
            Step::Core => {
                if self.engine.core_installed() { 3 } else { 3 }
            }
            Step::Intake => 8,
            Step::ImportSub => 1,
        }
    }

    fn activate_core_row(&mut self) {
        if self.engine.core_installed() {
            match self.cursor {
                0 => self.set_step(Step::Intake),
                1 => self.mirror_editing = true,
                _ => self.engine.clone().install_core(),
            }
        } else {
            match self.cursor {
                0 => self.engine.clone().install_core(),
                1 => self.mirror_editing = true,
                _ => self.set_step(Step::Intake),
            }
        }
    }

    fn activate_intake_row(&mut self, enter_pressed: bool) {
        match self.cursor {
            0 => self.preset = TuiRulePreset::ServerDevOps,
            1 => self.preset = TuiRulePreset::Daily,
            2 => self.preset = TuiRulePreset::MinimalBypassCn,
            3 => self.opt_shell_proxy = !self.opt_shell_proxy,
            4 => {
                if docker_proxy_state() != DockerProxyState::Unavailable {
                    self.opt_docker_proxy = !self.opt_docker_proxy;
                }
            }
            5 => self.opt_tun = !self.opt_tun,
            6 => {
                if detect_init_system().is_some() {
                    self.opt_boot = !self.opt_boot;
                }
            }
            7 if enter_pressed => {
                self.apply_step4();
                if self.sudo_modal.is_none() {
                    self.set_step(Step::ImportSub);
                }
            }
            _ => {}
        }
    }

    fn apply_step4(&mut self) {
        let _ = apply_tui_preset(&self.engine, self.preset);
        let s = self.engine.settings();
        let _ = set_shell_proxy_enabled(
            self.engine.paths(),
            s.mixed_port,
            &s.sysproxy_bypass,
            self.opt_shell_proxy,
        );
        self.engine.clone().update_settings(|st| {
            st.tun_enabled = self.opt_tun;
            st.system_proxy = false;
            st.launch_at_login = false;
            st.update_mode = boxpilot_core::model::UpdateMode::Off;
        });

        if self.opt_tun && self.engine.core_installed() && !self.engine.tun_permitted() {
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
                    // Wait briefly for initial subscription fetch if fast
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
        let area = centered_rect(82, 22, frame.area());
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

        let chunks = Layout::default()
            .direction(Direction::Vertical)
            .margin(1)
            .constraints([
                Constraint::Length(2),
                Constraint::Min(8),
                Constraint::Length(2),
                Constraint::Length(1),
            ])
            .split(inner);

        let step_title = match self.step {
            Step::Language => t!("wiz.step1"),
            Step::InstallPath => t!("wiz.step2"),
            Step::Core => t!("wiz.step3"),
            Step::Intake => t!("wiz.step4"),
            Step::ImportSub => t!("wiz.step5"),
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
                    Paragraph::new(format!("Current binary: {exe}")).style(Style::default().fg(Color::DarkGray)),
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
                                .label(format!("Downloading sing-box… {pct}%")),
                            sub[1],
                        );
                    }
                    CoreDownloadState::Checking | CoreDownloadState::Installing => {
                        frame.render_widget(
                            Paragraph::new("Working… please wait").style(Style::default().fg(Color::Cyan)),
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
                            Paragraph::new(format!("✓ sing-box {v} ready")).style(Style::default().fg(Color::Green)),
                            sub[1],
                        );
                    }
                    _ => {
                        let mirror_disp = if self.mirror_editing {
                            format!("Mirror: {}▌  (Enter to save)", self.mirror_input)
                        } else if self.mirror_input.is_empty() {
                            "Mirror: (direct GitHub)".into()
                        } else {
                            format!("Mirror: {}", self.mirror_input)
                        };
                        frame.render_widget(
                            Paragraph::new(mirror_disp).style(Style::default().fg(Color::Gray)),
                            sub[1],
                        );
                    }
                }
                let rows = if installed {
                    vec![
                        t!("wiz.step3.continue").to_string(),
                        t!("wiz.step3.mirror").to_string(),
                        t!("wiz.step3.download").to_string(),
                    ]
                } else {
                    vec![
                        t!("wiz.step3.download").to_string(),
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
            Step::Intake => {
                let docker_avail = docker_proxy_state() != DockerProxyState::Unavailable;
                let init_name = detect_init_system().map(|i| i.label()).unwrap_or("unavailable");
                let radio = |on: bool| if on { "(●)" } else { "( )" };
                let check = |on: bool, avail: bool| {
                    if !avail {
                        "[-]"
                    } else if on {
                        "[✓]"
                    } else {
                        "[ ]"
                    }
                };
                let rows = vec![
                    format!("{} {}", radio(self.preset == TuiRulePreset::ServerDevOps), t!("preset.server")),
                    format!("{} {}", radio(self.preset == TuiRulePreset::Daily), t!("preset.daily")),
                    format!("{} {}", radio(self.preset == TuiRulePreset::MinimalBypassCn), t!("preset.minimal")),
                    format!("{} {}", check(self.opt_shell_proxy, true), t!("wiz.step4.shell")),
                    format!("{} {}", check(self.opt_docker_proxy, docker_avail), t!("wiz.step4.docker")),
                    format!("{} {}", check(self.opt_tun, true), t!("wiz.step4.tun")),
                    format!("{} {} ({init_name})", check(self.opt_boot, detect_init_system().is_some()), t!("wiz.step4.boot")),
                    format!("  » {}", t!("wiz.step4.next")),
                ];
                let items: Vec<ListItem> = rows
                    .into_iter()
                    .enumerate()
                    .map(|(i, s)| selectable_row(i == self.cursor, s))
                    .collect();
                frame.render_widget(List::new(items), chunks[1]);
            }
            Step::ImportSub => {
                let sub = Layout::default()
                    .direction(Direction::Vertical)
                    .constraints([Constraint::Length(3), Constraint::Length(3), Constraint::Min(1)])
                    .split(chunks[1]);
                frame.render_widget(
                    Paragraph::new(t!("wiz.step5.desc"))
                        .wrap(Wrap { trim: true })
                        .style(Style::default().fg(Color::Gray)),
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
            Paragraph::new(t!("wiz.hint"))
                .alignment(Alignment::Center)
                .style(Style::default().fg(Color::DarkGray)),
            chunks[3],
        );

        if let Some((_, pw, err)) = &self.sudo_modal {
            draw_password_modal(frame, pw, err.as_deref());
        }
    }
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
    let area = centered_rect(54, 8, frame.area());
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
            format!("  Password: {masked}▌"),
            Style::default().fg(Color::White).add_modifier(Modifier::BOLD),
        )),
    ];
    if let Some(e) = err {
        lines.push(Line::from(Span::styled(format!("  {e}"), Style::default().fg(Color::Red))));
    } else {
        lines.push(Line::from(Span::styled(
            "  [Enter] Submit   [Esc] Cancel",
            Style::default().fg(Color::DarkGray),
        )));
    }
    frame.render_widget(Paragraph::new(lines), inner);
}

pub fn centered_rect(width: u16, height: u16, r: Rect) -> Rect {
    let w = width.min(r.width.saturating_sub(2)).max(20);
    let h = height.min(r.height.saturating_sub(2)).max(6);
    let x = r.x + (r.width.saturating_sub(w)) / 2;
    let y = r.y + (r.height.saturating_sub(h)) / 2;
    Rect { x, y, width: w, height: h }
}

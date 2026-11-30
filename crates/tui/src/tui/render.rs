//! Ratatui rendering for the compact status header, numbered main console,
//! and interactive sub-screens.

use boxpilot_core::model::{AutoStrategy, LOCAL_NODES_NAME, ProxyMode};
use boxpilot_core::process::LogLevel;
use boxpilot_core::{CoreDownloadState, CoreStatus, NoticeKind};
use chrono::{TimeZone as _, Utc};
use ratatui::{
    Frame,
    layout::{Alignment, Constraint, Direction, Layout, Rect},
    style::{Color, Modifier, Style},
    text::{Line, Span},
    widgets::{Block, Borders, Clear, Gauge, List, ListItem, Paragraph, Tabs, Wrap},
};

use crate::host::running_pid;
use crate::server::{
    DockerProxyState, TuiRulePreset, active_preset, detect_init_system, docker_proxy_state,
    has_bp_alias, is_boot_service_enabled, is_installed_in_path, is_shell_proxy_enabled,
};
use crate::t;
use crate::tui::wizard::{centered_rect, draw_password_modal};
use crate::tui::{App, Modal, Screen, active_preset_label};

pub fn draw(frame: &mut Frame, app: &App) {
    let chunks = Layout::default()
        .direction(Direction::Vertical)
        .constraints([
            Constraint::Length(5),
            Constraint::Min(10),
            Constraint::Length(2),
        ])
        .split(frame.area());

    draw_status_header(frame, app, chunks[0]);
    match app.screen {
        Screen::Main => draw_main_menu(frame, app, chunks[1]),
        Screen::Nodes => draw_nodes(frame, app, chunks[1]),
        Screen::Subs => draw_subs(frame, app, chunks[1]),
        Screen::LocalNodes => draw_local_nodes(frame, app, chunks[1]),
        Screen::Rules => draw_rules(frame, app, chunks[1]),
        Screen::Intake => draw_intake(frame, app, chunks[1]),
        Screen::CoreService => draw_core_service(frame, app, chunks[1]),
        Screen::Settings => draw_settings(frame, app, chunks[1]),
        Screen::Logs => draw_logs(frame, app, chunks[1]),
    }
    draw_footer(frame, app, chunks[2]);

    if let Some(modal) = &app.modal {
        draw_modal(frame, modal);
    }
}

fn draw_status_header(frame: &mut Frame, app: &App, area: Rect) {
    let s = app.engine.settings();
    let status = app.engine.status();
    let pid = running_pid(app.engine.paths());

    let (badge, badge_color) = match (&status, pid) {
        (CoreStatus::Running, Some(p)) => (format!("● {} (PID {p})", t!("status.running")), Color::Green),
        (CoreStatus::Running, None) => (format!("● {}", t!("status.running")), Color::Green),
        (CoreStatus::Starting, _) => (format!("◐ {}", t!("status.starting")), Color::Yellow),
        (CoreStatus::Stopping, _) => (format!("◐ {}", t!("status.stopping")), Color::Yellow),
        (CoreStatus::Failed(_), _) => (format!("✖ {}", t!("status.failed")), Color::Red),
        (CoreStatus::Stopped, Some(p)) => (format!("● {} (PID {p})", t!("status.running")), Color::Green),
        (CoreStatus::Stopped, None) => (format!("○ {}", t!("status.stopped")), Color::DarkGray),
    };

    let mode_text = match s.mode {
        ProxyMode::Rule => t!("mode.rule"),
        ProxyMode::Global => t!("mode.global"),
        ProxyMode::Direct => t!("mode.direct"),
    };

    let active_node = app
        .engine
        .groups()
        .into_iter()
        .find(|g| g.name == boxpilot_core::config::TAG_PROXY)
        .map(|g| g.now)
        .filter(|n| !n.is_empty())
        .unwrap_or_else(|| "-".into());

    let core_ver = app
        .engine
        .core_version()
        .map(|v| format!("sing-box {v}"))
        .unwrap_or_else(|| t!("hdr.core_missing").to_string());

    let listen_host = if s.allow_lan { "0.0.0.0" } else { "127.0.0.1" };
    let shell_on = is_shell_proxy_enabled(app.engine.paths());
    let docker_state = docker_proxy_state();
    let boot_on = is_boot_service_enabled();

    let line1 = Line::from(vec![
        Span::styled(" ", Style::default()),
        Span::styled(badge, Style::default().fg(badge_color).add_modifier(Modifier::BOLD)),
        Span::raw("   "),
        Span::styled(format!("{}: ", t!("hdr.mode")), Style::default().fg(Color::DarkGray)),
        Span::styled(format!("[{mode_text}]"), Style::default().fg(Color::Cyan).add_modifier(Modifier::BOLD)),
        Span::raw("   "),
        Span::styled(format!("{}: ", t!("hdr.node")), Style::default().fg(Color::DarkGray)),
        Span::styled(active_node, Style::default().fg(Color::White).add_modifier(Modifier::BOLD)),
        Span::raw("   "),
        Span::styled(
            format!("↑ {}/s  ↓ {}/s", fmt_bytes(app.traffic.up), fmt_bytes(app.traffic.down)),
            Style::default().fg(Color::Gray),
        ),
    ]);

    let pill = |label: &str, on: bool| -> Vec<Span<'static>> {
        vec![
            Span::styled(format!("{label}: "), Style::default().fg(Color::DarkGray)),
            Span::styled(
                if on { t!("status.on") } else { t!("status.off") }.to_string(),
                Style::default().fg(if on { Color::Green } else { Color::DarkGray }),
            ),
            Span::raw("   "),
        ]
    };

    let mut line2_spans = vec![
        Span::raw(" "),
        Span::styled(format!("{}: ", t!("hdr.port")), Style::default().fg(Color::DarkGray)),
        Span::styled(format!("{listen_host}:{}", s.mixed_port), Style::default().fg(Color::Yellow)),
        Span::raw("   "),
    ];
    line2_spans.extend(pill("TUN", s.tun_enabled));
    line2_spans.extend(pill(t!("hdr.shell"), shell_on));
    match docker_state {
        DockerProxyState::Enabled(_) => line2_spans.extend(pill(t!("hdr.docker"), true)),
        DockerProxyState::Disabled => line2_spans.extend(pill(t!("hdr.docker"), false)),
        DockerProxyState::Unavailable => {}
    }
    line2_spans.extend(pill(t!("hdr.boot"), boot_on));
    line2_spans.push(Span::styled(core_ver, Style::default().fg(Color::DarkGray)));

    let line3 = if let CoreStatus::Failed(err) = &status {
        Line::from(Span::styled(format!(" Error: {err}"), Style::default().fg(Color::Red)))
    } else {
        Line::from(vec![
            Span::styled(" Preset: ", Style::default().fg(Color::DarkGray)),
            Span::styled(active_preset_label(&app.engine), Style::default().fg(Color::Cyan)),
            Span::raw("   "),
            Span::styled(
                format!(
                    "Nodes: {} ({} subs)",
                    app.engine.total_nodes(),
                    app.engine.subscriptions().len()
                ),
                Style::default().fg(Color::DarkGray),
            ),
        ])
    };

    let block = Block::default()
        .borders(Borders::ALL)
        .border_style(Style::default().fg(Color::Blue))
        .title(Span::styled(
            format!(" BoxPilot TUI v{} ", env!("CARGO_PKG_VERSION")),
            Style::default().fg(Color::Cyan).add_modifier(Modifier::BOLD),
        ));
    frame.render_widget(Paragraph::new(vec![line1, Line::from(line2_spans), line3]).block(block), area);
}

fn draw_main_menu(frame: &mut Frame, app: &App, area: Rect) {
    let running = app.engine.status().is_running() || running_pid(app.engine.paths()).is_some();
    let entries: [(char, &str, &str, Color); 10] = [
        (
            '1',
            if running { t!("menu.1.stop") } else { t!("menu.1.start") },
            t!("menu.1.desc"),
            if running { Color::Yellow } else { Color::Green },
        ),
        ('2', t!("menu.2"), t!("menu.2.desc"), Color::Cyan),
        ('3', t!("menu.3"), t!("menu.3.desc"), Color::Cyan),
        ('4', t!("menu.4"), t!("menu.4.desc"), Color::Cyan),
        ('5', t!("menu.5"), t!("menu.5.desc"), Color::Cyan),
        ('6', t!("menu.6"), t!("menu.6.desc"), Color::Cyan),
        ('7', t!("menu.7"), t!("menu.7.desc"), Color::Cyan),
        ('8', t!("menu.8"), t!("menu.8.desc"), Color::Cyan),
        ('9', t!("menu.9"), t!("menu.9.desc"), Color::Cyan),
        ('0', t!("menu.0"), t!("menu.0.desc"), Color::Gray),
    ];

    let items: Vec<ListItem> = entries
        .iter()
        .enumerate()
        .map(|(i, (key, title, desc, color))| {
            let selected = i == app.main_cursor;
            if selected {
                ListItem::new(Line::from(vec![
                    Span::styled(
                        format!(" ▸ [{key}] {title:<30} "),
                        Style::default().fg(Color::Black).bg(Color::Cyan).add_modifier(Modifier::BOLD),
                    ),
                    Span::styled(format!(" {desc}"), Style::default().fg(Color::White)),
                ]))
            } else {
                ListItem::new(Line::from(vec![
                    Span::styled(format!("   [{key}] "), Style::default().fg(*color).add_modifier(Modifier::BOLD)),
                    Span::styled(format!("{title:<30} "), Style::default().fg(Color::White)),
                    Span::styled(format!(" {desc}"), Style::default().fg(Color::DarkGray)),
                ]))
            }
        })
        .collect();

    let block = Block::default()
        .borders(Borders::ALL)
        .title(format!(" {} ", t!("menu.title")));
    frame.render_widget(List::new(items).block(block), area);
}

fn draw_nodes(frame: &mut Frame, app: &App, area: Rect) {
    let groups = app.visible_groups();
    if groups.is_empty() {
        let block = Block::default().borders(Borders::ALL).title(format!(" {} ", t!("menu.3")));
        frame.render_widget(
            Paragraph::new("\n  No nodes available yet. Press Esc and open [4] Subscriptions to import one.")
                .style(Style::default().fg(Color::Yellow))
                .block(block),
            area,
        );
        return;
    }

    let chunks = Layout::default()
        .direction(Direction::Vertical)
        .constraints([Constraint::Length(3), Constraint::Length(2), Constraint::Min(6)])
        .split(area);

    let tab_titles: Vec<Line> = groups
        .iter()
        .map(|g| {
            let label = if g.now.is_empty() {
                g.name.clone()
            } else {
                format!("{} ({})", g.name, g.now)
            };
            Line::from(label)
        })
        .collect();
    let tabs = Tabs::new(tab_titles)
        .block(Block::default().borders(Borders::ALL).title(" Groups "))
        .select(app.group_idx.min(groups.len() - 1))
        .highlight_style(Style::default().fg(Color::Cyan).add_modifier(Modifier::BOLD));
    frame.render_widget(tabs, chunks[0]);

    let s = app.engine.settings();
    let strat_label = match s.auto_strategy {
        AutoStrategy::Quickest => t!("auto.quickest"),
        AutoStrategy::Steady => t!("auto.steady"),
        AutoStrategy::Ordered => t!("auto.ordered"),
        AutoStrategy::Bandwidth => t!("auto.bandwidth"),
    };
    let region = if s.auto_region.is_empty() {
        t!("auto.all_regions")
    } else {
        s.auto_region.as_str()
    };
    let filter_info = if app.node_filter.is_empty() {
        String::new()
    } else {
        format!("   |   Filter: `{}`", app.node_filter)
    };
    frame.render_widget(
        Paragraph::new(format!(" Auto Strategy [a]: {strat_label}   |   Region [g]: {region}{filter_info}"))
            .style(Style::default().fg(Color::Gray)),
        chunks[1],
    );

    let group = &groups[app.group_idx.min(groups.len() - 1)];
    let members = app.filtered_members(group);
    let visible_h = chunks[2].height.saturating_sub(2) as usize;
    let offset = scroll_offset(app.node_cursor, visible_h);

    let items: Vec<ListItem> = members
        .iter()
        .enumerate()
        .skip(offset)
        .take(visible_h.max(1))
        .map(|(i, m)| {
            let selected = i == app.node_cursor;
            let active = group.now == m.name;
            let mark = if active { "●" } else { " " };
            let cc = app
                .engine
                .country(&m.name)
                .map(|c| format!("[{}]", c.code))
                .unwrap_or_else(|| "[--]".into());

            let (lat_str, lat_col) = if app.engine.is_testing(&m.name) || app.engine.is_real_testing(&m.name) {
                ("...".to_string(), Color::Cyan)
            } else if let Some(rd) = app.engine.real_delay(&m.name) {
                match rd {
                    Some(ms) => (format!("{ms}ms*"), delay_color(ms)),
                    None => ("timeout".into(), Color::Red),
                }
            } else if let Some(d) = app.engine.delay(&m.name) {
                match d {
                    Some(ms) => (format!("{ms}ms"), delay_color(ms)),
                    None => ("timeout".into(), Color::Red),
                }
            } else {
                ("-".into(), Color::DarkGray)
            };

            let speed_str = if app.engine.is_speed_testing(&m.name) {
                " [testing speed…]".to_string()
            } else if let Some(sp) = app.engine.speed(&m.name).and_then(|r| r.bytes_per_sec) {
                format!(" [{}/s]", fmt_bytes(sp))
            } else {
                String::new()
            };

            let row_text = format!(
                " {} {} {:<4} {:<38} {:<10} {:>8}{}",
                if selected { "▸" } else { " " },
                mark,
                cc,
                truncate_str(&m.name, 38),
                m.protocol,
                lat_str,
                speed_str
            );
            if selected {
                ListItem::new(Span::styled(
                    row_text,
                    Style::default().fg(Color::Black).bg(Color::Cyan).add_modifier(Modifier::BOLD),
                ))
            } else {
                ListItem::new(Line::from(vec![
                    Span::styled(
                        format!("   {mark} "),
                        Style::default().fg(if active { Color::Green } else { Color::DarkGray }),
                    ),
                    Span::styled(format!("{cc:<4} "), Style::default().fg(Color::Blue)),
                    Span::styled(
                        format!("{:<38} ", truncate_str(&m.name, 38)),
                        Style::default().fg(if active { Color::Green } else { Color::White }),
                    ),
                    Span::styled(format!("{:<10} ", m.protocol), Style::default().fg(Color::DarkGray)),
                    Span::styled(format!("{lat_str:>8}"), Style::default().fg(lat_col)),
                    Span::styled(speed_str, Style::default().fg(Color::Magenta)),
                ]))
            }
        })
        .collect();

    let title = format!(" {} — {} ({}/{}) ", t!("menu.3"), group.name, members.len(), group.members.len());
    frame.render_widget(
        List::new(items).block(Block::default().borders(Borders::ALL).title(title)),
        chunks[2],
    );
}

fn draw_subs(frame: &mut Frame, app: &App, area: Rect) {
    let subs = app.engine.subscriptions();
    let block = Block::default()
        .borders(Borders::ALL)
        .title(format!(" {} ({}) ", t!("menu.4"), subs.len()));
    if subs.is_empty() {
        frame.render_widget(
            Paragraph::new("\n  No subscriptions yet.\n  Press [a] to add a subscription URL, or [n] to paste share links.")
                .style(Style::default().fg(Color::Gray))
                .block(block),
            area,
        );
        return;
    }

    let items: Vec<ListItem> = subs
        .iter()
        .enumerate()
        .map(|(i, sub)| {
            let selected = i == app.sub_cursor;
            let state = if app.engine.is_updating(&sub.id) {
                "[↻]"
            } else if sub.enabled {
                "[✓]"
            } else {
                "[ ]"
            };
            let display_name = if sub.is_local_nodes() { LOCAL_NODES_NAME } else { &sub.name };
            let quota = sub
                .info
                .as_ref()
                .map(|info| {
                    let traffic = if info.total > 0 {
                        format!("{} / {}", fmt_bytes(info.used()), fmt_bytes(info.total))
                    } else {
                        fmt_bytes(info.used())
                    };
                    let exp = if info.expire > 0
                        && let Some(dt) = Utc.timestamp_opt(info.expire, 0).single()
                    {
                        format!(" · exp {}", dt.format("%Y-%m-%d"))
                    } else {
                        String::new()
                    };
                    format!(" | {traffic}{exp}")
                })
                .unwrap_or_default();
            let filter_tag = if !sub.include.is_empty() || !sub.exclude.is_empty() {
                " [filtered]"
            } else {
                ""
            };
            let err_tag = sub
                .last_error
                .as_deref()
                .map(|e| format!(" | ERR: {}", truncate_str(e, 28)))
                .unwrap_or_default();
            let text = format!(
                " {} {} {:<24} {:>4} nodes{}{}{}",
                if selected { "▸" } else { " " },
                state,
                truncate_str(display_name, 24),
                sub.node_count,
                quota,
                filter_tag,
                err_tag
            );
            row_item(selected, text, sub.last_error.is_some())
        })
        .collect();
    frame.render_widget(List::new(items).block(block), area);
}

fn draw_local_nodes(frame: &mut Frame, app: &App, area: Rect) {
    let nodes = app.engine.nodes(boxpilot_core::model::LOCAL_NODES_ID);
    let block = Block::default()
        .borders(Borders::ALL)
        .title(format!(" Local Nodes ({}) — [a] Add  [y] Copy Link  [d] Delete  [Esc] Back ", nodes.len()));
    if nodes.is_empty() {
        frame.render_widget(
            Paragraph::new("\n  No local nodes. Press [a] to paste share links.")
                .style(Style::default().fg(Color::Gray))
                .block(block),
            area,
        );
        return;
    }
    let items: Vec<ListItem> = nodes
        .iter()
        .enumerate()
        .map(|(i, n)| {
            let text = format!(
                " {} {:<36} {:<12} {}:{}",
                if i == app.local_cursor { "▸" } else { " " },
                truncate_str(&n.name, 36),
                n.protocol,
                n.server,
                n.port
            );
            row_item(i == app.local_cursor, text, false)
        })
        .collect();
    frame.render_widget(List::new(items).block(block), area);
}

fn draw_rules(frame: &mut Frame, app: &App, area: Rect) {
    let s = app.engine.settings();
    let cur_preset = active_preset(&app.engine);
    let custom_count = app.engine.custom_rules_parsed().len();
    let providers = app.engine.rule_providers();

    let radio = |p: TuiRulePreset| if cur_preset == Some(p) { "(●)" } else { "( )" };
    let chk = |on: bool| if on { "[✓]" } else { "[ ]" };

    let mut rows: Vec<(String, bool)> = vec![
        (format!("[1] {} {} — {}", radio(TuiRulePreset::ServerDevOps), t!("preset.server"), t!("preset.server.desc")), false),
        (format!("[2] {} {} — {}", radio(TuiRulePreset::Daily), t!("preset.daily"), t!("preset.daily.desc")), false),
        (format!("[3] {} {} — {}", radio(TuiRulePreset::MinimalBypassCn), t!("preset.minimal"), t!("preset.minimal.desc")), false),
        (format!("{} Bypass Mainland China (geosite-cn & geoip-cn -> direct)", chk(s.bypass_cn)), false),
        (format!("{} Block Ads (geosite-category-ads-all -> reject)", chk(s.block_ads)), false),
        (
            format!(
                "Fallback for Unmatched Traffic: [{}]",
                if s.final_direct { "DIRECT (Server Safe)" } else { "PROXY" }
            ),
            false,
        ),
        (format!("» Edit CustomRule.list in $EDITOR ({custom_count} active rule lines)"), false),
        ("» Import External Rule-Set (.srs / .json / Clash YAML / ACL4SSR .list)".into(), false),
    ];

    for p in &providers {
        let state = if p.enabled { "[✓]" } else { "[ ]" };
        let err = p.last_error.as_deref().map(|e| format!(" (ERR: {})", truncate_str(e, 24))).unwrap_or_default();
        rows.push((
            format!(
                "  {state} Rule-Set: {:<24} -> [{:<6}]  ({}){err}",
                truncate_str(&p.name, 24),
                p.target,
                if p.description.is_empty() { truncate_str(&p.source, 36) } else { p.description.clone() },
            ),
            p.last_error.is_some(),
        ));
    }

    let visible_h = area.height.saturating_sub(2) as usize;
    let offset = scroll_offset(app.rules_cursor, visible_h);
    let items: Vec<ListItem> = rows
        .into_iter()
        .enumerate()
        .skip(offset)
        .take(visible_h.max(1))
        .map(|(i, (text, has_err))| {
            let prefix = if i == app.rules_cursor { " ▸ " } else { "   " };
            row_item(i == app.rules_cursor, format!("{prefix}{text}"), has_err)
        })
        .collect();

    frame.render_widget(
        List::new(items).block(Block::default().borders(Borders::ALL).title(format!(" {} ", t!("menu.5")))),
        area,
    );
}

fn draw_intake(frame: &mut Frame, app: &App, area: Rect) {
    let s = app.engine.settings();
    let shell_on = is_shell_proxy_enabled(app.engine.paths());
    let docker = docker_proxy_state();
    let tun_ok = app.engine.tun_permitted();
    let chk = |on: bool| if on { "[✓]" } else { "[ ]" };

    let docker_label = match docker {
        DockerProxyState::Enabled(url) => format!("[✓] Docker Daemon Proxy (active: {url})"),
        DockerProxyState::Disabled => "[ ] Docker Daemon Proxy (writes /etc/systemd/system/docker.service.d/boxpilot-proxy.conf)".into(),
        DockerProxyState::Unavailable => "[-] Docker Daemon Proxy (systemd docker.service not detected)".into(),
    };

    let rows = [
        format!(
            "{} Smart Shell Proxy Auto-Injection (~/.bashrc, ~/.zshrc, ~/.profile — active only when sing-box runs)",
            chk(shell_on)
        ),
        format!(
            "» Copy `export http_proxy=http://127.0.0.1:{}` Commands to Clipboard (OSC 52 over SSH)",
            s.mixed_port
        ),
        docker_label,
        format!(
            "{} Global TUN Transparent Proxy (stack: {}, privilege: {})",
            chk(s.tun_enabled),
            s.tun_stack.as_str(),
            if tun_ok { "granted" } else { "needs grant" }
        ),
        format!(
            "» Grant TUN Privilege to sing-box Binary ({})",
            if tun_ok { "already granted ✓" } else { "setcap / setuid via sudo" }
        ),
        format!(
            "{} Allow LAN Connections (listen on 0.0.0.0:{})",
            chk(s.allow_lan),
            s.mixed_port
        ),
    ];

    let items: Vec<ListItem> = rows
        .iter()
        .enumerate()
        .map(|(i, text)| {
            let prefix = if i == app.intake_cursor { " ▸ " } else { "   " };
            row_item(i == app.intake_cursor, format!("{prefix}{text}"), false)
        })
        .collect();

    frame.render_widget(
        List::new(items).block(Block::default().borders(Borders::ALL).title(format!(" {} ", t!("menu.6")))),
        area,
    );
}

fn draw_core_service(frame: &mut Frame, app: &App, area: Rect) {
    let s = app.engine.settings();
    let dl = app.engine.download_state();
    let ver = app
        .engine
        .core_version()
        .map(|v| v.to_string())
        .unwrap_or_else(|| t!("hdr.core_missing").to_string());
    let init = detect_init_system().map(|i| i.label()).unwrap_or("none");
    let boot = is_boot_service_enabled();

    let chunks = Layout::default()
        .direction(Direction::Vertical)
        .constraints([Constraint::Length(3), Constraint::Min(6)])
        .split(area);

    match &dl {
        CoreDownloadState::Downloading { done, total } if *total > 0 => {
            let pct = ((*done as f64 / *total as f64) * 100.0).clamp(0.0, 100.0) as u16;
            frame.render_widget(
                Gauge::default()
                    .block(Block::default().borders(Borders::ALL).title(" Downloading sing-box "))
                    .gauge_style(Style::default().fg(Color::Cyan))
                    .percent(pct),
                chunks[0],
            );
        }
        _ => {
            let dl_note = match &dl {
                CoreDownloadState::Available(v) => format!(" | Update available: v{v}"),
                CoreDownloadState::UpToDate(v) => format!(" | Up to date (v{v})"),
                CoreDownloadState::Checking => " | Checking GitHub releases…".into(),
                CoreDownloadState::Installing => " | Extracting & installing…".into(),
                CoreDownloadState::Failed(e) => format!(" | Error: {}", truncate_str(e, 45)),
                CoreDownloadState::Idle | CoreDownloadState::Downloading { .. } => String::new(),
            };
            frame.render_widget(
                Paragraph::new(format!(
                    " sing-box: {ver}  ({}) {dl_note}",
                    app.engine.core_path().display()
                ))
                .block(Block::default().borders(Borders::ALL).title(" Core Binary ")),
                chunks[0],
            );
        }
    }

    let rows = [
        "» Download / Update Latest Official sing-box from GitHub".into(),
        "» Check for sing-box Core Updates".into(),
        "» Auto-Detect Pre-Installed System sing-box (/usr/local/bin, /usr/bin, $PATH)".into(),
        format!(
            "Custom sing-box Path: {}",
            if s.core_path.is_empty() { "(managed default)" } else { &s.core_path }
        ),
        format!(
            "GitHub Download Mirror: {}",
            if s.github_mirror.is_empty() { "(direct)" } else { &s.github_mirror }
        ),
        format!(
            "[{}] Boot Autostart Service ({init})",
            if boot { "✓" } else { " " }
        ),
        format!(
            "» Install boxpilot-tui to PATH + Create `bp` Alias (installed: {}, bp: {})",
            if is_installed_in_path() { "yes" } else { "no" },
            if has_bp_alias() { "yes" } else { "no" }
        ),
        format!(
            "» Check / Install boxpilot-tui Self-Update ({})",
            if app.self_update_status.is_empty() {
                format!("current v{}", env!("CARGO_PKG_VERSION"))
            } else {
                app.self_update_status.clone()
            }
        ),
    ];

    let items: Vec<ListItem> = rows
        .iter()
        .enumerate()
        .map(|(i, text)| {
            let prefix = if i == app.core_cursor { " ▸ " } else { "   " };
            row_item(i == app.core_cursor, format!("{prefix}{text}"), false)
        })
        .collect();

    frame.render_widget(
        List::new(items).block(Block::default().borders(Borders::ALL).title(format!(" {} ", t!("menu.7")))),
        chunks[1],
    );
}

fn draw_settings(frame: &mut Frame, app: &App, area: Rect) {
    let s = app.engine.settings();
    let chk = |on: bool| if on { "ON" } else { "OFF" };
    let rows = [
        format!("Mixed Port (HTTP & SOCKS5):   {}", s.mixed_port),
        format!("Clash API Controller Port:    {}", s.clash_api_port),
        format!("UDP Through Proxy:            {}", chk(s.proxy_udp)),
        format!("Block QUIC (Force HTTP/2):    {}", chk(s.block_quic)),
        format!("TUN Stack:                    {}", s.tun_stack.as_str()),
        format!("TUN Strict Route:             {}", chk(s.tun_strict_route)),
        format!("TUN MTU:                      {}", s.tun_mtu),
        format!("Remote DNS (Proxy):           {}", s.dns_remote),
        format!("Direct DNS (Domestic):        {}", s.dns_direct),
        format!("FakeIP DNS:                   {}", chk(s.fake_ip)),
        format!("IPv6 Support:                 {}", chk(s.ipv6)),
        format!("Interface Language:           {}", s.language.native_name()),
        "» Re-run First-Run Setup Wizard".into(),
        format!("» Reset All Configuration & Data ({})", app.engine.paths().root.display()),
    ];

    let visible_h = area.height.saturating_sub(2) as usize;
    let offset = scroll_offset(app.settings_cursor, visible_h);
    let items: Vec<ListItem> = rows
        .iter()
        .enumerate()
        .skip(offset)
        .take(visible_h.max(1))
        .map(|(i, text)| {
            let prefix = if i == app.settings_cursor { " ▸ " } else { "   " };
            row_item(i == app.settings_cursor, format!("{prefix}{text}"), i == 13)
        })
        .collect();

    frame.render_widget(
        List::new(items).block(Block::default().borders(Borders::ALL).title(format!(" {} ", t!("menu.8")))),
        area,
    );
}

fn draw_logs(frame: &mut Frame, app: &App, area: Rect) {
    let logs = app.merged_logs();
    let visible_h = area.height.saturating_sub(2) as usize;
    let total = logs.len();
    let cursor = if app.log_follow {
        total.saturating_sub(1)
    } else {
        app.log_scroll.min(total.saturating_sub(1))
    };
    let offset = if app.log_follow {
        total.saturating_sub(visible_h)
    } else {
        scroll_offset(cursor, visible_h)
    };

    let items: Vec<ListItem> = logs
        .iter()
        .enumerate()
        .skip(offset)
        .take(visible_h.max(1))
        .map(|(i, (lvl, line))| {
            let col = match lvl {
                LogLevel::Error => Color::Red,
                LogLevel::Warn => Color::Yellow,
                LogLevel::Info => Color::White,
                LogLevel::Debug | LogLevel::Trace => Color::DarkGray,
            };
            let selected = !app.log_follow && i == cursor;
            if selected {
                ListItem::new(Span::styled(
                    format!(" ▸ {line}"),
                    Style::default().fg(Color::Black).bg(Color::Cyan),
                ))
            } else {
                ListItem::new(Span::styled(format!("   {line}"), Style::default().fg(col)))
            }
        })
        .collect();

    let search_tag = if app.log_search.is_empty() {
        String::new()
    } else {
        format!(" · search=`{}`", app.log_search)
    };
    let title = format!(
        " {} ({total}) — min={} · follow={}{} ",
        t!("menu.9"),
        app.log_min_level.label(),
        if app.log_follow { "ON" } else { "OFF" },
        search_tag
    );
    frame.render_widget(
        List::new(items).block(Block::default().borders(Borders::ALL).title(title)),
        area,
    );
}

fn draw_footer(frame: &mut Frame, app: &App, area: Rect) {
    let hint = match app.screen {
        Screen::Main => t!("hint.main"),
        Screen::Nodes => t!("hint.nodes"),
        Screen::Subs => t!("hint.subs"),
        Screen::Rules => t!("hint.rules"),
        Screen::Logs => t!("hint.logs"),
        _ => t!("hint.list"),
    };
    let mut lines = Vec::new();
    if let Some(toast) = &app.toast {
        let col = match toast.kind {
            NoticeKind::Success => Color::Green,
            NoticeKind::Warning => Color::Yellow,
            NoticeKind::Error => Color::Red,
            NoticeKind::Info => Color::Cyan,
        };
        lines.push(Line::from(Span::styled(
            format!(" ✦ {}", toast.text),
            Style::default().fg(col).add_modifier(Modifier::BOLD),
        )));
    } else {
        lines.push(Line::from(""));
    }
    lines.push(Line::from(Span::styled(
        format!(" {hint}"),
        Style::default().fg(Color::DarkGray),
    )));
    frame.render_widget(Paragraph::new(lines), area);
}

fn draw_modal(frame: &mut Frame, modal: &Modal) {
    match modal {
        Modal::Input { title, prompt, value, .. } => {
            let area = centered_rect(72, 9, frame.area());
            frame.render_widget(Clear, area);
            let block = Block::default()
                .borders(Borders::ALL)
                .border_style(Style::default().fg(Color::Cyan))
                .title(format!(" {title} "));
            let inner = block.inner(area);
            frame.render_widget(block, area);
            let chunks = Layout::default()
                .direction(Direction::Vertical)
                .margin(1)
                .constraints([Constraint::Length(2), Constraint::Length(3), Constraint::Min(1)])
                .split(inner);
            frame.render_widget(
                Paragraph::new(prompt.as_str())
                    .wrap(Wrap { trim: true })
                    .style(Style::default().fg(Color::Gray)),
                chunks[0],
            );
            frame.render_widget(
                Paragraph::new(format!("{value}▌"))
                    .block(Block::default().borders(Borders::ALL))
                    .style(Style::default().fg(Color::White)),
                chunks[1],
            );
        }
        Modal::Sudo { password, error, .. } => {
            draw_password_modal(frame, password, error.as_deref());
        }
        Modal::Confirm { title, prompt, .. } => {
            let area = centered_rect(60, 7, frame.area());
            frame.render_widget(Clear, area);
            let block = Block::default()
                .borders(Borders::ALL)
                .border_style(Style::default().fg(Color::Yellow))
                .title(format!(" {title} "));
            let inner = block.inner(area);
            frame.render_widget(block, area);
            let text = vec![
                Line::from(""),
                Line::from(Span::styled(format!("  {prompt}"), Style::default().fg(Color::White))),
                Line::from(""),
                Line::from(Span::styled(
                    "  [Enter / Y] Confirm     [Esc / N] Cancel",
                    Style::default().fg(Color::Yellow),
                )),
            ];
            frame.render_widget(Paragraph::new(text).alignment(Alignment::Left), inner);
        }
    }
}

fn row_item(selected: bool, text: String, warn: bool) -> ListItem<'static> {
    let style = if selected {
        Style::default().fg(Color::Black).bg(Color::Cyan).add_modifier(Modifier::BOLD)
    } else if warn {
        Style::default().fg(Color::Red)
    } else {
        Style::default().fg(Color::White)
    };
    ListItem::new(Span::styled(text, style))
}

fn delay_color(ms: u32) -> Color {
    if ms < 150 {
        Color::Green
    } else if ms < 400 {
        Color::Yellow
    } else {
        Color::Red
    }
}

fn scroll_offset(cursor: usize, height: usize) -> usize {
    if height == 0 || cursor < height {
        0
    } else {
        cursor - height + 1
    }
}

fn truncate_str(s: &str, max_chars: usize) -> String {
    let count = s.chars().count();
    if count <= max_chars {
        s.to_string()
    } else {
        let mut out: String = s.chars().take(max_chars.saturating_sub(1)).collect();
        out.push('…');
        out
    }
}

pub fn fmt_bytes(b: u64) -> String {
    const KB: f64 = 1024.0;
    const MB: f64 = KB * 1024.0;
    const GB: f64 = MB * 1024.0;
    let f = b as f64;
    if f >= GB {
        format!("{:.2} GB", f / GB)
    } else if f >= MB {
        format!("{:.1} MB", f / MB)
    } else if f >= KB {
        format!("{:.1} KB", f / KB)
    } else {
        format!("{b} B")
    }
}

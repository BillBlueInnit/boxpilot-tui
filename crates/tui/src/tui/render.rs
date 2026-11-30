//! Ratatui rendering for the compact status header, numbered main console,
//! localized sub-screens, and auto-wrapping high-contrast shortcut footer.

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
    DockerProxyState, FallbackPolicy, TuiRulePreset, active_preset, detect_init_system,
    docker_proxy_state, has_bp_alias, is_boot_service_enabled, is_installed_in_path,
    is_shell_proxy_enabled,
};
use crate::t;
use crate::tproxy::{TransparentMode, is_tproxy_supported};
use crate::tui::wizard::{centered_rect, draw_password_modal};
use crate::tui::{App, Modal, Screen, active_fallback_short, active_preset_label};

const LABEL_FG: Color = Color::Indexed(250);
const MUTED_FG: Color = Color::Indexed(248);
const HINT_TEXT_FG: Color = Color::Indexed(253);
const HINT_KEY_FG: Color = Color::LightCyan;

pub fn draw(frame: &mut Frame, app: &App) {
    let hint = footer_hint_for(app.screen);
    let hint_lines = styled_hint_lines(hint, frame.area().width.saturating_sub(2));
    let footer_h = (hint_lines.len() as u16) + u16::from(app.toast.is_some());

    let chunks = Layout::default()
        .direction(Direction::Vertical)
        .constraints([
            Constraint::Length(5),
            Constraint::Min(8),
            Constraint::Length(footer_h.max(1)),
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
    draw_footer(frame, app, hint_lines, chunks[2]);

    if let Some(modal) = &app.modal {
        draw_modal(frame, modal);
    }
}

fn footer_hint_for(screen: Screen) -> &'static str {
    match screen {
        Screen::Main => t!("hint.main"),
        Screen::Nodes => t!("hint.nodes"),
        Screen::Subs => t!("hint.subs"),
        Screen::Rules => t!("hint.rules"),
        Screen::Logs => t!("hint.logs"),
        _ => t!("hint.list"),
    }
}

/// Parses `[Key] Action  [Key2] Action2` into bright high-contrast spans (`[Key]` in bold LightCyan,
/// `Action` in bright near-white) and wraps cleanly at token boundaries so the footer never clips.
pub fn styled_hint_lines(hint: &str, max_width: u16) -> Vec<Line<'static>> {
    let limit = (max_width as usize).max(28);
    let mut lines: Vec<Line<'static>> = Vec::new();
    let mut cur_spans: Vec<Span<'static>> = vec![Span::raw(" ")];
    let mut cur_w: usize = 1;

    for token in hint.split("  ").map(str::trim).filter(|s| !s.is_empty()) {
        let token_w = display_width(token);
        let sep_w = if cur_spans.len() > 1 { 2 } else { 0 };
        if cur_spans.len() > 1 && cur_w + sep_w + token_w > limit {
            lines.push(Line::from(cur_spans));
            cur_spans = vec![Span::raw(" ")];
            cur_w = 1;
        } else if cur_spans.len() > 1 {
            cur_spans.push(Span::raw("  "));
            cur_w += 2;
        }

        if let Some(close) = token.find(']')
            && token.starts_with('[')
        {
            let (key_part, desc_part) = token.split_at(close + 1);
            cur_spans.push(Span::styled(
                key_part.to_string(),
                Style::default().fg(HINT_KEY_FG).add_modifier(Modifier::BOLD),
            ));
            if !desc_part.is_empty() {
                cur_spans.push(Span::styled(
                    desc_part.to_string(),
                    Style::default().fg(HINT_TEXT_FG),
                ));
            }
        } else {
            cur_spans.push(Span::styled(
                token.to_string(),
                Style::default().fg(HINT_TEXT_FG),
            ));
        }
        cur_w += token_w;
    }

    if cur_spans.len() > 1 || lines.is_empty() {
        lines.push(Line::from(cur_spans));
    }
    lines
}

fn display_width(s: &str) -> usize {
    s.chars().map(char_width).sum()
}

fn char_width(c: char) -> usize {
    let u = c as u32;
    if (0x1100..=0x115F).contains(&u)
        || (0x2E80..=0x303E).contains(&u)
        || (0x3040..=0xA4CF).contains(&u)
        || (0xAC00..=0xD7A3).contains(&u)
        || (0xF900..=0xFAFF).contains(&u)
        || (0xFE10..=0xFE6F).contains(&u)
        || (0xFF01..=0xFF60).contains(&u)
        || (0xFFE0..=0xFFE6).contains(&u)
        || (0x1F300..=0x1FAFF).contains(&u)
    {
        2
    } else {
        1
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
        (CoreStatus::Stopped, None) => (format!("○ {}", t!("status.stopped")), LABEL_FG),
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
        Span::raw(" "),
        Span::styled(badge, Style::default().fg(badge_color).add_modifier(Modifier::BOLD)),
        Span::raw("   "),
        Span::styled(format!("{}: ", t!("hdr.mode")), Style::default().fg(LABEL_FG)),
        Span::styled(format!("[{mode_text}]"), Style::default().fg(Color::LightCyan).add_modifier(Modifier::BOLD)),
        Span::raw("   "),
        Span::styled(format!("{}: ", t!("hdr.node")), Style::default().fg(LABEL_FG)),
        Span::styled(active_node, Style::default().fg(Color::White).add_modifier(Modifier::BOLD)),
        Span::raw("   "),
        Span::styled(
            format!("↑ {}/s  ↓ {}/s", fmt_bytes(app.traffic.up), fmt_bytes(app.traffic.down)),
            Style::default().fg(Color::Indexed(252)),
        ),
    ]);

    let pill = |label: &str, on: bool| -> Vec<Span<'static>> {
        vec![
            Span::styled(format!("{label}: "), Style::default().fg(LABEL_FG)),
            Span::styled(
                if on { t!("status.on") } else { t!("status.off") }.to_string(),
                Style::default().fg(if on { Color::Green } else { MUTED_FG }).add_modifier(if on {
                    Modifier::BOLD
                } else {
                    Modifier::empty()
                }),
            ),
            Span::raw("   "),
        ]
    };

    let (tp_text, tp_col) = match TransparentMode::from_settings(&s) {
        TransparentMode::Tproxy => (format!("TProxy (:{} )", s.tproxy_port).replace(" )", ")"), Color::Green),
        TransparentMode::Tun => ("TUN".to_string(), Color::Green),
        TransparentMode::Off => (t!("status.off").to_string(), MUTED_FG),
    };

    let mut line2_spans = vec![
        Span::raw(" "),
        Span::styled(format!("{}: ", t!("hdr.port")), Style::default().fg(LABEL_FG)),
        Span::styled(format!("{listen_host}:{}", s.mixed_port), Style::default().fg(Color::Yellow)),
        Span::raw("   "),
        Span::styled(format!("{}: ", t!("hdr.tp")), Style::default().fg(LABEL_FG)),
        Span::styled(
            tp_text,
            Style::default().fg(tp_col).add_modifier(if tp_col == Color::Green {
                Modifier::BOLD
            } else {
                Modifier::empty()
            }),
        ),
        Span::raw("   "),
    ];
    line2_spans.extend(pill(t!("hdr.shell"), shell_on));
    match docker_state {
        DockerProxyState::Enabled(_) => line2_spans.extend(pill(t!("hdr.docker"), true)),
        DockerProxyState::Disabled => line2_spans.extend(pill(t!("hdr.docker"), false)),
        DockerProxyState::Unavailable => {}
    }
    line2_spans.extend(pill(t!("hdr.boot"), boot_on));
    line2_spans.push(Span::styled(core_ver, Style::default().fg(LABEL_FG)));

    let line3 = if let CoreStatus::Failed(err) = &status {
        Line::from(Span::styled(format!(" Error: {err}"), Style::default().fg(Color::Red)))
    } else {
        Line::from(vec![
            Span::styled(format!(" {}: ", t!("hdr.preset")), Style::default().fg(LABEL_FG)),
            Span::styled(active_preset_label(&app.engine), Style::default().fg(Color::LightCyan)),
            Span::raw("   "),
            Span::styled(format!("{}: ", t!("hdr.fallback")), Style::default().fg(LABEL_FG)),
            Span::styled(active_fallback_short(&app.engine), Style::default().fg(Color::Yellow)),
            Span::raw("   "),
            Span::styled(
                t!(
                    "hdr.nodes_summary",
                    app.engine.total_nodes(),
                    app.engine.subscriptions().len()
                ),
                Style::default().fg(LABEL_FG),
            ),
        ])
    };

    let block = Block::default()
        .borders(Borders::ALL)
        .border_style(Style::default().fg(Color::Cyan))
        .title(Span::styled(
            format!(" BoxPilot TUI v{} ", env!("CARGO_PKG_VERSION")),
            Style::default().fg(Color::LightCyan).add_modifier(Modifier::BOLD),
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
        ('2', t!("menu.2"), t!("menu.2.desc"), Color::LightCyan),
        ('3', t!("menu.3"), t!("menu.3.desc"), Color::LightCyan),
        ('4', t!("menu.4"), t!("menu.4.desc"), Color::LightCyan),
        ('5', t!("menu.5"), t!("menu.5.desc"), Color::LightCyan),
        ('6', t!("menu.6"), t!("menu.6.desc"), Color::LightCyan),
        ('7', t!("menu.7"), t!("menu.7.desc"), Color::LightCyan),
        ('8', t!("menu.8"), t!("menu.8.desc"), Color::LightCyan),
        ('9', t!("menu.9"), t!("menu.9.desc"), Color::LightCyan),
        ('0', t!("menu.0"), t!("menu.0.desc"), Color::Indexed(250)),
    ];

    let items: Vec<ListItem> = entries
        .iter()
        .enumerate()
        .map(|(i, (key, title, desc, color))| {
            let selected = i == app.main_cursor;
            let padded_title = pad_display(title, 34);
            if selected {
                ListItem::new(Line::from(vec![
                    Span::styled(
                        format!(" ▸ [{key}] {padded_title} "),
                        Style::default().fg(Color::Black).bg(Color::Cyan).add_modifier(Modifier::BOLD),
                    ),
                    Span::styled(format!(" {desc}"), Style::default().fg(Color::White)),
                ]))
            } else {
                ListItem::new(Line::from(vec![
                    Span::styled(format!("   [{key}] "), Style::default().fg(*color).add_modifier(Modifier::BOLD)),
                    Span::styled(format!("{padded_title} "), Style::default().fg(Color::White)),
                    Span::styled(format!(" {desc}"), Style::default().fg(LABEL_FG)),
                ]))
            }
        })
        .collect();

    let block = Block::default()
        .borders(Borders::ALL)
        .title(format!(" {} ", t!("menu.title")));
    frame.render_widget(List::new(items).block(block), area);
}

fn pad_display(s: &str, target_cols: usize) -> String {
    let w = display_width(s);
    if w >= target_cols {
        s.to_string()
    } else {
        format!("{s}{}", " ".repeat(target_cols - w))
    }
}

fn draw_nodes(frame: &mut Frame, app: &App, area: Rect) {
    let groups = app.visible_groups();
    if groups.is_empty() {
        let block = Block::default().borders(Borders::ALL).title(format!(" {} ", t!("menu.3")));
        frame.render_widget(
            Paragraph::new(format!("\n  {}", t!("nodes.empty")))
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
        .highlight_style(Style::default().fg(Color::LightCyan).add_modifier(Modifier::BOLD));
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
        Paragraph::new(t!("nodes.bar", strat_label, region, filter_info))
            .style(Style::default().fg(Color::Indexed(252))),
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
                ("-".into(), LABEL_FG)
            };

            let speed_str = if app.engine.is_speed_testing(&m.name) {
                " [testing…]".to_string()
            } else if let Some(sp) = app.engine.speed(&m.name).and_then(|r| r.bytes_per_sec) {
                format!(" [{}/s]", fmt_bytes(sp))
            } else {
                String::new()
            };

            let row_text = format!(
                " {} {} {:<4} {:<38} {:<11} {:>8}{}",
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
                        Style::default().fg(if active { Color::Green } else { LABEL_FG }),
                    ),
                    Span::styled(format!("{cc:<4} "), Style::default().fg(Color::LightBlue)),
                    Span::styled(
                        format!("{:<38} ", truncate_str(&m.name, 38)),
                        Style::default().fg(if active { Color::Green } else { Color::White }),
                    ),
                    Span::styled(format!("{:<11} ", m.protocol), Style::default().fg(LABEL_FG)),
                    Span::styled(format!("{lat_str:>8}"), Style::default().fg(lat_col)),
                    Span::styled(speed_str, Style::default().fg(Color::LightMagenta)),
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
            Paragraph::new(format!("\n  {}", t!("subs.empty")))
                .style(Style::default().fg(Color::Indexed(252)))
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
        .title(format!(" Local Nodes ({}) ", nodes.len()));
    if nodes.is_empty() {
        frame.render_widget(
            Paragraph::new(format!("\n  {}", t!("local.empty")))
                .style(Style::default().fg(Color::Indexed(252)))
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
    let cur_fallback = FallbackPolicy::from_settings(&s);
    let custom_count = app.engine.custom_rules_parsed().len();
    let providers = app.engine.rule_providers();

    let pradio = |p: TuiRulePreset| if cur_preset == p { "(●)" } else { "( )" };
    let fradio = |f: FallbackPolicy| if cur_fallback == f { "(●)" } else { "( )" };
    let chk = |on: bool| if on { "[✓]" } else { "[ ]" };

    // Each entry: `(Option<&str section_banner>, row_text, has_error)`
    let mut rows: Vec<(Option<&str>, String, bool)> = vec![
        (
            Some(t!("rules.sec.preset")),
            format!("[1] {} {} — {}", pradio(TuiRulePreset::ServerDevOps), t!("preset.server"), t!("preset.server.desc")),
            false,
        ),
        (
            None,
            format!("[2] {} {} — {}", pradio(TuiRulePreset::Daily), t!("preset.daily"), t!("preset.daily.desc")),
            false,
        ),
        (
            None,
            format!("[3] {} {} — {}", pradio(TuiRulePreset::CustomOnly), t!("preset.custom"), t!("preset.custom.desc")),
            false,
        ),
        (
            Some(t!("rules.sec.fallback")),
            format!("[f] {} {}", fradio(FallbackPolicy::BypassCn), t!("fallback.bypass_cn")),
            false,
        ),
        (
            None,
            format!("    {} {}", fradio(FallbackPolicy::DirectOnly), t!("fallback.direct")),
            false,
        ),
        (
            None,
            format!("    {} {}", fradio(FallbackPolicy::ProxyAll), t!("fallback.proxy")),
            false,
        ),
        (None, format!("{} {}", chk(s.block_ads), t!("rules.ads")), false),
        (None, t!("rules.edit_custom", custom_count), false),
        (None, t!("rules.import_set").to_string(), false),
    ];

    for p in &providers {
        let state = if p.enabled { "[✓]" } else { "[ ]" };
        let err = p
            .last_error
            .as_deref()
            .map(|e| format!(" (ERR: {})", truncate_str(e, 24)))
            .unwrap_or_default();
        let desc = if p.description.is_empty() {
            truncate_str(&p.source, 36)
        } else {
            p.description.clone()
        };
        rows.push((
            None,
            format!(
                "  {state} {}{err}",
                t!(
                    "rules.provider_item",
                    pad_display(&truncate_str(&p.name, 22), 22),
                    format!("{:<6}", p.target),
                    desc
                )
            ),
            p.last_error.is_some(),
        ));
    }

    // Build visual lines while tracking exact visual index of `app.rules_cursor` so scrolling stays 100% accurate.
    let mut visual: Vec<ListItem> = Vec::new();
    let mut cursor_visual_idx = 0usize;
    for (i, (banner, text, has_err)) in rows.into_iter().enumerate() {
        if let Some(hdr) = banner {
            visual.push(ListItem::new(Line::from(Span::styled(
                format!("   {hdr}"),
                Style::default().fg(Color::LightBlue).add_modifier(Modifier::BOLD),
            ))));
        }
        if i == app.rules_cursor {
            cursor_visual_idx = visual.len();
        }
        let prefix = if i == app.rules_cursor { " ▸ " } else { "   " };
        visual.push(row_item(i == app.rules_cursor, format!("{prefix}{text}"), has_err));
    }

    let visible_h = area.height.saturating_sub(2) as usize;
    let offset = scroll_offset(cursor_visual_idx, visible_h);
    let shown: Vec<ListItem> = visual.into_iter().skip(offset).take(visible_h.max(1)).collect();

    frame.render_widget(
        List::new(shown).block(Block::default().borders(Borders::ALL).title(format!(" {} ", t!("menu.5")))),
        area,
    );
}

fn draw_intake(frame: &mut Frame, app: &App, area: Rect) {
    let s = app.engine.settings();
    let shell_on = is_shell_proxy_enabled(app.engine.paths());
    let docker = docker_proxy_state();
    let tun_ok = app.engine.tun_permitted();
    let tp_mode = TransparentMode::from_settings(&s);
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
    let chk = |on: bool| if on { "[✓]" } else { "[ ]" };

    let docker_label = match docker {
        DockerProxyState::Enabled(url) => format!("[✓] {}", t!("intake.docker.on", url)),
        DockerProxyState::Disabled => format!("[ ] {}", t!("intake.docker.off")),
        DockerProxyState::Unavailable => format!("[-] {}", t!("intake.docker.na")),
    };

    let priv_label = if tun_ok { t!("tp.priv.ok") } else { t!("tp.priv.need") };

    let rows: [(Option<&str>, String); 8] = [
        (
            Some(t!("intake.sec.tp")),
            format!("{} {}", radio(tp_mode == TransparentMode::Tproxy, tproxy_ok), t!("tp.tproxy")),
        ),
        (
            None,
            format!(
                "{} {}",
                radio(tp_mode == TransparentMode::Tun, true),
                t!("tp.tun", s.tun_stack.as_str(), priv_label)
            ),
        ),
        (
            None,
            format!("{} {}", radio(tp_mode == TransparentMode::Off, true), t!("tp.off")),
        ),
        (
            Some(t!("intake.sec.env")),
            format!("{} {}", chk(shell_on), t!("intake.shell")),
        ),
        (None, t!("intake.copy_env", s.mixed_port)),
        (None, docker_label),
        (None, t!("intake.grant_tun", priv_label)),
        (None, format!("{} {}", chk(s.allow_lan), t!("intake.lan", s.mixed_port))),
    ];

    let mut items = Vec::new();
    for (i, (banner, text)) in rows.into_iter().enumerate() {
        if let Some(hdr) = banner {
            items.push(ListItem::new(Line::from(Span::styled(
                format!("   {hdr}"),
                Style::default().fg(Color::LightBlue).add_modifier(Modifier::BOLD),
            ))));
        }
        let prefix = if i == app.intake_cursor { " ▸ " } else { "   " };
        items.push(row_item(i == app.intake_cursor, format!("{prefix}{text}"), false));
    }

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
    let init = detect_init_system().map(|i| i.label()).unwrap_or(t!("status.na"));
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
                .block(Block::default().borders(Borders::ALL).title(t!("core.box_title"))),
                chunks[0],
            );
        }
    }

    let chk = |on: bool| if on { "[✓]" } else { "[ ]" };
    let yn = |on: bool| if on { t!("common.yes") } else { t!("common.no") };
    let rows = [
        t!("core.download").to_string(),
        format!("{} {}", chk(s.core_prerelease), t!("core.prerelease")),
        t!("core.check").to_string(),
        t!("core.detect").to_string(),
        t!(
            "core.custom_path",
            if s.core_path.is_empty() { t!("core.managed_default") } else { &s.core_path }
        ),
        t!(
            "core.mirror",
            if s.github_mirror.is_empty() { t!("core.direct") } else { &s.github_mirror }
        ),
        format!("{} {}", chk(boot), t!("core.boot", init)),
        t!("core.install_path", yn(is_installed_in_path()), yn(has_bp_alias())),
        t!(
            "core.self_update",
            if app.self_update_status.is_empty() {
                format!("v{}", env!("CARGO_PKG_VERSION"))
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
    let chk = |on: bool| if on { t!("status.on") } else { t!("status.off") };
    let rows = [
        t!("set.mixed_port", s.mixed_port),
        t!("set.tproxy_port", s.tproxy_port),
        t!("set.api_port", s.clash_api_port),
        t!("set.udp", chk(s.proxy_udp)),
        t!("set.block_quic", chk(s.block_quic)),
        t!("set.tun_stack", s.tun_stack.as_str()),
        t!("set.tun_strict", chk(s.tun_strict_route)),
        t!("set.tun_mtu", s.tun_mtu),
        t!("set.dns_remote", s.dns_remote),
        t!("set.dns_direct", s.dns_direct),
        t!("set.fakeip", chk(s.fake_ip)),
        t!("set.ipv6", chk(s.ipv6)),
        t!("set.lang", s.language.native_name()),
        t!("set.wizard").to_string(),
        t!("set.reset", app.engine.paths().root.display()),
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
            row_item(i == app.settings_cursor, format!("{prefix}{text}"), i == 14)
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
                LogLevel::Debug | LogLevel::Trace => LABEL_FG,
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

fn draw_footer(frame: &mut Frame, app: &App, hint_lines: Vec<Line<'static>>, area: Rect) {
    let mut lines = Vec::with_capacity(hint_lines.len() + 1);
    if let Some(toast) = &app.toast {
        let col = match toast.kind {
            NoticeKind::Success => Color::Green,
            NoticeKind::Warning => Color::Yellow,
            NoticeKind::Error => Color::Red,
            NoticeKind::Info => Color::LightCyan,
        };
        lines.push(Line::from(Span::styled(
            format!(" ✦ {}", toast.text),
            Style::default().fg(col).add_modifier(Modifier::BOLD),
        )));
    }
    lines.extend(hint_lines);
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
                    .style(Style::default().fg(Color::Indexed(252))),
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
            let area = centered_rect(62, 7, frame.area());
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
                Line::from(vec![
                    Span::raw("  "),
                    Span::styled("[Enter / Y]", Style::default().fg(Color::Yellow).add_modifier(Modifier::BOLD)),
                    Span::styled(format!(" {}     ", t!("btn.confirm")), Style::default().fg(Color::White)),
                    Span::styled("[Esc / N]", Style::default().fg(Color::LightCyan).add_modifier(Modifier::BOLD)),
                    Span::styled(format!(" {}", t!("btn.cancel")), Style::default().fg(Color::White)),
                ]),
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

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn footer_hint_wraps_without_truncating_last_item() {
        let hint = "[1/2/3] 切换预设  [f] 切换兜底策略  [e] 编辑自定义规则  [n] 快加规则  [a] 导入规则集  [Space] 开关  [Esc] 返回";
        let lines = styled_hint_lines(hint, 88);
        assert!(lines.len() >= 2);
        let joined: String = lines
            .iter()
            .flat_map(|l| l.spans.iter().map(|s| s.content.as_ref()))
            .collect();
        assert!(joined.contains("[Esc]"));
        assert!(joined.contains("返回"));
    }
}

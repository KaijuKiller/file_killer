//! Drawing.

use crate::app::{App, CredTarget, Focus, MainView, Modal, NetRow, PreviewInfo, SideItem, HELP};
use crate::config::{SortKey, ViewMode};
use crate::icons::{self, Kind};
use crate::fs_ops;
use crate::preview::{self, ThumbData, ThumbKey};
use crate::theme::{Theme, OPTIONS_BTN_BG, OPTIONS_BTN_FG, THEMES};
use ratatui::layout::{Alignment, Constraint, Layout, Rect};
use ratatui::style::{Modifier, Style};
use ratatui::text::{Line, Span, Text};
use ratatui::widgets::{
    Block, BorderType, Borders, Cell, Clear, List, ListItem, Paragraph, Row, Scrollbar, ScrollbarOrientation, ScrollbarState, Table, Wrap,
};
use unicode_width::UnicodeWidthChar;
use ratatui::Frame;
use std::path::{Path, PathBuf};
use std::time::{SystemTime, UNIX_EPOCH};

pub const SIZE_W: u16 = 10;
pub const DATE_W: u16 = 16;
/// The Modified column is only shown when the table is at least this wide.
pub const DATE_MIN_TABLE_W: u16 = 50;
/// Minimum width of an icon-view tile, and the row pitch (3 art + 2 label + 1 gap).
pub const TILE_W: u16 = 14;
pub const TILE_H: u16 = 6;

fn spinner() -> char {
    const S: [char; 10] = ['⠋', '⠙', '⠹', '⠸', '⠼', '⠴', '⠦', '⠧', '⠇', '⠏'];
    let ms = SystemTime::now().duration_since(UNIX_EPOCH).map(|d| d.as_millis()).unwrap_or(0);
    S[(ms / 100) as usize % S.len()]
}

fn block<'a>(t: &Theme, title: &'a str, focused: bool) -> Block<'a> {
    Block::default()
        .borders(Borders::ALL)
        .border_type(BorderType::Rounded)
        .border_style(Style::default().fg(if focused { t.border_focus } else { t.border }))
        .title(Span::styled(
            title,
            Style::default().fg(if focused { t.header } else { t.dim }).add_modifier(Modifier::BOLD),
        ))
        .style(Style::default().bg(t.bg).fg(t.fg))
}

pub fn draw(f: &mut Frame, app: &mut App) {
    let t = app.theme();
    let area = f.area();
    app.image_slot = None;
    app.layout.modal_items.clear();
    app.layout.modal = Rect::default();
    app.layout.tiles.clear();
    app.layout.cursor_rect = Rect::default();
    f.render_widget(Block::default().style(Style::default().bg(t.bg).fg(t.fg)), area);

    let rows = Layout::vertical([Constraint::Length(3), Constraint::Min(5), Constraint::Length(1), Constraint::Length(1)]).split(area);
    draw_topbar(f, app, rows[0]);

    let mid = rows[1];
    let side_w = if mid.width < 60 { 0 } else { 26.min(mid.width / 4).max(18) };
    let show_preview = app.cfg.show_preview && mid.width >= 90;
    let cols = if show_preview {
        Layout::horizontal([Constraint::Length(side_w), Constraint::Min(30), Constraint::Percentage(34)]).split(mid)
    } else {
        Layout::horizontal([Constraint::Length(side_w), Constraint::Min(30), Constraint::Length(0)]).split(mid)
    };
    if side_w > 0 {
        draw_sidebar(f, app, cols[0]);
    } else {
        app.layout.sidebar = Rect::default();
    }
    match app.main_view {
        MainView::Files => draw_files(f, app, cols[1]),
        MainView::Network => draw_network(f, app, cols[1]),
    }
    if show_preview {
        draw_preview(f, app, cols[2]);
    } else {
        app.layout.preview = Rect::default();
    }
    draw_status(f, app, rows[2]);
    draw_hints(f, app, rows[3]);

    if !matches!(app.modal, Modal::None) {
        app.image_slot = None;
        draw_modal(f, app, area);
    }
}

// ---------------------------------------------------------------------------
// top bar
// ---------------------------------------------------------------------------

fn draw_topbar(f: &mut Frame, app: &mut App, area: Rect) {
    let t = app.theme();
    let parts = Layout::horizontal([Constraint::Min(20), Constraint::Length(15)]).split(area);

    let blk = Block::default()
        .borders(Borders::ALL)
        .border_type(BorderType::Rounded)
        .border_style(Style::default().fg(t.border))
        .title(Span::styled(" file_killer ", Style::default().fg(t.accent).add_modifier(Modifier::BOLD)))
        .style(Style::default().bg(t.bg));
    let inner = blk.inner(parts[0]);
    f.render_widget(blk, parts[0]);

    let btn = Style::default().fg(t.fg).add_modifier(Modifier::BOLD);
    let on = Style::default().bg(t.accent).fg(t.sel_fg).add_modifier(Modifier::BOLD);
    let icons_on = app.cfg.view_mode == ViewMode::Icons;
    let mut spans = vec![
        Span::styled(" ◀ ", btn),
        Span::styled(" ▶ ", btn),
        Span::styled(" ▲ ", btn),
        Span::styled(" │ ", Style::default().fg(t.border)),
        Span::styled(" ▦ ", if icons_on { on } else { btn }),
        Span::styled(" ≡ ", if icons_on { btn } else { on }),
        Span::styled(" │ ", Style::default().fg(t.border)),
    ];
    app.layout.back_btn = Rect::new(inner.x, inner.y, 3, 1);
    app.layout.fwd_btn = Rect::new(inner.x + 3, inner.y, 3, 1);
    app.layout.up_btn = Rect::new(inner.x + 6, inner.y, 3, 1);
    app.layout.icons_btn = Rect::new(inner.x + 12, inner.y, 3, 1);
    app.layout.details_btn = Rect::new(inner.x + 15, inner.y, 3, 1);
    app.layout.crumbs.clear();

    let start_x = inner.x + 21;
    let avail = inner.width.saturating_sub(21) as usize;
    if app.main_view == MainView::Network {
        spans.push(Span::styled("Network ", Style::default().fg(t.accent).add_modifier(Modifier::BOLD)));
        spans.push(Span::styled("(SMB)", Style::default().fg(t.dim)));
    } else {
        // breadcrumbs
        let mut crumbs: Vec<(String, PathBuf)> = vec![("/".into(), PathBuf::from("/"))];
        let mut acc = PathBuf::from("/");
        for c in app.cwd.components().skip(1) {
            acc.push(c);
            crumbs.push((c.as_os_str().to_string_lossy().into_owned(), acc.clone()));
        }
        let width = |cs: &[(String, PathBuf)]| cs.iter().map(|(n, _)| n.chars().count() + 1).sum::<usize>();
        let mut first = 0;
        while first + 1 < crumbs.len() && width(&crumbs[first..]) + 2 > avail {
            first += 1;
        }
        let mut x = start_x;
        if first > 0 {
            spans.push(Span::styled("… ", Style::default().fg(t.dim)));
            x += 2;
        }
        let last = crumbs.len() - 1;
        for (i, (name, path)) in crumbs.iter().enumerate().skip(first) {
            let w = name.chars().count() as u16;
            let style = if i == last {
                Style::default().fg(t.accent).add_modifier(Modifier::BOLD)
            } else {
                Style::default().fg(t.fg)
            };
            spans.push(Span::styled(name.clone(), style));
            app.layout.crumbs.push((Rect::new(x, inner.y, w, 1), path.clone()));
            x += w;
            if i != last && i != 0 {
                spans.push(Span::styled("/", Style::default().fg(t.dim)));
                x += 1;
            }
        }
    }
    f.render_widget(Paragraph::new(Line::from(spans)), inner);

    // The red options button with a cog.
    let b = parts[1];
    let bstyle = Style::default().bg(OPTIONS_BTN_BG).fg(OPTIONS_BTN_FG).add_modifier(Modifier::BOLD);
    let btn_block = Block::default()
        .borders(Borders::ALL)
        .border_type(BorderType::Rounded)
        .border_style(bstyle)
        .style(bstyle);
    let open = matches!(app.modal, Modal::Options { .. } | Modal::Themes { .. });
    let label = if open { "⚙ Options ▾" } else { "⚙ Options" };
    f.render_widget(Paragraph::new(label).alignment(Alignment::Center).block(btn_block), b);
    app.layout.options_btn = b;
}

// ---------------------------------------------------------------------------
// sidebar
// ---------------------------------------------------------------------------

fn draw_sidebar(f: &mut Frame, app: &mut App, area: Rect) {
    let t = app.theme();
    let focused = app.focus == Focus::Sidebar;
    let blk = block(&t, " Places ", focused);
    let inner = blk.inner(area);
    f.render_widget(blk, area);
    app.layout.sidebar = inner;

    let w = inner.width as usize;
    let trash = fs_ops::trash_files_dir();
    let items: Vec<ListItem> = app
        .sidebar
        .iter()
        .map(|it| {
            let (icon, label, path, extra): (&str, String, Option<PathBuf>, Option<Span>) = match it {
                SideItem::Header(h) => {
                    return ListItem::new(Line::from(Span::styled(
                        h.to_uppercase(),
                        Style::default().fg(t.dim).add_modifier(Modifier::BOLD),
                    )));
                }
                SideItem::Place { label, icon, path, .. } => (icon, label.clone(), Some(path.clone()), None),
                SideItem::Trash => {
                    let n = std::fs::read_dir(&trash).map(|r| r.count()).unwrap_or(0);
                    let extra = (n > 0).then(|| Span::styled(format!(" {n}"), Style::default().fg(t.dim)));
                    ("✕", "Trash".into(), Some(trash.clone()), extra)
                }
                SideItem::Network => {
                    let extra = app.scanning.then(|| Span::styled(format!(" {}", spinner()), Style::default().fg(t.accent)));
                    ("⇄", "Network".into(), None, extra)
                }
                SideItem::Mount(i) => match app.mounts.get(*i) {
                    Some(m) => ("⛁", m.label(), Some(m.path.clone()), None),
                    None => ("⛁", "?".into(), None, None),
                },
            };
            let active = match (it, &path) {
                (SideItem::Network, _) => app.main_view == MainView::Network,
                (_, Some(p)) => app.main_view == MainView::Files && &app.cwd == p,
                _ => false,
            };
            let style = if active {
                Style::default().fg(t.accent).add_modifier(Modifier::BOLD)
            } else {
                Style::default().fg(t.fg)
            };
            let mut text = format!(" {icon} {label}");
            let max = w.saturating_sub(1);
            if text.chars().count() > max {
                text = text.chars().take(max.saturating_sub(1)).collect::<String>() + "…";
            }
            let mut spans = vec![Span::styled(text, style)];
            if let Some(e) = extra {
                spans.push(e);
            }
            ListItem::new(Line::from(spans))
        })
        .collect();
    let hl = if focused {
        Style::default().bg(t.sel_bg).fg(t.sel_fg).add_modifier(Modifier::BOLD)
    } else {
        Style::default()
    };
    let list = List::new(items).highlight_style(hl);
    if focused {
        f.render_stateful_widget(list, inner, &mut app.side_state);
    } else {
        // keep the scroll offset but don't show the cursor
        let mut st = app.side_state.clone();
        st.select(None);
        *st.offset_mut() = app.side_state.offset();
        f.render_stateful_widget(list, inner, &mut st);
    }
}

// ---------------------------------------------------------------------------
// file list
// ---------------------------------------------------------------------------

fn draw_files(f: &mut Frame, app: &mut App, area: Rect) {
    let t = app.theme();
    let focused = app.focus == Focus::Main;
    let title = format!(
        " {} ",
        if app.in_trash() {
            "Trash".to_string()
        } else {
            app.cwd.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_else(|| "/".into())
        }
    );
    let mut right = format!(" {} items ", app.view.len());
    if !app.marked.is_empty() {
        right = format!(" {} marked ·{right}", app.marked.len());
    }
    let mut blk = block(&t, &title, focused).title(Line::from(Span::styled(right, Style::default().fg(t.dim))).right_aligned());
    if !app.filter.is_empty() {
        blk = blk.title_bottom(Line::from(Span::styled(
            format!(" filter: {} (Esc clears) ", app.filter),
            Style::default().fg(t.marked).add_modifier(Modifier::BOLD),
        )));
    }
    let inner = blk.inner(area);
    f.render_widget(blk, area);
    app.layout.main = inner;

    if app.view.is_empty() {
        let msg = if !app.filter.is_empty() {
            "No items match the filter"
        } else if app.in_trash() {
            "Trash is empty"
        } else {
            "This folder is empty"
        };
        let p = Paragraph::new(vec![Line::raw(""), Line::styled(msg, Style::default().fg(t.dim))]).alignment(Alignment::Center);
        f.render_widget(p, inner);
        return;
    }
    if app.cfg.view_mode == ViewMode::Icons {
        draw_icons(f, app, inner);
        return;
    }

    let show_date = inner.width >= DATE_MIN_TABLE_W;
    let arrow = if app.cfg.sort_reverse { " ▼" } else { " ▲" };
    let hdr = |label: &str, key: SortKey| {
        let s = if app.cfg.sort_key == key { format!("{label}{arrow}") } else { label.to_string() };
        Cell::from(s)
    };
    let mut header_cells = vec![hdr("  Name", SortKey::Name), hdr("      Size", SortKey::Size)];
    if show_date {
        header_cells.push(hdr("Modified", SortKey::Modified));
    }
    let header = Row::new(header_cells).style(Style::default().fg(t.header).add_modifier(Modifier::BOLD));

    let cut: std::collections::HashSet<&PathBuf> = if app.clip_cut { app.clipboard.iter().collect() } else { Default::default() };
    let in_trash = app.in_trash();
    let rows: Vec<Row> = app
        .view
        .iter()
        .map(|&i| {
            let e = &app.entries[i];
            let marked = app.marked.contains(&e.path);
            let kind = icons::kind_of(e);
            let mut style = if e.broken_link {
                Style::default().fg(t.error)
            } else if e.is_symlink {
                Style::default().fg(t.link)
            } else if e.is_dir {
                Style::default().fg(t.dir).add_modifier(Modifier::BOLD)
            } else if e.is_exec() {
                Style::default().fg(t.exec)
            } else {
                Style::default().fg(t.fg)
            };
            if cut.contains(&e.path) {
                style = style.fg(t.dim).add_modifier(Modifier::ITALIC);
            }
            let mark = if marked {
                Span::styled("● ", Style::default().fg(t.marked).add_modifier(Modifier::BOLD))
            } else {
                Span::raw("  ")
            };
            let mut name = e.name.clone();
            if e.is_dir {
                name.push('/');
            }
            if in_trash {
                if let Some(o) = fs_ops::trash_original_path(&e.path) {
                    name.push_str(&format!("  ← {}", o.parent().map(|p| p.display().to_string()).unwrap_or_default()));
                }
            }
            let name_style = if marked { style.fg(t.marked) } else { style };
            let size = if e.is_dir { "—".to_string() } else { fs_ops::human_size(e.size) };
            let mut cells = vec![
                Cell::from(Line::from(vec![
                    mark,
                    Span::styled(format!("{} ", kind.glyph()), Style::default().fg(if cut.contains(&e.path) { t.dim } else { kind.color(&t) })),
                    Span::styled(name, name_style),
                ])),
                Cell::from(Line::from(Span::styled(size, Style::default().fg(t.dim))).alignment(Alignment::Right)),
            ];
            if show_date {
                cells.push(Cell::from(Span::styled(fs_ops::format_time(e.modified), Style::default().fg(t.dim))));
            }
            Row::new(cells)
        })
        .collect();

    let mut widths = vec![Constraint::Min(10), Constraint::Length(SIZE_W)];
    if show_date {
        widths.push(Constraint::Length(DATE_W));
    }
    let hl = if focused {
        Style::default().bg(t.sel_bg).fg(t.sel_fg).add_modifier(Modifier::BOLD)
    } else {
        Style::default().bg(t.border)
    };
    let table = Table::new(rows, widths).header(header).column_spacing(1).row_highlight_style(hl);
    f.render_stateful_widget(table, inner, &mut app.table);
    if let Some(sel) = app.table.selected() {
        let row = sel.saturating_sub(app.table.offset()) as u16;
        if row + 1 < inner.height {
            app.layout.cursor_rect = Rect::new(inner.x, inner.y + 1 + row, inner.width, 1);
        }
    }
}

/// Split a file name into at most two lines of `w` cells for an icon label,
/// breaking after a space, dot, dash or underscore when possible and eliding
/// the middle of the second line so the extension stays visible.
fn wrap_label(name: &str, w: usize) -> Vec<String> {
    let cw = |c: &char| c.width().unwrap_or(0);
    let width = |cs: &[char]| cs.iter().map(cw).sum::<usize>();
    let chars: Vec<char> = name.chars().collect();
    if width(&chars) <= w {
        return vec![name.to_string()];
    }
    let mut cut = 0;
    let mut used = 0;
    for (i, c) in chars.iter().enumerate() {
        if used + cw(c) > w {
            break;
        }
        used += cw(c);
        cut = i + 1;
    }
    if let Some(pos) = chars[..cut].iter().rposition(|c| matches!(c, ' ' | '.' | '-' | '_')) {
        if pos + 1 >= cut / 2 && pos + 1 < cut {
            cut = pos + 1;
        }
    }
    let first: String = chars[..cut].iter().collect::<String>().trim_end().to_string();
    let rest = &chars[cut..];
    let second: String = if width(rest) <= w {
        rest.iter().collect()
    } else {
        // head … tail, keeping up to 6 cells of the end (usually the extension)
        let mut tail: Vec<char> = Vec::new();
        for c in rest.iter().rev() {
            if width(&tail) + cw(c) > 6.min(w.saturating_sub(2)) {
                break;
            }
            tail.insert(0, *c);
        }
        let room = w.saturating_sub(width(&tail) + 1);
        let mut head = String::new();
        let mut hw = 0;
        for c in rest {
            if hw + cw(c) > room {
                break;
            }
            hw += cw(c);
            head.push(*c);
        }
        format!("{head}…{}", tail.iter().collect::<String>())
    };
    vec![first, second]
}

/// Dolphin-style icon grid.
fn draw_icons(f: &mut Frame, app: &mut App, inner: Rect) {
    let t = app.theme();
    let focused = app.focus == Focus::Main;
    let grid_w = inner.width.saturating_sub(1); // last column is the scrollbar
    let cols = (grid_w / TILE_W).max(1) as usize;
    let tile_w = (grid_w / cols as u16).max(1);
    let rows_vis = ((inner.height + 1) / TILE_H).max(1) as usize;
    let total_rows = app.view.len().div_ceil(cols);
    let sel = app.table.selected().unwrap_or(0);
    let sel_row = sel / cols;
    if sel_row < app.icon_offset {
        app.icon_offset = sel_row;
    }
    if sel_row >= app.icon_offset + rows_vis {
        app.icon_offset = sel_row + 1 - rows_vis;
    }
    app.icon_offset = app.icon_offset.min(total_rows.saturating_sub(rows_vis));
    app.icon_cols = cols;
    app.icon_rows = rows_vis;

    let cut: std::collections::HashSet<&PathBuf> = if app.clip_cut { app.clipboard.iter().collect() } else { Default::default() };
    let mut tiles = Vec::new();
    let mut cursor = Rect::default();
    for vr in 0..rows_vis {
        let y = inner.y + vr as u16 * TILE_H;
        if y >= inner.y + inner.height {
            break;
        }
        let h = (TILE_H - 1).min(inner.y + inner.height - y);
        for c in 0..cols {
            let idx = (app.icon_offset + vr) * cols + c;
            if idx >= app.view.len() {
                break;
            }
            let e = &app.entries[app.view[idx]];
            let r = Rect::new(inner.x + c as u16 * tile_w, y, tile_w, h);
            let kind = icons::kind_of(e);
            let selected = idx == sel;
            let marked = app.marked.contains(&e.path);
            let is_cut = cut.contains(&e.path);
            let bg = if selected {
                if focused { t.sel_bg } else { t.border }
            } else {
                t.bg
            };
            let base = Style::default().bg(bg);
            f.render_widget(Block::default().style(base), r);

            let icon_fg = if is_cut { t.dim } else { kind.color(&t) };
            let mut lines: Vec<Line> = icons::art(kind, e)
                .into_iter()
                .map(|l| Line::from(Span::styled(l, base.fg(icon_fg))))
                .collect();
            let label_style = if selected {
                base.fg(t.sel_fg).add_modifier(Modifier::BOLD)
            } else if marked {
                base.fg(t.marked).add_modifier(Modifier::BOLD)
            } else if is_cut {
                base.fg(t.dim).add_modifier(Modifier::ITALIC)
            } else if kind == Kind::Folder {
                base.fg(t.fg).add_modifier(Modifier::BOLD)
            } else {
                base.fg(t.fg)
            };
            for l in wrap_label(&e.name, tile_w.saturating_sub(2) as usize) {
                lines.push(Line::from(Span::styled(l, label_style)));
            }
            f.render_widget(Paragraph::new(lines).alignment(Alignment::Center).style(base), r);
            if marked {
                f.render_widget(Paragraph::new(Span::styled("●", base.fg(t.marked).add_modifier(Modifier::BOLD))), Rect::new(r.x, r.y, 1, 1));
            }
            if e.is_symlink && r.width > 2 {
                f.render_widget(Paragraph::new(Span::styled("↪", base.fg(t.link).add_modifier(Modifier::BOLD))), Rect::new(r.x + r.width - 2, r.y, 1, 1));
            }
            if selected {
                cursor = r;
            }
            tiles.push((r, idx));
        }
    }
    app.layout.tiles = tiles;
    app.layout.cursor_rect = cursor;

    if total_rows > rows_vis {
        let mut st = ScrollbarState::new(total_rows.saturating_sub(rows_vis) + 1).position(app.icon_offset);
        f.render_stateful_widget(
            Scrollbar::new(ScrollbarOrientation::VerticalRight)
                .begin_symbol(None)
                .end_symbol(None)
                .thumb_style(Style::default().fg(t.accent))
                .track_style(Style::default().fg(t.border)),
            inner,
            &mut st,
        );
    }
}

// ---------------------------------------------------------------------------
// network view
// ---------------------------------------------------------------------------

fn draw_network(f: &mut Frame, app: &mut App, area: Rect) {
    let t = app.theme();
    let focused = app.focus == Focus::Main;
    let status = if app.scanning { format!(" {} {} ", spinner(), app.net_status) } else { format!(" {} ", app.net_status) };
    let blk = block(&t, " Network · SMB shares ", focused)
        .title_bottom(Line::from(Span::styled(status, Style::default().fg(t.dim))));
    let inner = blk.inner(area);
    f.render_widget(blk, area);
    app.layout.main = inner;

    let rows = app.net_rows();
    let items: Vec<ListItem> = rows
        .iter()
        .map(|r| {
            let line = match r {
                NetRow::Rescan => Line::from(vec![
                    Span::styled(" ⟳ ", Style::default().fg(t.accent)),
                    Span::styled(if app.scanning { "Scanning…" } else { "Rescan local network" }, Style::default().fg(t.fg)),
                ]),
                NetRow::Connect => Line::from(vec![
                    Span::styled(" + ", Style::default().fg(t.accent)),
                    Span::styled("Connect to server…", Style::default().fg(t.fg)),
                ]),
                NetRow::Mounted(i) => {
                    let m = &app.mounts[*i];
                    Line::from(vec![
                        Span::styled(" ⛁ ", Style::default().fg(t.ok)),
                        Span::styled(m.label(), Style::default().fg(t.ok).add_modifier(Modifier::BOLD)),
                        Span::styled(format!("  mounted at {}  (u: unmount)", m.path.display()), Style::default().fg(t.dim)),
                    ])
                }
                NetRow::Host(hi) => {
                    let h = &app.hosts[*hi];
                    Line::from(vec![
                        Span::styled(" ▣ ", Style::default().fg(t.dir)),
                        Span::styled(h.label(), Style::default().fg(t.dir).add_modifier(Modifier::BOLD)),
                        Span::styled(
                            if h.share_status.is_empty() { String::new() } else { format!("  {}", h.share_status) },
                            Style::default().fg(t.dim),
                        ),
                    ])
                }
                NetRow::Share(hi, si) => {
                    let h = &app.hosts[*hi];
                    let s = &h.shares[*si];
                    let mounted = app.mounts.iter().any(|m| {
                        m.share.eq_ignore_ascii_case(&s.name)
                            && (m.host.eq_ignore_ascii_case(&h.addr) || h.name.as_deref().is_some_and(|n| m.host.eq_ignore_ascii_case(n)))
                    });
                    Line::from(vec![
                        Span::styled("     ▸ ", Style::default().fg(t.accent)),
                        Span::styled(s.name.clone(), Style::default().fg(t.fg)),
                        Span::styled(if s.comment.is_empty() { String::new() } else { format!("  {}", s.comment) }, Style::default().fg(t.dim)),
                        Span::styled(if mounted { "  (mounted)" } else { "" }, Style::default().fg(t.ok)),
                    ])
                }
            };
            ListItem::new(line)
        })
        .collect();
    let hl = if focused {
        Style::default().bg(t.sel_bg).fg(t.sel_fg).add_modifier(Modifier::BOLD)
    } else {
        Style::default().bg(t.border)
    };
    if app.net_state.selected().is_none() {
        app.net_state.select(Some(0));
    }
    if let Some(s) = app.net_state.selected() {
        if s >= rows.len() {
            app.net_state.select(Some(rows.len().saturating_sub(1)));
        }
    }
    f.render_stateful_widget(List::new(items).highlight_style(hl), inner, &mut app.net_state);
}

// ---------------------------------------------------------------------------
// preview panel
// ---------------------------------------------------------------------------

fn draw_preview(f: &mut Frame, app: &mut App, area: Rect) {
    let t = app.theme();
    let blk = block(&t, " Preview ", false);
    let inner = blk.inner(area);
    f.render_widget(blk, area);
    app.layout.preview = inner;

    if app.main_view == MainView::Network {
        let lines = vec![
            Line::styled("SMB network browsing", Style::default().fg(t.header).add_modifier(Modifier::BOLD)),
            Line::raw(""),
            Line::raw("Hosts with port 445/139 open on your local"),
            Line::raw("network are listed with their shares."),
            Line::raw(""),
            Line::raw("• Enter on a host: log in and list shares"),
            Line::raw("• Enter on a share: log in and mount it"),
            Line::raw("• u on a mounted share: unmount"),
            Line::raw(""),
            Line::styled(
                format!(
                    "Tools: smbclient {}  gio {}  mount.cifs {}",
                    yes(fs_ops::which("smbclient")),
                    yes(fs_ops::which("gio")),
                    yes(fs_ops::which("mount.cifs") || Path::new("/sbin/mount.cifs").exists())
                ),
                Style::default().fg(t.dim),
            ),
        ];
        f.render_widget(Paragraph::new(lines).wrap(Wrap { trim: false }), inner);
        return;
    }

    let Some(e) = app.current().cloned() else { return };
    let mut info = vec![
        Line::styled(format!("{}{}", e.name, if e.is_dir { "/" } else { "" }), Style::default().fg(t.header).add_modifier(Modifier::BOLD)),
    ];
    if !e.is_dir {
        info.push(kv(&t, "Size", fs_ops::human_size(e.size)));
    }
    info.push(kv(&t, "Type", icons::kind_of(&e).label().to_string()));
    info.push(kv(&t, "Modified", fs_ops::format_time(e.modified)));
    info.push(kv(&t, "Perms", format!("{} ({:o})", fs_ops::format_mode(e.mode, e.is_dir, e.is_symlink), e.mode & 0o7777)));
    if e.is_symlink {
        let target = std::fs::read_link(&e.path).map(|p| p.display().to_string()).unwrap_or_default();
        info.push(kv(&t, "Link", target));
    }

    let img_mode = app.img_mode();
    let is_img = !e.is_dir && preview::is_image(&e.path) && img_mode.is_some();
    if is_img {
        if let Some(th) = &app.thumb {
            if th.key.path == e.path && th.dims.0 > 0 {
                info.push(kv(&t, "Image", format!("{} × {} px", th.dims.0, th.dims.1)));
            }
        }
    }
    let info_h = (info.len() as u16 + 1).min(inner.height);
    let parts = Layout::vertical([Constraint::Min(1), Constraint::Length(info_h)]).split(inner);
    let vis = parts[0];
    f.render_widget(
        Paragraph::new(info).wrap(Wrap { trim: true }).block(Block::default().borders(Borders::TOP).border_style(Style::default().fg(t.border))),
        parts[1],
    );
    if vis.height == 0 || vis.width == 0 {
        return;
    }

    if is_img {
        let key = ThumbKey { path: e.path.clone(), cols: vis.width, rows: vis.height, mode: img_mode.expect("checked") };
        if !app.thumb_ready(&key) {
            f.render_widget(Paragraph::new(Line::styled("Loading thumbnail…", Style::default().fg(t.dim))).alignment(Alignment::Center), vis);
            return;
        }
        let th = app.thumb.as_ref().expect("ready");
        let mut slot = None;
        match &th.data {
            ThumbData::Ascii(rows) => {
                let lines: Vec<Line> = rows
                    .iter()
                    .map(|r| {
                        Line::from(
                            r.iter()
                                .map(|(c, (red, g, b))| Span::styled(c.to_string(), Style::default().fg(ratatui::style::Color::Rgb(*red, *g, *b))))
                                .collect::<Vec<_>>(),
                        )
                    })
                    .collect();
                f.render_widget(Paragraph::new(lines).alignment(Alignment::Center), vis);
            }
            ThumbData::Imgcat { cols, rows, .. } => {
                f.render_widget(Clear, vis);
                let x = vis.x + vis.width.saturating_sub(*cols) / 2;
                slot = Some(Rect::new(x, vis.y, *cols, *rows));
            }
            ThumbData::Error(err) => {
                f.render_widget(
                    Paragraph::new(vec![Line::styled("Cannot show image", Style::default().fg(t.error)), Line::styled(err.clone(), Style::default().fg(t.dim))])
                        .wrap(Wrap { trim: true })
                        .alignment(Alignment::Center),
                    vis,
                );
            }
        }
        if let Some(r) = slot {
            app.image_slot = Some((r, key));
        }
        return;
    }

    match app.preview_info(&e) {
        PreviewInfo::Dir { items } => {
            let lines = vec![
                Line::raw(""),
                Line::styled("▸ Folder", Style::default().fg(t.dir).add_modifier(Modifier::BOLD)),
                Line::raw(""),
                Line::styled(format!("{items} item{}", if items == 1 { "" } else { "s" }), Style::default().fg(t.fg)),
            ];
            f.render_widget(Paragraph::new(lines).alignment(Alignment::Center), vis);
        }
        PreviewInfo::Text(lines) => {
            let text: Vec<Line> = lines.into_iter().take(vis.height as usize).map(|l| Line::styled(l, Style::default().fg(t.fg))).collect();
            f.render_widget(Paragraph::new(text), vis);
        }
        PreviewInfo::Binary => {
            f.render_widget(
                Paragraph::new(vec![Line::raw(""), Line::styled("Binary file – no preview", Style::default().fg(t.dim))]).alignment(Alignment::Center),
                vis,
            );
        }
        PreviewInfo::Unreadable(err) => {
            f.render_widget(
                Paragraph::new(vec![Line::raw(""), Line::styled(err, Style::default().fg(t.error))]).alignment(Alignment::Center).wrap(Wrap { trim: true }),
                vis,
            );
        }
    }
}

fn yes(b: bool) -> &'static str {
    if b {
        "✓"
    } else {
        "✗"
    }
}

fn kv<'a>(t: &Theme, k: &str, v: String) -> Line<'a> {
    Line::from(vec![Span::styled(format!("{k}: "), Style::default().fg(t.dim)), Span::styled(v, Style::default().fg(t.fg))])
}

// ---------------------------------------------------------------------------
// status + hints
// ---------------------------------------------------------------------------

fn draw_status(f: &mut Frame, app: &mut App, area: Rect) {
    let t = app.theme();
    let base = Style::default().bg(t.bar_bg).fg(t.bar_fg);
    f.render_widget(Block::default().style(base), area);

    let mut right = Vec::new();
    if !app.clipboard.is_empty() {
        right.push(format!("clipboard: {}{}", app.clipboard.len(), if app.clip_cut { " (cut)" } else { "" }));
    }
    right.push(format!("sort: {}{}", app.cfg.sort_key.label(), if app.cfg.sort_reverse { " ▼" } else { " ▲" }));
    if app.main_view == MainView::Files {
        if let Some((free, _)) = fs_ops::disk_space(&app.cwd) {
            right.push(format!("{} free", fs_ops::human_size(free)));
        }
    }
    let right = format!("{} ", right.join(" · "));
    let rw = right.chars().count() as u16;

    let left: Line = if let Some(j) = &app.job {
        let pct = (j.done as f64 / j.total.max(1) as f64 * 100.0).min(100.0);
        let filled = (pct / 5.0) as usize;
        Line::from(vec![
            Span::styled(format!(" {} {} ", spinner(), j.label), base.add_modifier(Modifier::BOLD)),
            Span::styled("█".repeat(filled), Style::default().bg(t.bar_bg).fg(t.accent)),
            Span::styled("░".repeat(20 - filled.min(20)), Style::default().bg(t.bar_bg).fg(t.dim)),
            Span::styled(format!(" {pct:.0}% {}", j.current), base),
        ])
    } else if let Some((msg, err, _)) = &app.status {
        Line::from(Span::styled(format!(" {msg}"), if *err { base.fg(t.error).add_modifier(Modifier::BOLD) } else { base }))
    } else {
        Line::from(Span::styled(format!(" {}", app.cwd.display()), base.fg(t.dim)))
    };
    let parts = Layout::horizontal([Constraint::Min(1), Constraint::Length(rw)]).split(area);
    f.render_widget(Paragraph::new(left).style(base), parts[0]);
    f.render_widget(Paragraph::new(right).style(base.fg(t.dim)), parts[1]);
}

fn draw_hints(f: &mut Frame, app: &App, area: Rect) {
    let t = app.theme();
    let hints: &[(&str, &str)] = match (app.focus, app.main_view) {
        (Focus::Sidebar, _) => &[("↑↓", "Move"), ("Enter", "Open"), ("u", "Unmount"), ("Del", "Remove bookmark"), ("Tab", "Files"), ("o", "Options"), ("F1", "Help"), ("q", "Quit")],
        (_, MainView::Network) => &[("Enter", "Log in / Mount"), ("r", "Rescan"), ("u", "Unmount"), ("Esc", "Back"), ("Tab", "Sidebar"), ("o", "Options"), ("F1", "Help"), ("q", "Quit")],
        _ => &[
            ("F1", "Help"),
            ("F2", "Rename"),
            ("F7", "New dir"),
            ("^C", "Copy"),
            ("^X", "Cut"),
            ("^V", "Paste"),
            ("Del", "Trash"),
            ("Space", "Mark"),
            ("v", "View"),
            ("/", "Filter"),
            ("m", "Menu"),
            ("o", "Options"),
            ("q", "Quit"),
        ],
    };
    let mut spans = vec![Span::raw(" ")];
    for (k, v) in hints {
        spans.push(Span::styled(*k, Style::default().fg(t.accent).add_modifier(Modifier::BOLD)));
        spans.push(Span::styled(format!(" {v}  "), Style::default().fg(t.dim)));
    }
    f.render_widget(Paragraph::new(Line::from(spans)).style(Style::default().bg(t.bg)), area);
}

// ---------------------------------------------------------------------------
// modals
// ---------------------------------------------------------------------------

fn centered(w: u16, h: u16, area: Rect) -> Rect {
    let w = w.min(area.width);
    let h = h.min(area.height);
    Rect::new(area.x + (area.width - w) / 2, area.y + (area.height - h) / 2, w, h)
}

fn modal_block<'a>(t: &Theme, title: String, color: ratatui::style::Color) -> Block<'a> {
    Block::default()
        .borders(Borders::ALL)
        .border_type(BorderType::Double)
        .border_style(Style::default().fg(color))
        .title(Span::styled(title, Style::default().fg(color).add_modifier(Modifier::BOLD)))
        .style(Style::default().bg(t.bg).fg(t.fg))
}

fn draw_modal(f: &mut Frame, app: &mut App, area: Rect) {
    let t = app.theme();
    let mut items: Vec<(Rect, usize)> = Vec::new();
    let rect: Rect;
    match &app.modal {
        Modal::None => return,
        Modal::Input { title, input, .. } => {
            rect = centered(64, 5, area);
            f.render_widget(Clear, rect);
            let blk = modal_block(&t, format!(" {title} "), t.accent);
            let inner = blk.inner(rect);
            f.render_widget(blk, rect);
            let w = inner.width.saturating_sub(2) as usize;
            // horizontal scroll so the cursor stays visible
            let chars: Vec<char> = input.value.chars().collect();
            let start = input.cursor.saturating_sub(w.saturating_sub(1));
            let shown: String = chars.iter().skip(start).take(w).collect();
            let field = Rect::new(inner.x + 1, inner.y, inner.width.saturating_sub(2), 1);
            f.render_widget(Paragraph::new(shown).style(Style::default().bg(t.bar_bg).fg(t.fg)), field);
            f.render_widget(
                Paragraph::new(Line::styled("Enter: confirm · Esc: cancel · Tab: complete path", Style::default().fg(t.dim))),
                Rect::new(inner.x + 1, inner.y + 2, inner.width.saturating_sub(2), 1),
            );
            f.set_cursor_position((field.x + (input.cursor - start) as u16, field.y));
        }
        Modal::Confirm { title, message, .. } => {
            let lines: Vec<&str> = message.lines().collect();
            rect = centered(60, lines.len() as u16 + 6, area);
            f.render_widget(Clear, rect);
            let blk = modal_block(&t, format!(" {title} "), t.error);
            let inner = blk.inner(rect);
            f.render_widget(blk, rect);
            let text: Vec<Line> = lines.iter().map(|l| Line::raw(l.to_string())).collect();
            f.render_widget(Paragraph::new(text).alignment(Alignment::Center).wrap(Wrap { trim: true }), inner);
            let by = inner.y + inner.height.saturating_sub(2);
            let yes = "[ Yes (y) ]";
            let no = "[ No (n) ]";
            let total = (yes.len() + no.len() + 4) as u16;
            let bx = inner.x + inner.width.saturating_sub(total) / 2;
            let yr = Rect::new(bx, by, yes.len() as u16, 1);
            let nr = Rect::new(bx + yes.len() as u16 + 4, by, no.len() as u16, 1);
            f.render_widget(Paragraph::new(yes).style(Style::default().bg(t.sel_bg).fg(t.sel_fg).add_modifier(Modifier::BOLD)), yr);
            f.render_widget(Paragraph::new(no).style(Style::default().fg(t.fg)), nr);
            items.push((yr, 0));
            items.push((nr, 1));
        }
        Modal::Options { sel } => {
            let opts = app.option_items();
            rect = centered(66, opts.len() as u16 + 3, area);
            // anchor it under the options button when there's room
            let rect = if area.width > 70 {
                Rect::new(area.x + area.width - rect.width - 1, area.y + 3, rect.width, rect.height.min(area.height.saturating_sub(3)))
            } else {
                rect
            };
            app.layout.modal = rect;
            f.render_widget(Clear, rect);
            let blk = modal_block(&t, " ⚙ Options ".into(), crate::theme::OPTIONS_BTN_BG);
            let inner = blk.inner(rect);
            f.render_widget(blk, rect);
            for (i, (label, value)) in opts.iter().enumerate() {
                let r = Rect::new(inner.x, inner.y + i as u16, inner.width, 1);
                if r.y >= inner.y + inner.height {
                    break;
                }
                let selected = i == *sel;
                let base = if selected { Style::default().bg(t.sel_bg).fg(t.sel_fg).add_modifier(Modifier::BOLD) } else { Style::default().fg(t.fg) };
                let vstyle = match value.as_str() {
                    "ON" => base.fg(if selected { t.sel_fg } else { t.ok }),
                    "OFF" => base.fg(if selected { t.sel_fg } else { t.dim }),
                    _ => base.fg(if selected { t.sel_fg } else { t.accent }),
                };
                let pad = (inner.width as usize).saturating_sub(label.chars().count() + value.chars().count() + 3);
                let line = Line::from(vec![
                    Span::styled(format!(" {label}"), base),
                    Span::styled(" ".repeat(pad), base),
                    Span::styled(format!("{value}  "), vstyle),
                ]);
                f.render_widget(Paragraph::new(line).style(base), r);
                items.push((r, i));
            }
            let hy = inner.y + inner.height.saturating_sub(1);
            f.render_widget(
                Paragraph::new(Line::styled(" Enter/Space: toggle · ←→: change · Esc: close", Style::default().fg(t.dim))),
                Rect::new(inner.x, hy, inner.width, 1),
            );
            app.layout.modal_items = items;
            return;
        }
        Modal::Themes { sel, .. } => {
            rect = centered(44, THEMES.len() as u16 + 5, area);
            f.render_widget(Clear, rect);
            let blk = modal_block(&t, " Colour theme ".into(), t.accent);
            let inner = blk.inner(rect);
            f.render_widget(blk, rect);
            for (i, th) in THEMES.iter().enumerate() {
                let r = Rect::new(inner.x, inner.y + i as u16, inner.width, 1);
                let selected = i == *sel;
                let base = if selected { Style::default().bg(t.sel_bg).fg(t.sel_fg).add_modifier(Modifier::BOLD) } else { Style::default().fg(t.fg) };
                let mut spans = vec![Span::styled(format!(" {} {:<10}", if selected { "●" } else { "○" }, th.name), base)];
                for c in [th.bg, th.accent, th.dir, th.sel_bg, th.fg] {
                    spans.push(Span::styled("██", Style::default().fg(c)));
                }
                if i == 0 {
                    spans.push(Span::styled(" (default)", base.fg(if selected { t.sel_fg } else { t.dim })));
                }
                f.render_widget(Paragraph::new(Line::from(spans)).style(base), r);
                items.push((r, i));
            }
            f.render_widget(
                Paragraph::new(Line::styled(" Enter: apply · Esc: cancel", Style::default().fg(t.dim))),
                Rect::new(inner.x, inner.y + inner.height.saturating_sub(1), inner.width, 1),
            );
        }
        Modal::Creds(form) => {
            let n = form.field_count();
            rect = centered(60, n as u16 * 2 + 6, area);
            f.render_widget(Clear, rect);
            let title = match &form.target {
                CredTarget::ListShares { host } => format!(" Log in to {host} "),
                CredTarget::Mount { host, share } => format!(" Mount //{host}/{share} "),
                CredTarget::MountAsk { host } => format!(" Mount a share on {host} "),
            };
            let blk = modal_block(&t, title, t.accent);
            let inner = blk.inner(rect);
            f.render_widget(blk, rect);
            let labels = ["Username", "Domain", "Password", "Share"];
            let mut cursor = None;
            for i in 0..n {
                let y = inner.y + 1 + i as u16 * 2;
                let focused = form.focus == i;
                f.render_widget(
                    Paragraph::new(Span::styled(
                        format!(" {:<9}", labels[i]),
                        Style::default().fg(if focused { t.accent } else { t.fg }).add_modifier(Modifier::BOLD),
                    )),
                    Rect::new(inner.x, y, 11, 1),
                );
                let field = Rect::new(inner.x + 11, y, inner.width.saturating_sub(13), 1);
                let val = &form.fields[i].value;
                let shown = if i == 2 { "•".repeat(val.chars().count()) } else { val.clone() };
                let w = field.width as usize;
                let cur = form.fields[i].cursor;
                let start = cur.saturating_sub(w.saturating_sub(1));
                let shown: String = shown.chars().skip(start).take(w).collect();
                let style = if focused { Style::default().bg(t.sel_bg).fg(t.sel_fg) } else { Style::default().bg(t.bar_bg).fg(t.fg) };
                f.render_widget(Paragraph::new(shown).style(style), field);
                items.push((field, i));
                if focused {
                    cursor = Some((field.x + (cur - start) as u16, y));
                }
            }
            f.render_widget(
                Paragraph::new(vec![
                    Line::styled(" Empty username = guest access.", Style::default().fg(t.dim)),
                    Line::styled(" Tab/↑↓: field · Enter: next/connect · Esc: cancel", Style::default().fg(t.dim)),
                ]),
                Rect::new(inner.x, inner.y + inner.height.saturating_sub(2), inner.width, 2),
            );
            if let Some(c) = cursor {
                f.set_cursor_position(c);
            }
        }
        Modal::Props { lines, .. } => {
            rect = centered(70, lines.len() as u16 + 5, area);
            f.render_widget(Clear, rect);
            let blk = modal_block(&t, " Properties ".into(), t.accent);
            let inner = blk.inner(rect);
            f.render_widget(blk, rect);
            let text: Vec<Line> = lines
                .iter()
                .map(|(k, v)| {
                    Line::from(vec![
                        Span::styled(format!(" {k:>13}  "), Style::default().fg(t.header).add_modifier(Modifier::BOLD)),
                        Span::styled(v.clone(), Style::default().fg(t.fg)),
                    ])
                })
                .collect();
            f.render_widget(Paragraph::new(text).wrap(Wrap { trim: false }), inner);
            f.render_widget(
                Paragraph::new(Line::styled(" p: change permissions · Esc: close", Style::default().fg(t.dim))),
                Rect::new(inner.x, inner.y + inner.height.saturating_sub(1), inner.width, 1),
            );
        }
        Modal::Menu { items: mitems, sel, x, y } => {
            let w = mitems.iter().map(|(l, _)| l.chars().count()).max().unwrap_or(10) as u16 + 4;
            let h = mitems.len() as u16 + 2;
            let mx = (*x).min(area.width.saturating_sub(w));
            let my = if *y + h > area.height { area.height.saturating_sub(h) } else { *y };
            rect = Rect::new(mx, my, w.min(area.width), h.min(area.height));
            f.render_widget(Clear, rect);
            let blk = Block::default()
                .borders(Borders::ALL)
                .border_type(BorderType::Rounded)
                .border_style(Style::default().fg(t.accent))
                .style(Style::default().bg(t.bar_bg).fg(t.fg));
            let inner = blk.inner(rect);
            f.render_widget(blk, rect);
            for (i, (label, _)) in mitems.iter().enumerate() {
                if i as u16 >= inner.height {
                    break;
                }
                let r = Rect::new(inner.x, inner.y + i as u16, inner.width, 1);
                if label.is_empty() {
                    f.render_widget(
                        Paragraph::new("─".repeat(inner.width as usize)).style(Style::default().bg(t.bar_bg).fg(t.border)),
                        r,
                    );
                    items.push((r, i));
                    continue;
                }
                let style = if i == *sel {
                    Style::default().bg(t.sel_bg).fg(t.sel_fg).add_modifier(Modifier::BOLD)
                } else {
                    Style::default().bg(t.bar_bg).fg(t.bar_fg)
                };
                f.render_widget(Paragraph::new(format!(" {label}")).style(style), r);
                items.push((r, i));
            }
        }
        Modal::Help { scroll } => {
            rect = centered(78, area.height.saturating_sub(4).min(HELP.len() as u16 + 4), area);
            f.render_widget(Clear, rect);
            let blk = modal_block(&t, " Help · file_killer ".into(), t.accent);
            let inner = blk.inner(rect);
            f.render_widget(blk, rect);
            let lines: Vec<Line> = HELP
                .iter()
                .map(|(k, v)| {
                    if k.is_empty() {
                        Line::styled(format!(" {v}"), Style::default().fg(t.header).add_modifier(Modifier::BOLD | Modifier::UNDERLINED))
                    } else {
                        Line::from(vec![
                            Span::styled(format!("   {k:<30}"), Style::default().fg(t.accent).add_modifier(Modifier::BOLD)),
                            Span::styled(v.to_string(), Style::default().fg(t.fg)),
                        ])
                    }
                })
                .collect();
            f.render_widget(Paragraph::new(Text::from(lines)).scroll((*scroll, 0)), inner);
        }
        Modal::Message { title, text, error } => {
            let n = text.lines().count() as u16;
            rect = centered(76, (n + 4).min(area.height), area);
            f.render_widget(Clear, rect);
            let blk = modal_block(&t, format!(" {title} "), if *error { t.error } else { t.accent });
            let inner = blk.inner(rect);
            f.render_widget(blk, rect);
            f.render_widget(Paragraph::new(text.clone()).wrap(Wrap { trim: false }), inner);
            f.render_widget(
                Paragraph::new(Line::styled("press any key", Style::default().fg(t.dim))).alignment(Alignment::Right),
                Rect::new(inner.x, inner.y + inner.height.saturating_sub(1), inner.width, 1),
            );
        }
    }
    app.layout.modal = rect;
    app.layout.modal_items = items;
}


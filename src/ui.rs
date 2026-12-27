//! Drawing.
//!
//! Layout: a boxed top bar (navigation, view buttons, path) with the red
//! Options button beside it; boxed Places, folder and Preview panels whose
//! titles use the sidebar headings' style; a status line and a key-hint line.
//! Colours come from the Entropy_OS theme roles (F1), corners are square (F3)
//! and popups follow A6.

use crate::app::{App, CredTarget, Focus, InputKind, MainView, MenuAction, Modal, NetRow, PreviewInfo, SideItem, HELP};
use crate::config::{SortKey, ViewMode};
use crate::drives;
use crate::fs_ops;
use crate::icons::{self, Kind, Px};
use crate::preview::{self, ThumbData, ThumbKey};
use crate::theme::{self, Theme, THEMES};
use ratatui::layout::{Alignment, Constraint, Layout, Rect};
use ratatui::style::{Color, Modifier, Style};
use ratatui::text::{Line, Span, Text};
use ratatui::widgets::{
    Block, Borders, Cell, Clear, List, ListItem, ListState, Paragraph, Row, Scrollbar, ScrollbarOrientation,
    ScrollbarState, Table, Wrap,
};
use ratatui::Frame;
use std::path::{Path, PathBuf};
use std::time::{SystemTime, UNIX_EPOCH};
use unicode_width::{UnicodeWidthChar, UnicodeWidthStr};

pub const SIZE_W: u16 = 10;
pub const DATE_W: u16 = 16;
/// The Modified column is only shown when the table is at least this wide.
pub const DATE_MIN_TABLE_W: u16 = 50;
/// Minimum icon-view tile width, and the row pitch (picture + 2 label rows + gap).
pub const TILE_W: u16 = 14;
pub const TILE_H: u16 = icons::ART_H as u16 + 3;

fn spinner() -> char {
    const S: [char; 10] = ['⠋', '⠙', '⠹', '⠸', '⠼', '⠴', '⠦', '⠧', '⠇', '⠏'];
    let ms = SystemTime::now().duration_since(UNIX_EPOCH).map(|d| d.as_millis()).unwrap_or(0);
    S[(ms / 100) as usize % S.len()]
}

fn w(s: &str) -> u16 {
    UnicodeWidthStr::width(s) as u16
}

/// Cut `s` to `max` cells, ending in "…" when shortened.
fn fit(s: &str, max: usize) -> String {
    if UnicodeWidthStr::width(s) <= max {
        return s.to_string();
    }
    let mut out = String::new();
    let mut used = 0;
    for c in s.chars() {
        let cw = c.width().unwrap_or(0);
        if used + cw + 1 > max {
            break;
        }
        used += cw;
        out.push(c);
    }
    out.push('…');
    out
}

/// The folder a drag would drop into right now, if a drag is under way.
fn drop_target(app: &App) -> Option<PathBuf> {
    app.drag.as_ref().filter(|d| d.active).and_then(|d| d.target.clone())
}

fn folder_name(p: &Path) -> String {
    p.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_else(|| "/".into())
}

fn tilde(p: &Path) -> String {
    if let Some(home) = dirs::home_dir() {
        if p == home {
            return "~".into();
        }
        if let Ok(rest) = p.strip_prefix(&home) {
            return format!("~/{}", rest.display());
        }
    }
    p.display().to_string()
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

    let rows =
        Layout::vertical([Constraint::Length(3), Constraint::Min(3), Constraint::Length(1), Constraint::Length(1)])
            .split(area);
    draw_topbar(f, app, rows[0]);

    let body = rows[1];
    let side_w = if body.width < 60 { 0 } else { 24.min(body.width / 4).max(18) };
    let show_preview = app.cfg.show_preview && body.width >= 90;
    let mut cons = Vec::new();
    if side_w > 0 {
        cons.push(Constraint::Length(side_w));
    }
    cons.push(Constraint::Min(30));
    if show_preview {
        cons.push(Constraint::Percentage(32));
    }
    let cols = Layout::horizontal(cons).split(body);
    let mut i = 0;
    if side_w > 0 {
        draw_sidebar(f, app, cols[0]);
        i = 1;
    } else {
        app.layout.sidebar = Rect::default();
    }
    let main = cols[i];
    match app.main_view {
        MainView::Files => draw_files(f, app, main),
        MainView::Network => draw_network(f, app, main),
    }
    if show_preview {
        draw_preview(f, app, cols[i + 1]);
    } else {
        app.layout.preview = Rect::default();
    }
    draw_status(f, app, rows[2]);
    draw_prompt(f, app, rows[3]);

    if let Some(d) = app.drag.as_ref().filter(|d| d.active) {
        let what = if d.paths.len() == 1 { folder_name(&d.paths[0]) } else { format!("{} items", d.paths.len()) };
        let label = format!(" » {} ", fit(&what, 28));
        let lw = w(&label).min(area.width);
        let x = (d.pos.0 + 2).min(area.width.saturating_sub(lw));
        let r = Rect::new(x, d.pos.1.min(area.height.saturating_sub(1)), lw, 1);
        f.render_widget(Clear, r);
        f.render_widget(
            Paragraph::new(label).style(Style::default().bg(t.accent).fg(t.on_accent).add_modifier(Modifier::BOLD)),
            r,
        );
        app.image_slot = None;
    }

    if !matches!(app.modal, Modal::None) {
        app.image_slot = None;
        draw_modal(f, app, area);
    }
}

/// A titled box: square border (accent when focused) with the title in the
/// same style as the sidebar's section headings (accent, bold, capitals).
fn panel(f: &mut Frame, t: &Theme, title: &str, right: Option<String>, focused: bool, area: Rect) -> Rect {
    let mut blk = Block::bordered()
        .border_style(Style::default().fg(if focused { t.accent } else { t.border }))
        .title(Span::styled(
            format!(" {} ", title.to_uppercase()),
            Style::default().fg(t.accent).add_modifier(Modifier::BOLD),
        ))
        .style(Style::default().bg(t.bg).fg(t.fg));
    if let Some(r) = right {
        blk = blk.title(Line::from(Span::styled(format!(" {r} "), Style::default().fg(t.dim))).right_aligned());
    }
    let inner = blk.inner(area);
    f.render_widget(blk, area);
    inner
}

// ---------------------------------------------------------------------------
// top bar: app badge, navigation, view, path · key hints, Options
// ---------------------------------------------------------------------------

fn draw_topbar(f: &mut Frame, app: &mut App, area: Rect) {
    let t = app.theme();
    let parts = Layout::horizontal([Constraint::Min(20), Constraint::Length(15)]).split(area);
    let base = Style::default().bg(t.bg).fg(t.fg);
    let blk = Block::bordered()
        .border_style(Style::default().fg(t.border))
        .title(Span::styled(" ◆ file_killer ", Style::default().fg(t.accent).add_modifier(Modifier::BOLD)))
        .style(base);
    let inner = blk.inner(parts[0]);
    f.render_widget(blk, parts[0]);

    let (y, mut x) = (inner.y, inner.x);
    let mut spans: Vec<Span> = Vec::new();
    let push = |spans: &mut Vec<Span<'static>>, x: &mut u16, s: String, st: Style| -> Rect {
        let width = w(&s);
        let r = Rect::new(*x, y, width, 1);
        *x += width;
        spans.push(Span::styled(s, st));
        r
    };
    let btn = base.add_modifier(Modifier::BOLD);
    let on = Style::default().bg(t.accent).fg(t.on_accent).add_modifier(Modifier::BOLD);
    let sep = base.fg(t.border);
    app.layout.back_btn = push(&mut spans, &mut x, " ◀ ".into(), btn);
    app.layout.fwd_btn = push(&mut spans, &mut x, " ▶ ".into(), btn);
    app.layout.up_btn = push(&mut spans, &mut x, " ▲ ".into(), btn);
    push(&mut spans, &mut x, " │ ".into(), sep);

    // view buttons at the right end of the bar, beside Options (as in Dolphin)
    let icons_on = app.cfg.view_mode == ViewMode::Icons;
    let view_w: u16 = 3 + 3 + 3; // " │ " + " ▦ " + " ≡ "
    let vx = inner.x + inner.width.saturating_sub(view_w);
    app.layout.icons_btn = Rect::new(vx + 3, y, 3, 1);
    app.layout.details_btn = Rect::new(vx + 6, y, 3, 1);
    let view_spans = vec![
        Span::styled(" │ ", sep),
        Span::styled(" ▦ ", if icons_on { on } else { btn }),
        Span::styled(" ≡ ", if icons_on { btn } else { on }),
    ];

    let avail = inner.width.saturating_sub(x - inner.x + view_w + 1) as usize;
    app.layout.crumbs.clear();
    if app.main_view == MainView::Network {
        push(&mut spans, &mut x, fit("Network · SMB shares", avail), base.fg(t.accent).add_modifier(Modifier::BOLD));
    } else {
        let mut crumbs: Vec<(String, PathBuf)> = vec![("/".into(), PathBuf::from("/"))];
        let mut acc = PathBuf::from("/");
        for c in app.cwd.components().skip(1) {
            acc.push(c);
            crumbs.push((c.as_os_str().to_string_lossy().into_owned(), acc.clone()));
        }
        let width = |cs: &[(String, PathBuf)]| cs.iter().map(|(n, _)| w(n) as usize + 1).sum::<usize>();
        let mut first = 0;
        while first + 1 < crumbs.len() && width(&crumbs[first..]) + 2 > avail {
            first += 1;
        }
        if first > 0 {
            push(&mut spans, &mut x, "… ".into(), base.fg(t.dim));
        }
        let last = crumbs.len() - 1;
        for (i, (name, path)) in crumbs.iter().enumerate().skip(first) {
            let name = fit(name, avail.saturating_sub(2).max(4));
            let st = if drop_target(app).as_ref() == Some(path) {
                Style::default().bg(t.bright).fg(t.void).add_modifier(Modifier::BOLD)
            } else if i == last {
                base.fg(t.accent).add_modifier(Modifier::BOLD)
            } else {
                base
            };
            let r = push(&mut spans, &mut x, name, st);
            app.layout.crumbs.push((r, path.clone()));
            if i != last && i != 0 {
                push(&mut spans, &mut x, "/".into(), base.fg(t.dim));
            }
        }
    }
    f.render_widget(Paragraph::new(Line::from(spans)).style(base), inner);
    f.render_widget(Paragraph::new(Line::from(view_spans)).style(base), Rect::new(vx, y, view_w.min(inner.width), 1));

    // Stretch the highlighted view button from the box's top border line to its
    // bottom one with half blocks, so it fills the bar's height instead of
    // floating between the border lines.
    let active = if icons_on { app.layout.icons_btn } else { app.layout.details_btn };
    let cap = Style::default().fg(t.accent).bg(t.bg);
    for (row, ch) in [(parts[0].y, "▄"), (parts[0].y + parts[0].height.saturating_sub(1), "▀")] {
        f.render_widget(
            Paragraph::new(Span::styled(ch.repeat(active.width as usize), cap)),
            Rect::new(active.x, row, active.width, 1),
        );
    }

    // the red options button with a cog, always red whatever the theme
    let b = parts[1];
    let bstyle = Style::default().bg(t.options).fg(t.on_options).add_modifier(Modifier::BOLD);
    let label = if matches!(app.modal, Modal::Options { .. } | Modal::Themes { .. }) {
        "⚙ Options ▾"
    } else {
        "⚙ Options"
    };
    f.render_widget(
        Paragraph::new(label).alignment(Alignment::Center).block(Block::bordered().border_style(bstyle).style(bstyle)),
        b,
    );
    app.layout.options_btn = b;
}

// ---------------------------------------------------------------------------
// sidebar: UPPERCASE sections in accent, numbered entries, hint at the bottom
// ---------------------------------------------------------------------------

fn draw_sidebar(f: &mut Frame, app: &mut App, area: Rect) {
    let t = app.theme();
    let focused = app.focus == Focus::Sidebar;
    let list_area = panel(f, &t, "Places", None, focused, area);
    app.layout.sidebar = list_area;
    let width = list_area.width as usize;
    let cursor = app.side_state.selected();
    let trash = fs_ops::trash_files_dir();
    let base = Style::default().bg(t.bg).fg(t.fg);

    // every drive's bar is as long as the longest "free" text leaves room for
    let free_w = app
        .drives
        .iter()
        .filter_map(|d| fs_ops::disk_space(&d.path))
        .map(|(f, _)| w(&free_text(f)) as usize)
        .max()
        .unwrap_or(0);
    let bar_cells = width.saturating_sub(3 + free_w + 1).min(12);
    let items: Vec<ListItem> = app
        .sidebar
        .iter()
        .enumerate()
        .map(|(i, it)| {
            let (icon, label, path, extra): (&str, String, Option<PathBuf>, String) = match it {
                SideItem::Header(h) => {
                    return ListItem::new(Line::styled(
                        format!(" {}", h.to_uppercase()),
                        base.fg(t.accent).add_modifier(Modifier::BOLD),
                    ));
                }
                SideItem::DriveSpace(d) => {
                    let path = app.drives.get(*d).map(|d| d.path.as_path());
                    return ListItem::new(drive_space_line(&t, path, width, bar_cells));
                }
                SideItem::Drive(d) => match app.drives.get(*d) {
                    Some(d) => {
                        let busy = app.ejecting.as_ref() == Some(&d.path);
                        let button = if busy {
                            format!(" {} ", spinner())
                        } else if drives::can_eject() {
                            " ⏏ ".to_string()
                        } else {
                            String::new()
                        };
                        (d.icon(), d.label.clone(), Some(d.path.clone()), button)
                    }
                    None => ("▤", "?".into(), None, String::new()),
                },
                SideItem::Place { label, icon, path, .. } => (icon, label.clone(), Some(path.clone()), String::new()),
                SideItem::Trash => {
                    let n = std::fs::read_dir(&trash).map(|r| r.count()).unwrap_or(0);
                    ("✕", "Trash".into(), Some(trash.clone()), if n > 0 { format!(" {n}") } else { String::new() })
                }
                SideItem::Network => {
                    ("⇄", "Network".into(), None, if app.scanning { format!(" {}", spinner()) } else { String::new() })
                }
                SideItem::Mount(m) => match app.mounts.get(*m) {
                    Some(m) => ("⛁", m.label(), Some(m.path.clone()), String::new()),
                    None => ("⛁", "?".into(), None, String::new()),
                },
            };
            let active = match (it, &path) {
                (SideItem::Network, _) => app.main_view == MainView::Network,
                (_, Some(p)) => app.main_view == MainView::Files && &app.cwd == p,
                _ => false,
            };
            let text = fit(&format!(" {icon} {label}"), width.saturating_sub(1 + w(&extra) as usize));
            let pad = width.saturating_sub(w(&text) as usize + w(&extra) as usize);
            let is_cursor = focused && cursor == Some(i);
            let is_target = path.is_some() && drop_target(app) == path;
            let row = if is_target {
                Style::default().bg(t.bright).fg(t.void).add_modifier(Modifier::BOLD)
            } else if active {
                // the active entry is a full-width accent row (A1)
                Style::default().bg(t.accent).fg(t.on_accent).add_modifier(Modifier::BOLD)
            } else if is_cursor {
                Style::default().bg(t.select).fg(t.fg).add_modifier(Modifier::BOLD)
            } else {
                base
            };
            let extra_st = if active || is_target || is_cursor {
                row
            } else if matches!(it, SideItem::Drive(_)) {
                row.fg(t.accent)
            } else {
                row.fg(t.muted)
            };
            // a drive's eject button sits at the right end of its row
            let spans = if matches!(it, SideItem::Drive(_)) {
                vec![Span::styled(text, row), Span::styled(" ".repeat(pad), row), Span::styled(extra, extra_st)]
            } else {
                vec![Span::styled(text, row), Span::styled(extra, extra_st), Span::styled(" ".repeat(pad), row)]
            };
            ListItem::new(Line::from(spans)).style(row)
        })
        .collect();
    // the box title already says PLACES, so the list starts below that heading
    let skip = usize::from(matches!(app.sidebar.first(), Some(SideItem::Header(_))));
    let mut st = ListState::default().with_offset(app.side_state.offset().max(skip));
    st.select(cursor);
    f.render_stateful_widget(List::new(items).style(base), list_area, &mut st);
    *app.side_state.offset_mut() = st.offset().max(skip);
}

/// The line under a drive: a bar of how full it is (filled = used) and the
/// free space, e.g. "   █████░░░░░░░ 41 GiB free".
fn free_text(free: u64) -> String {
    format!(" {} free", fs_ops::human_size(free))
}

fn drive_space_line(t: &Theme, path: Option<&Path>, width: usize, cells: usize) -> Line<'static> {
    let base = Style::default().bg(t.bg);
    let Some((free, total)) = path.and_then(fs_ops::disk_space) else {
        return Line::styled("", base);
    };
    let label = free_text(free);
    let cells = cells.min(width.saturating_sub(3 + w(&label) as usize + 1));
    if cells < 4 {
        return Line::styled(format!("  {}", label.trim_start()), base.fg(t.muted));
    }
    let used =
        if total == 0 { 0 } else { ((total - free.min(total)) as f64 / total as f64 * cells as f64).round() as usize };
    Line::from(vec![
        Span::styled("   ", base),
        Span::styled("█".repeat(used), base.fg(t.accent)),
        Span::styled("█".repeat(cells - used), base.fg(t.select)),
        Span::styled(label, base.fg(t.muted)),
    ])
}

// ---------------------------------------------------------------------------
// main area: icon grid or details table
// ---------------------------------------------------------------------------

fn draw_files(f: &mut Frame, app: &mut App, area: Rect) {
    let t = app.theme();
    let title = if app.in_trash() {
        "Trash".to_string()
    } else {
        app.cwd.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_else(|| "/".into())
    };
    let mut count = format!("{} items", app.view.len());
    if !app.marked.is_empty() {
        count = format!("{} marked · {count}", app.marked.len());
    }
    let area = panel(f, &t, &title, Some(count), app.focus == Focus::Main, area);
    app.layout.main = area;
    if app.view.is_empty() {
        let msg = if !app.filter.is_empty() {
            "Nothing matches the filter · Esc clears it"
        } else if app.in_trash() {
            "Trash is empty"
        } else {
            "This folder is empty · right-click or F2 for New folder / New file"
        };
        f.render_widget(
            Paragraph::new(vec![Line::raw(""), Line::styled(msg, Style::default().fg(t.muted))])
                .alignment(Alignment::Center)
                .wrap(Wrap { trim: true }),
            area,
        );
        return;
    }
    match app.cfg.view_mode {
        ViewMode::Icons => draw_icons(f, app, area),
        ViewMode::Details => draw_details(f, app, area),
    }
}

fn item_glyph_color(t: &Theme, k: Kind) -> Color {
    match k {
        Kind::Folder => t.accent,
        Kind::BrokenLink => t.bright,
        Kind::Symlink | Kind::Executable => t.mid,
        _ => t.dim,
    }
}

fn draw_details(f: &mut Frame, app: &mut App, area: Rect) {
    let t = app.theme();
    let focused = app.focus == Focus::Main;
    let show_date = area.width >= DATE_MIN_TABLE_W;
    let arrow = if app.cfg.sort_reverse { " ▼" } else { " ▲" };
    let hdr = |label: &str, key: SortKey| {
        Cell::from(if app.cfg.sort_key == key { format!("{label}{arrow}") } else { label.to_string() })
    };
    let mut header_cells = vec![hdr("    Name", SortKey::Name), hdr("      Size", SortKey::Size)];
    if show_date {
        header_cells.push(hdr("Modified", SortKey::Modified));
    }
    let header = Row::new(header_cells).style(Style::default().bg(t.bg).fg(t.accent).add_modifier(Modifier::BOLD));

    let sel = app.table.selected();
    let target = drop_target(app);
    let cut: std::collections::HashSet<&PathBuf> =
        if app.clip_cut { app.clipboard.iter().collect() } else { Default::default() };
    let in_trash = app.in_trash();
    let rows: Vec<Row> = app
        .view
        .iter()
        .enumerate()
        .map(|(vi, &i)| {
            let e = &app.entries[i];
            let kind = icons::kind_of(e);
            let marked = app.marked.contains(&e.path);
            let is_cut = cut.contains(&e.path);
            let selected = sel == Some(vi);
            let is_target = target.as_ref() == Some(&e.path);
            let row_bg = if is_target {
                t.bright
            } else if selected {
                if focused {
                    t.accent
                } else {
                    t.raised
                }
            } else {
                t.bg
            };
            let on_sel = (selected && focused) || is_target;
            let base = Style::default().bg(row_bg);
            let name_st = if on_sel {
                base.fg(t.on_accent).add_modifier(Modifier::BOLD)
            } else if marked {
                base.fg(t.bright).add_modifier(Modifier::BOLD)
            } else if is_cut {
                base.fg(t.muted).add_modifier(Modifier::ITALIC)
            } else if e.is_dir {
                base.fg(t.fg).add_modifier(Modifier::BOLD)
            } else {
                base.fg(t.fg)
            };
            let glyph_st = if on_sel {
                base.fg(t.on_accent)
            } else if is_cut {
                base.fg(t.muted)
            } else {
                base.fg(item_glyph_color(&t, kind))
            };
            let meta_st = if on_sel { base.fg(t.on_accent) } else { base.fg(t.dim) };
            let mark = if marked {
                Span::styled("● ", if on_sel { base.fg(t.on_accent) } else { base.fg(t.bright) })
            } else {
                Span::styled("  ", base)
            };
            let mut name = e.name.clone();
            if e.is_dir {
                name.push('/');
            }
            let mut name_cell =
                vec![mark, Span::styled(format!("{} ", kind.glyph()), glyph_st), Span::styled(name, name_st)];
            if in_trash {
                if let Some(o) = fs_ops::trash_original_path(&e.path) {
                    let from = o.parent().map(tilde).unwrap_or_default();
                    name_cell.push(Span::styled(format!("  ← {from}"), meta_st));
                }
            }
            let size = if e.is_dir { "—".to_string() } else { fs_ops::human_size(e.size) };
            let mut cells = vec![
                Cell::from(Line::from(name_cell)),
                Cell::from(Line::from(Span::styled(size, meta_st)).alignment(Alignment::Right)),
            ];
            if show_date {
                cells.push(Cell::from(Span::styled(fs_ops::format_time(e.modified), meta_st)));
            }
            Row::new(cells).style(base)
        })
        .collect();
    let mut widths = vec![Constraint::Min(10), Constraint::Length(SIZE_W)];
    if show_date {
        widths.push(Constraint::Length(DATE_W));
    }
    let table = Table::new(rows, widths).header(header).column_spacing(1).style(Style::default().bg(t.bg));
    f.render_stateful_widget(table, area, &mut app.table);
    if let Some(s) = app.table.selected() {
        let row = s.saturating_sub(app.table.offset()) as u16;
        if row + 1 < area.height {
            app.layout.cursor_rect = Rect::new(area.x, area.y + 1 + row, area.width, 1);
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

/// The picture for `kind` as styled lines, on `bg`.
fn art_lines(t: &Theme, kind: Kind, bg: Color, faded: bool) -> Vec<Line<'static>> {
    let role = |p: Px| -> Color {
        if faded {
            return t.muted;
        }
        match p {
            Px::Outline => t.accent,
            Px::Glyph => t.bright,
            Px::Detail => t.fg,
        }
    };
    icons::art(kind)
        .into_iter()
        .map(|row| {
            Line::from(
                row.into_iter()
                    .map(|cell| {
                        let mut st = Style::default().bg(bg);
                        if let Some(p) = cell.fg {
                            st = st.fg(role(p));
                        }
                        if let Some(p) = cell.bg {
                            st = st.bg(role(p));
                        }
                        Span::styled(cell.ch.to_string(), st)
                    })
                    .collect::<Vec<_>>(),
            )
        })
        .collect()
}

/// Icon grid: the OS10-style pictures with the name below.
fn draw_icons(f: &mut Frame, app: &mut App, area: Rect) {
    let t = app.theme();
    let focused = app.focus == Focus::Main;
    let grid_w = area.width.saturating_sub(1); // last column is the scrollbar
    let cols = (grid_w / TILE_W).max(1) as usize;
    let tile_w = (grid_w / cols as u16).max(1);
    let rows_vis = ((area.height + 1) / TILE_H).max(1) as usize;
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

    let cut: std::collections::HashSet<&PathBuf> =
        if app.clip_cut { app.clipboard.iter().collect() } else { Default::default() };
    let target = drop_target(app);
    let mut tiles = Vec::new();
    let mut cursor = Rect::default();
    for vr in 0..rows_vis {
        let y = area.y + vr as u16 * TILE_H;
        if y >= area.y + area.height {
            break;
        }
        let h = (TILE_H - 1).min(area.y + area.height - y);
        for c in 0..cols {
            let idx = (app.icon_offset + vr) * cols + c;
            if idx >= app.view.len() {
                break;
            }
            let e = &app.entries[app.view[idx]];
            let r = Rect::new(area.x + c as u16 * tile_w, y, tile_w, h);
            let kind = icons::kind_of(e);
            let selected = idx == sel;
            let marked = app.marked.contains(&e.path);
            let is_cut = cut.contains(&e.path);
            let is_target = target.as_ref() == Some(&e.path);
            let tile_bg = if is_target {
                t.raised
            } else if selected {
                t.select
            } else {
                t.bg
            };
            let base = Style::default().bg(tile_bg);
            f.render_widget(Block::default().style(base), r);

            // picture: outline in accent, glyph in bright, detail in fg (OS10)
            let mut lines = art_lines(&t, kind, tile_bg, is_cut);
            // name: the selected label is an accent bar when focused (A1)
            let label_st = if is_target {
                Style::default().bg(t.bright).fg(t.void).add_modifier(Modifier::BOLD)
            } else if selected && focused {
                Style::default().bg(t.accent).fg(t.on_accent).add_modifier(Modifier::BOLD)
            } else if selected {
                Style::default().bg(t.raised).fg(t.fg).add_modifier(Modifier::BOLD)
            } else if marked {
                base.fg(t.bright).add_modifier(Modifier::BOLD)
            } else if is_cut {
                base.fg(t.muted).add_modifier(Modifier::ITALIC)
            } else if kind == Kind::Folder {
                base.fg(t.fg).add_modifier(Modifier::BOLD)
            } else {
                base.fg(t.fg)
            };
            let label_w = tile_w.saturating_sub(2) as usize;
            for l in wrap_label(&e.name, label_w) {
                let pad = label_w.saturating_sub(UnicodeWidthStr::width(l.as_str()));
                let (lp, rp) = (pad / 2, pad - pad / 2);
                let fill = if selected || is_target { label_st } else { base };
                lines.push(Line::from(vec![
                    Span::styled(" ".repeat(lp + 1), fill),
                    Span::styled(l, label_st),
                    Span::styled(" ".repeat(rp + 1), fill),
                ]));
            }
            f.render_widget(Paragraph::new(lines).alignment(Alignment::Center).style(base), r);
            if marked {
                f.render_widget(
                    Paragraph::new(Span::styled("●", base.fg(t.bright).add_modifier(Modifier::BOLD))),
                    Rect::new(r.x, r.y, 1, 1),
                );
            }
            if e.is_symlink && r.width > 2 {
                f.render_widget(
                    Paragraph::new(Span::styled("↪", base.fg(t.mid).add_modifier(Modifier::BOLD))),
                    Rect::new(r.x + r.width - 2, r.y, 1, 1),
                );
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
            area,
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
    let list_area = panel(f, &t, "Network · SMB shares", None, focused, area);
    app.layout.main = list_area;
    let rows = app.net_rows();
    let max = rows.len().saturating_sub(1);
    app.net_state.select(Some(app.net_state.selected().unwrap_or(0).min(max)));
    let sel = app.net_state.selected();
    let items: Vec<ListItem> = rows
        .iter()
        .enumerate()
        .map(|(i, r)| {
            let on = focused && sel == Some(i);
            let base = if on {
                Style::default().bg(t.accent).fg(t.on_accent).add_modifier(Modifier::BOLD)
            } else if sel == Some(i) {
                Style::default().bg(t.raised).fg(t.fg)
            } else {
                Style::default().bg(t.bg).fg(t.fg)
            };
            let c = |col: Color| if on { base } else { base.fg(col) };
            let line = match r {
                NetRow::Rescan => Line::from(vec![
                    Span::styled(" ⟳ ", c(t.accent)),
                    Span::styled(
                        if app.scanning { format!("Scanning {}", spinner()) } else { "Rescan local network".into() },
                        base,
                    ),
                ]),
                NetRow::Connect => {
                    Line::from(vec![Span::styled(" + ", c(t.accent)), Span::styled("Connect to server…", base)])
                }
                NetRow::Mounted(i) => {
                    let m = &app.mounts[*i];
                    Line::from(vec![
                        Span::styled(" ● ", c(t.ok)),
                        Span::styled(m.label(), base.add_modifier(Modifier::BOLD)),
                        Span::styled(format!(" · mounted at {} · u unmount", tilde(&m.path)), c(t.dim)),
                    ])
                }
                NetRow::Host(hi) => {
                    let h = &app.hosts[*hi];
                    Line::from(vec![
                        Span::styled(" ▣ ", c(t.accent)),
                        Span::styled(h.label(), base.add_modifier(Modifier::BOLD)),
                        Span::styled(
                            if h.share_status.is_empty() { String::new() } else { format!(" · {}", h.share_status) },
                            c(t.muted),
                        ),
                    ])
                }
                NetRow::Share(hi, si) => {
                    let h = &app.hosts[*hi];
                    let s = &h.shares[*si];
                    let mounted = app.mounts.iter().any(|m| {
                        m.share.eq_ignore_ascii_case(&s.name)
                            && (m.host.eq_ignore_ascii_case(&h.addr)
                                || h.name.as_deref().is_some_and(|n| m.host.eq_ignore_ascii_case(n)))
                    });
                    Line::from(vec![
                        Span::styled("     ▸ ", c(t.mid)),
                        Span::styled(s.name.clone(), base),
                        Span::styled(
                            if s.comment.is_empty() { String::new() } else { format!(" · {}", s.comment) },
                            c(t.dim),
                        ),
                        Span::styled(if mounted { " · ● mounted" } else { "" }, c(t.ok)),
                    ])
                }
            };
            ListItem::new(line).style(base)
        })
        .collect();
    f.render_stateful_widget(List::new(items).style(Style::default().bg(t.bg)), list_area, &mut app.net_state);
}

// ---------------------------------------------------------------------------
// preview panel
// ---------------------------------------------------------------------------

fn kv(t: &Theme, k: &str, v: String) -> Line<'static> {
    Line::from(vec![
        Span::styled(format!(" {k}  "), Style::default().fg(t.dim)),
        Span::styled(v, Style::default().fg(t.fg)),
    ])
}

fn yes(b: bool) -> &'static str {
    if b {
        "●"
    } else {
        "○"
    }
}

fn draw_preview(f: &mut Frame, app: &mut App, area: Rect) {
    let t = app.theme();
    let inner = panel(f, &t, "Preview", None, false, area);
    app.layout.preview = inner;

    if app.main_view == MainView::Network {
        let key = |k: &str, v: &str| {
            Line::from(vec![
                Span::styled(format!("{k} "), Style::default().fg(t.accent).add_modifier(Modifier::BOLD)),
                Span::styled(v.to_string(), Style::default().fg(t.dim)),
            ])
        };
        let lines = vec![
            Line::raw(""),
            Line::styled(
                "Hosts with SMB (ports 445/139) open on the local network, with their shares.",
                Style::default().fg(t.fg),
            ),
            Line::raw(""),
            key("⏎", "on a host: log in and list its shares"),
            key("⏎", "on a share: log in and mount it"),
            key("u", "on a mounted share: unmount"),
            Line::raw(""),
            Line::styled(
                format!(
                    "{} smbclient · {} gio · {} mount.cifs",
                    yes(fs_ops::which("smbclient")),
                    yes(fs_ops::which("gio")),
                    yes(fs_ops::which("mount.cifs") || Path::new("/sbin/mount.cifs").exists())
                ),
                Style::default().fg(t.muted),
            ),
        ];
        f.render_widget(Paragraph::new(lines).wrap(Wrap { trim: false }), inner);
        return;
    }

    let Some(e) = app.current().cloned() else { return };
    let kind = icons::kind_of(&e);
    let mut info = vec![Line::styled(
        format!(" {}{}", e.name, if e.is_dir { "/" } else { "" }),
        Style::default().fg(t.fg).add_modifier(Modifier::BOLD),
    )];
    info.push(kv(&t, "Type", kind.label().to_string()));
    if !e.is_dir {
        info.push(kv(&t, "Size", fs_ops::human_size(e.size)));
    }
    info.push(kv(&t, "Modified", fs_ops::format_time(e.modified)));
    info.push(kv(
        &t,
        "Perms",
        format!("{} ({:o})", fs_ops::format_mode(e.mode, e.is_dir, e.is_symlink), e.mode & 0o7777),
    ));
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
        Paragraph::new(info)
            .wrap(Wrap { trim: true })
            .block(Block::default().borders(Borders::TOP).border_style(Style::default().fg(t.border))),
        parts[1],
    );
    if vis.height == 0 || vis.width == 0 {
        return;
    }

    if is_img {
        let key =
            ThumbKey { path: e.path.clone(), cols: vis.width, rows: vis.height, mode: img_mode.expect("checked") };
        if !app.thumb_ready(&key) {
            f.render_widget(
                Paragraph::new(Line::styled(format!("{} loading thumbnail", spinner()), Style::default().fg(t.muted)))
                    .alignment(Alignment::Center),
                vis,
            );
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
                                .map(|(c, (red, g, b))| {
                                    Span::styled(c.to_string(), Style::default().fg(Color::Rgb(*red, *g, *b)))
                                })
                                .collect::<Vec<_>>(),
                        )
                    })
                    .collect();
                f.render_widget(Paragraph::new(lines).alignment(Alignment::Center), vis);
            }
            ThumbData::Imgcat { cols, rows, .. } => {
                f.render_widget(Clear, vis);
                f.render_widget(Block::default().style(Style::default().bg(t.bg)), vis);
                let x = vis.x + vis.width.saturating_sub(*cols) / 2;
                slot = Some(Rect::new(x, vis.y, *cols, *rows));
            }
            ThumbData::Error(err) => {
                f.render_widget(
                    Paragraph::new(vec![
                        Line::styled("Can't show this image", Style::default().fg(t.bright)),
                        Line::styled(err.clone(), Style::default().fg(t.muted)),
                    ])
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
            let mut lines: Vec<Line> = vec![Line::raw("")];
            lines.extend(art_lines(&t, Kind::Folder, t.bg, false));
            lines.push(Line::raw(""));
            lines.push(Line::styled(
                format!("{items} item{}", if items == 1 { "" } else { "s" }),
                Style::default().fg(t.dim),
            ));
            f.render_widget(Paragraph::new(lines).alignment(Alignment::Center), vis);
        }
        PreviewInfo::Text(lines) => {
            let text: Vec<Line> = lines
                .into_iter()
                .take(vis.height as usize)
                .map(|l| Line::styled(l, Style::default().fg(t.dim)))
                .collect();
            f.render_widget(Paragraph::new(text), vis);
        }
        PreviewInfo::Binary => {
            f.render_widget(
                Paragraph::new(vec![
                    Line::raw(""),
                    Line::styled("Binary file · no preview", Style::default().fg(t.muted)),
                ])
                .alignment(Alignment::Center),
                vis,
            );
        }
        PreviewInfo::Unreadable(err) => {
            f.render_widget(
                Paragraph::new(vec![Line::raw(""), Line::styled(err, Style::default().fg(t.bright))])
                    .alignment(Alignment::Center)
                    .wrap(Wrap { trim: true }),
                vis,
            );
        }
    }
}

// ---------------------------------------------------------------------------
// status bar ([bracketed] fields) and prompt line
// ---------------------------------------------------------------------------

fn draw_status(f: &mut Frame, app: &mut App, area: Rect) {
    let t = app.theme();
    let base = Style::default().bg(t.bar).fg(t.fg);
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
    let rw = w(&right);

    let left: Line = if let Some(j) = &app.job {
        let pct = (j.done as f64 / j.total.max(1) as f64 * 100.0).min(100.0);
        let filled = (pct / 5.0) as usize;
        Line::from(vec![
            Span::styled(format!(" {} {} ", spinner(), j.label), base.add_modifier(Modifier::BOLD)),
            Span::styled("█".repeat(filled), base.fg(t.bright)),
            Span::styled("░".repeat(20 - filled.min(20)), base.fg(t.dim)),
            Span::styled(format!(" {pct:.0}% {}", j.current), base),
        ])
    } else if let Some(d) = app.drag.as_ref().filter(|d| d.active) {
        let what = if d.paths.len() == 1 {
            format!("'{}'", folder_name(&d.paths[0]))
        } else {
            format!("{} items", d.paths.len())
        };
        let text = match &d.target {
            Some(dest) if *dest == fs_ops::trash_files_dir() => format!(" Release to move {what} to the trash"),
            Some(dest) => format!(" Release to move, copy or link {what} into {}", folder_name(dest)),
            None => " Drag onto a folder, a sidebar place or the path · Esc cancels".to_string(),
        };
        Line::from(Span::styled(text, base.add_modifier(Modifier::BOLD)))
    } else if let Some((msg, err, _)) = &app.status {
        Line::from(Span::styled(
            format!(" {msg}"),
            if *err { base.fg(t.error).add_modifier(Modifier::BOLD) } else { base },
        ))
    } else if !app.filter.is_empty() {
        Line::from(Span::styled(format!(" filter: {} · Esc clears it", app.filter), base.add_modifier(Modifier::BOLD)))
    } else {
        Line::from(Span::styled(format!(" {}", tilde(&app.cwd)), base.fg(t.dim)))
    };
    let parts = Layout::horizontal([Constraint::Min(1), Constraint::Length(rw)]).split(area);
    f.render_widget(Paragraph::new(left).style(base), parts[0]);
    f.render_widget(Paragraph::new(right).style(base.fg(t.dim)), parts[1]);
}

fn draw_prompt(f: &mut Frame, app: &mut App, area: Rect) {
    let t = app.theme();
    let hints: &[(&str, &str)] = match (app.focus, app.main_view) {
        (Focus::Sidebar, _) => &[
            ("↑↓", "Move"),
            ("Enter", "Open"),
            ("u", "Unmount"),
            ("Del", "Remove bookmark"),
            ("Tab", "Files"),
            ("o", "Options"),
            ("F1", "Help"),
            ("q", "Quit"),
        ],
        (_, MainView::Network) => &[
            ("Enter", "Log in / Mount"),
            ("r", "Rescan"),
            ("u", "Unmount"),
            ("Esc", "Back"),
            ("Tab", "Sidebar"),
            ("o", "Options"),
            ("F1", "Help"),
            ("q", "Quit"),
        ],
        _ => &[
            ("F1", "Help"),
            ("F2", "Menu"),
            ("r", "Rename"),
            ("F7", "New dir"),
            ("^C", "Copy"),
            ("^X", "Cut"),
            ("^V", "Paste"),
            ("Del", "Trash"),
            ("Space", "Mark"),
            ("v", "View"),
            ("/", "Filter"),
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
// popups (A6): centred, square, accent border with the title in it, surface
// background, accent-filled selected row, hint line at the bottom
// ---------------------------------------------------------------------------

fn centered(w: u16, h: u16, area: Rect) -> Rect {
    let w = w.min(area.width);
    let h = h.min(area.height);
    Rect::new(area.x + (area.width - w) / 2, area.y + (area.height - h) / 2, w, h)
}

/// Draw the popup frame and return the inner area.
fn popup(f: &mut Frame, t: &Theme, title: &str, rect: Rect, border: Color) -> Rect {
    f.render_widget(Clear, rect);
    let blk = Block::bordered()
        .border_style(Style::default().fg(border).bg(t.surface))
        .title(Span::styled(
            format!(" {title} "),
            Style::default().fg(border).bg(t.surface).add_modifier(Modifier::BOLD),
        ))
        .style(Style::default().bg(t.surface).fg(t.fg));
    let inner = blk.inner(rect);
    f.render_widget(blk, rect);
    inner
}

fn hint_line(f: &mut Frame, t: &Theme, inner: Rect, text: &str) {
    if inner.height == 0 {
        return;
    }
    f.render_widget(
        Paragraph::new(Span::styled(format!(" {text}"), Style::default().fg(t.dim).bg(t.surface))),
        Rect::new(inner.x, inner.y + inner.height - 1, inner.width, 1),
    );
}

fn row_style(t: &Theme, selected: bool) -> Style {
    if selected {
        Style::default().bg(t.accent).fg(t.on_accent).add_modifier(Modifier::BOLD)
    } else {
        Style::default().bg(t.surface).fg(t.fg)
    }
}

/// One menu row with a label on the left and `right` on the right.
fn menu_row(t: &Theme, label: &str, right: Vec<Span<'static>>, width: u16, selected: bool) -> Line<'static> {
    let st = row_style(t, selected);
    let right_w: usize = right.iter().map(|s| UnicodeWidthStr::width(s.content.as_ref())).sum();
    let label = fit(label, (width as usize).saturating_sub(right_w + 3));
    let pad = (width as usize).saturating_sub(1 + UnicodeWidthStr::width(label.as_str()) + right_w + 1);
    let mut spans = vec![Span::styled(format!(" {label}"), st), Span::styled(" ".repeat(pad), st)];
    for s in right {
        spans.push(if selected { s.style(st) } else { s });
    }
    spans.push(Span::styled(" ", st));
    Line::from(spans)
}

fn draw_modal(f: &mut Frame, app: &mut App, area: Rect) {
    let t = app.theme();
    let mut items: Vec<(Rect, usize)> = Vec::new();
    let rect: Rect;
    let dim = Style::default().fg(t.dim).bg(t.surface);
    match &app.modal {
        Modal::None => return,
        // filter and go-to are typed in the prompt line
        Modal::Input { title, input, .. } => {
            rect = centered(64, 6, area);
            let inner = popup(f, &t, title, rect, t.accent);
            let fw = inner.width.saturating_sub(2) as usize;
            let chars: Vec<char> = input.value.chars().collect();
            let start = input.cursor.saturating_sub(fw.saturating_sub(1));
            let shown: String = chars.iter().skip(start).take(fw).collect();
            let field = Rect::new(inner.x + 1, inner.y + 1, inner.width.saturating_sub(2), 1);
            f.render_widget(Paragraph::new(shown).style(Style::default().bg(t.raised).fg(t.fg)), field);
            hint_line(
                f,
                &t,
                inner,
                if matches!(app.modal, Modal::Input { kind: InputKind::GoTo, .. }) {
                    "⏎ go · Tab complete · Esc cancel"
                } else {
                    "⏎ confirm · Esc cancel"
                },
            );
            f.set_cursor_position((field.x + (input.cursor - start) as u16, field.y));
        }
        Modal::Confirm { title, message, yes, sel, .. } => {
            let msg_lines = (message.chars().count() as u16 / 54) + 1;
            rect = centered(62, msg_lines + 7, area);
            let inner = popup(f, &t, title, rect, t.accent);
            f.render_widget(
                Paragraph::new(message.clone())
                    .style(Style::default().bg(t.surface).fg(t.fg))
                    .wrap(Wrap { trim: true }),
                Rect::new(inner.x + 1, inner.y + 1, inner.width.saturating_sub(2), msg_lines),
            );
            let by = inner.y + inner.height.saturating_sub(3);
            let a = format!(" {yes} ");
            let c = " Cancel ".to_string();
            let total = w(&a) + w(&c) + 3;
            let bx = inner.x + inner.width.saturating_sub(total) / 2;
            let ar = Rect::new(bx, by, w(&a), 1);
            let cr = Rect::new(bx + w(&a) + 3, by, w(&c), 1);
            // the destructive choice is in bright (A6)
            let a_st = if *sel == 0 {
                Style::default().bg(t.bright).fg(t.void).add_modifier(Modifier::BOLD)
            } else {
                Style::default().bg(t.raised).fg(t.bright).add_modifier(Modifier::BOLD)
            };
            let c_st = if *sel == 1 { row_style(&t, true) } else { Style::default().bg(t.raised).fg(t.fg) };
            f.render_widget(Paragraph::new(a).style(a_st), ar);
            f.render_widget(Paragraph::new(c).style(c_st), cr);
            items.push((ar, 0));
            items.push((cr, 1));
            hint_line(f, &t, inner, "← → choose · ⏎ confirm · Esc cancel");
        }
        Modal::RunAsk { path, sel } => {
            let name = path.file_name().unwrap_or_default().to_string_lossy().into_owned();
            rect = centered(62, 8, area);
            let inner = popup(f, &t, &format!("Run \"{name}\"?"), rect, t.accent);
            f.render_widget(
                Paragraph::new("It's an executable file.").style(Style::default().bg(t.surface).fg(t.fg)),
                Rect::new(inner.x + 1, inner.y + 1, inner.width.saturating_sub(2), 1),
            );
            let by = inner.y + inner.height.saturating_sub(3);
            let labels = [" Run ", " Run in terminal ", " Open "];
            let total = labels.iter().map(|l| w(l)).sum::<u16>() + 3 * (labels.len() as u16 - 1);
            let mut bx = inner.x + inner.width.saturating_sub(total) / 2;
            for (i, l) in labels.iter().enumerate() {
                let r = Rect::new(bx, by, w(l), 1);
                let st = if *sel == i { row_style(&t, true) } else { Style::default().bg(t.raised).fg(t.fg) };
                f.render_widget(Paragraph::new(*l).style(st), r);
                items.push((r, i));
                bx += w(l) + 3;
            }
            hint_line(f, &t, inner, "← → choose · ⏎ do it · Esc cancel");
        }
        Modal::Palette { input, sel } => {
            let list = app.palette_items(&input.value);
            let hgt = (list.len() as u16 + 5).clamp(8, area.height.saturating_sub(4).clamp(8, 24));
            rect = centered(72, hgt, area);
            let inner = popup(f, &t, "Menu", rect, t.accent);
            let field = Rect::new(inner.x + 1, inner.y, inner.width.saturating_sub(2), 1);
            let raised = Style::default().bg(t.raised);
            f.render_widget(
                Paragraph::new(Line::from(vec![
                    Span::styled("› ", raised.fg(t.accent).add_modifier(Modifier::BOLD)),
                    Span::styled(input.value.clone(), raised.fg(t.fg)),
                    Span::styled(if input.value.is_empty() { "type to search" } else { "" }, raised.fg(t.muted)),
                ]))
                .style(raised),
                field,
            );
            let before: String = input.value.chars().take(input.cursor).collect();
            f.set_cursor_position((field.x + 2 + w(&before), field.y));
            let rows_h = inner.height.saturating_sub(3) as usize;
            let off = sel.saturating_sub(rows_h.saturating_sub(1));
            for (vi, (label, key, _)) in list.iter().enumerate().skip(off).take(rows_h) {
                let r = Rect::new(inner.x, inner.y + 2 + (vi - off) as u16, inner.width, 1);
                let right = if key.is_empty() { vec![] } else { vec![Span::styled(key.to_string(), dim)] };
                f.render_widget(Paragraph::new(menu_row(&t, label, right, inner.width, vi == *sel)), r);
                items.push((r, vi));
            }
            if list.is_empty() {
                f.render_widget(
                    Paragraph::new(Span::styled(
                        " Nothing matches · Esc closes",
                        Style::default().fg(t.muted).bg(t.surface),
                    )),
                    Rect::new(inner.x, inner.y + 2, inner.width, 1),
                );
            }
            hint_line(f, &t, inner, "⏎ run · ↑↓ move · Esc close");
        }
        Modal::Options { sel } => {
            let opts = app.option_items();
            rect = centered(62, opts.len() as u16 + 4, area);
            let inner = popup(f, &t, "⚙ Options", rect, t.options);
            let sf = Style::default().bg(t.surface);
            for (i, (label, value)) in opts.iter().enumerate() {
                let r = Rect::new(inner.x, inner.y + i as u16, inner.width, 1);
                if r.y >= inner.y + inner.height.saturating_sub(2) {
                    break;
                }
                let right: Vec<Span> = match value.as_str() {
                    "ON" => vec![Span::styled("● on", sf.fg(t.accent).add_modifier(Modifier::BOLD))],
                    "OFF" => vec![Span::styled("○ off", sf.fg(t.muted))],
                    "" => vec![],
                    v if i == 1 => vec![Span::styled(format!("{v} ▸"), sf.fg(t.bright))],
                    v => vec![
                        Span::styled("◂ ", sf.fg(t.mid)),
                        Span::styled(v.to_string(), sf.fg(t.bright)),
                        Span::styled(" ▸", sf.fg(t.mid)),
                    ],
                };
                f.render_widget(Paragraph::new(menu_row(&t, label, right, inner.width, i == *sel)), r);
                items.push((r, i));
            }
            hint_line(f, &t, inner, "⏎ change · ← → step · Esc close");
        }
        Modal::Themes { sel, .. } => {
            rect = centered(58, THEMES.len() as u16 + 4, area);
            let inner = popup(f, &t, "Theme", rect, t.accent);
            for (i, (name, blurb)) in THEMES.iter().enumerate() {
                let r = Rect::new(inner.x, inner.y + i as u16, inner.width, 1);
                let selected = i == *sel;
                let st = row_style(&t, selected);
                let pal = theme::Theme::new(i, &theme::named_palette(i), t.truecolor);
                let mut spans = vec![Span::styled(format!(" {} ", if selected { "●" } else { "○" }), st)];
                for c in [pal.bright, pal.accent, pal.mid, pal.bar, pal.select] {
                    spans.push(Span::styled(
                        "██",
                        Style::default().fg(c).bg(if selected { t.accent } else { t.surface }),
                    ));
                }
                spans.push(Span::styled(format!("  {name:<9} "), st));
                let pad = (inner.width as usize).saturating_sub(26 + blurb.chars().count());
                spans.push(Span::styled(format!("{blurb}{}", " ".repeat(pad)), if selected { st } else { dim }));
                f.render_widget(Paragraph::new(Line::from(spans)).style(st), r);
                items.push((r, i));
            }
            hint_line(f, &t, inner, "⏎ select · ↑↓ preview · Esc back");
        }
        Modal::Creds(form) => {
            let n = form.field_count();
            rect = centered(62, n as u16 * 2 + 6, area);
            let title = match &form.target {
                CredTarget::ListShares { host } => format!("Log in to {host}"),
                CredTarget::Mount { host, share } => format!("Mount //{host}/{share}"),
                CredTarget::MountAsk { host } => format!("Mount a share on {host}"),
            };
            let inner = popup(f, &t, &title, rect, t.accent);
            let labels = ["Username", "Domain", "Password", "Share"];
            let mut cursor = None;
            for (i, label) in labels.iter().enumerate().take(n) {
                let y = inner.y + 1 + i as u16 * 2;
                let focused = form.focus == i;
                f.render_widget(
                    Paragraph::new(Span::styled(
                        format!(" {label:<9}"),
                        Style::default()
                            .bg(t.surface)
                            .fg(if focused { t.accent } else { t.dim })
                            .add_modifier(Modifier::BOLD),
                    )),
                    Rect::new(inner.x, y, 11, 1),
                );
                let field = Rect::new(inner.x + 11, y, inner.width.saturating_sub(13), 1);
                let val = &form.fields[i].value;
                let shown = if i == 2 { "■".repeat(val.chars().count()) } else { val.clone() };
                let fw = field.width as usize;
                let cur = form.fields[i].cursor;
                let start = cur.saturating_sub(fw.saturating_sub(1));
                let shown: String = shown.chars().skip(start).take(fw).collect();
                let st = if focused {
                    Style::default().bg(t.select).fg(t.fg)
                } else {
                    Style::default().bg(t.raised).fg(t.fg)
                };
                f.render_widget(Paragraph::new(shown).style(st), field);
                items.push((field, i));
                if focused {
                    cursor = Some((field.x + (cur - start) as u16, y));
                }
            }
            f.render_widget(
                Paragraph::new(Span::styled(
                    " Leave Username empty for guest access.",
                    Style::default().fg(t.muted).bg(t.surface),
                )),
                Rect::new(inner.x, inner.y + inner.height.saturating_sub(2), inner.width, 1),
            );
            hint_line(f, &t, inner, "Tab next field · ⏎ connect · Esc cancel");
            if let Some(c) = cursor {
                f.set_cursor_position(c);
            }
        }
        Modal::Props { lines, .. } => {
            rect = centered(72, lines.len() as u16 + 4, area);
            let inner = popup(f, &t, "Properties", rect, t.accent);
            let text: Vec<Line> = lines
                .iter()
                .map(|(k, v)| {
                    Line::from(vec![
                        Span::styled(format!(" {k:>13}  "), dim),
                        Span::styled(v.clone(), Style::default().fg(t.fg).bg(t.surface)),
                    ])
                })
                .collect();
            f.render_widget(
                Paragraph::new(text).wrap(Wrap { trim: false }).style(Style::default().bg(t.surface)),
                inner,
            );
            hint_line(f, &t, inner, "p change permissions · Esc close");
        }
        Modal::Menu { items: mitems, sel, x, y } => {
            let mw = (mitems.iter().map(|(l, _)| w(l)).max().unwrap_or(10) + 6).max(30);
            let mh = mitems.len() as u16 + 3;
            let mx = (*x).min(area.width.saturating_sub(mw));
            let my = if *y + mh > area.height { area.height.saturating_sub(mh) } else { *y };
            rect = Rect::new(mx, my, mw.min(area.width), mh.min(area.height));
            let title = match mitems.first().map(|(_, a)| a) {
                Some(MenuAction::DropMove { dest, .. }) => format!("Drop into {}", fit(&folder_name(dest), 24)),
                Some(MenuAction::DropTrash(_)) => "Drop on Trash".to_string(),
                Some(MenuAction::Open | MenuAction::Run(_)) => "Actions".to_string(),
                _ => "Folder".to_string(),
            };
            let inner = popup(f, &t, &title, rect, t.accent);
            for (i, (label, action)) in mitems.iter().enumerate() {
                if i as u16 >= inner.height.saturating_sub(1) {
                    break;
                }
                let r = Rect::new(inner.x, inner.y + i as u16, inner.width, 1);
                if *action == MenuAction::Separator {
                    f.render_widget(
                        Paragraph::new("─".repeat(inner.width as usize))
                            .style(Style::default().bg(t.surface).fg(t.border)),
                        r,
                    );
                } else {
                    let selected = i == *sel;
                    let destructive = matches!(action, MenuAction::Delete | MenuAction::EmptyTrash);
                    let mut line = menu_row(&t, label, vec![], inner.width, selected);
                    if destructive && !selected {
                        line = line.patch_style(Style::default().fg(t.bright));
                    }
                    f.render_widget(Paragraph::new(line), r);
                }
                items.push((r, i));
            }
            hint_line(f, &t, inner, "⏎ select · Esc close");
        }
        Modal::Help { scroll } => {
            rect = centered(80, area.height.saturating_sub(4).min(HELP.len() as u16 + 4), area);
            let inner = popup(f, &t, "Help · file_killer", rect, t.accent);
            let lines: Vec<Line> = HELP
                .iter()
                .map(|(k, v)| {
                    if k.is_empty() {
                        Line::styled(
                            format!(" {}", v.to_uppercase()),
                            Style::default().fg(t.accent).add_modifier(Modifier::BOLD),
                        )
                    } else {
                        Line::from(vec![
                            Span::styled(
                                format!("   {k:<32}"),
                                Style::default().fg(t.bright).add_modifier(Modifier::BOLD),
                            ),
                            Span::styled(v.to_string(), Style::default().fg(t.fg)),
                        ])
                    }
                })
                .collect();
            let body = Rect::new(inner.x, inner.y, inner.width, inner.height.saturating_sub(1));
            f.render_widget(
                Paragraph::new(Text::from(lines)).scroll((*scroll, 0)).style(Style::default().bg(t.surface)),
                body,
            );
            hint_line(f, &t, inner, "↑↓ scroll · Esc close");
        }
        Modal::Message { title, text, error } => {
            let n = text.lines().count() as u16;
            rect = centered(78, (n + 4).min(area.height), area);
            let inner = popup(f, &t, title, rect, if *error { t.bright } else { t.accent });
            f.render_widget(
                Paragraph::new(text.clone()).wrap(Wrap { trim: false }).style(Style::default().bg(t.surface).fg(t.fg)),
                Rect::new(inner.x + 1, inner.y, inner.width.saturating_sub(2), inner.height.saturating_sub(1)),
            );
            hint_line(f, &t, inner, "any key to close");
        }
    }
    app.layout.modal = rect;
    app.layout.modal_items = items;
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn fit_shortens_with_ellipsis() {
        assert_eq!(fit("hello", 10), "hello");
        assert_eq!(fit("hello world", 6), "hello…");
    }

    #[test]
    fn labels_wrap_and_keep_extension() {
        assert_eq!(wrap_label("short.txt", 12), vec!["short.txt"]);
        let l = wrap_label("a really long file name for testing.jpeg", 12);
        assert_eq!(l.len(), 2);
        assert!(l[1].ends_with(".jpeg"), "{l:?}");
        assert!(l.iter().all(|s| UnicodeWidthStr::width(s.as_str()) <= 12), "{l:?}");
    }
}

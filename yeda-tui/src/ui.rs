use crate::table;
use unicode_width::{UnicodeWidthChar, UnicodeWidthStr};
use crate::field;
use yeda_core::clusters::Kind;
use crate::app::{App, Chooser, GraphTab, GUIDE, HelpPage, Mode, Pane, PickKind, Prompt, RightView, Typing};
use crate::keydoc;
use crate::keys::{self, Keymap, Scheme};
use yeda_core::browse::SortField;
use yeda_core::search::{self, FILTER_FIELDS, FieldHit, Hits};
use yeda_core::assist::{Action, Step};
use yeda_core::annotations::Annotation;
use yeda_core::browse::Filter;
use yeda_core::library::{Library, Pdf, Ref};
use ratatui::prelude::*;
use ratatui::symbols::Marker;
use ratatui::widgets::canvas::{Canvas, Line as CanvasLine};
use ratatui::widgets::{Block, Cell, Clear, List, ListItem, ListState, Paragraph, Row, Table, TableState, Wrap};
use ratatui_image::StatefulImage;
use std::collections::HashMap;
use yeda_core::graph::Graph;

fn block(title: String, focused: bool) -> Block<'static> {
    let style = if focused { Style::new().fg(Color::Cyan) } else { Style::new() };
    Block::bordered().title(title).border_style(style)
}

/// Records a bordered list (with its scroll offset) or column under `pane`, for mouse clicks.
fn clickable(app: &mut App, pane: Pane, area: Rect, offset: Option<usize>) {
    app.clickable.push((pane, area.inner(layout::Margin::new(1, 1)), offset));
}

fn color(c: &str) -> Option<Color> {
    c.parse().ok()
}

fn tag_style(lib: &Library, tag: &str) -> Style {
    lib.tag_colors.get(tag).and_then(|c| color(c)).map_or(Style::new(), |c| Style::new().fg(c))
}

/// How the characters a fuzzy search matched are drawn.
pub(crate) const HIT: Style = Style::new().fg(Color::Yellow).add_modifier(Modifier::BOLD.union(Modifier::UNDERLINED));

/// `text` with the chars at `hits` (sorted) styled as a match.
pub(crate) fn hit_spans(text: &str, hits: &[u32], base: Style) -> Vec<Span<'static>> {
    let mut spans = Vec::new();
    let mut run = String::new();
    let mut run_hit = false;
    let mut flush = |run: &mut String, hit: bool| {
        if !run.is_empty() {
            spans.push(Span::styled(std::mem::take(run), if hit { base.patch(HIT) } else { base }));
        }
    };
    for (i, c) in text.chars().enumerate() {
        let hit = hits.binary_search(&(i as u32)).is_ok();
        if hit != run_hit {
            flush(&mut run, run_hit);
            run_hit = hit;
        }
        run.push(c);
    }
    flush(&mut run, run_hit);
    spans
}

fn label(f: &Filter, lib: &Library, hits: &[u32]) -> Line<'static> {
    match f {
        Filter::All => Line::from("All"),
        Filter::Search(name, _) => Line::from([vec![Span::raw("⌕ ")], hit_spans(name, hits, Style::new())].concat()),
        Filter::Collection(c) => {
            let depth = c.matches('/').count();
            let leaf = c.rsplit('/').next().unwrap();
            let offset = (c.chars().count() - leaf.chars().count()) as u32;
            let hits: Vec<u32> = hits.iter().filter_map(|h| h.checked_sub(offset)).collect();
            Line::from([vec![Span::raw("  ".repeat(depth))], hit_spans(leaf, &hits, Style::new())].concat())
        }
        Filter::Tag(t) => {
            let style = tag_style(lib, t);
            Line::from([vec![Span::styled("#", style)], hit_spans(t, hits, style)].concat())
        }
    }
}

pub fn status_glyph(status: &str) -> &'static str {
    match status {
        "New" => "✦",
        "To Read" => "○",
        "In Progress" => "◐",
        "Read" => "●",
        "Not Reading" => "✕",
        _ => "?",
    }
}

/// The colour of alternate rows: the terminal's own background, a little lighter, so the stripes
/// read as texture rather than as a second colour.
pub fn alternate((r, g, b): (u8, u8, u8)) -> Color {
    let lighten = |c: u8| (c as f32 * 0.88 + 128.0 * 0.12).round() as u8;
    Color::Rgb(lighten(r), lighten(g), lighten(b))
}

/// Shades every other row, so a line is easy to follow across a wide list.
fn stripe(bg: Option<Color>, i: usize) -> Style {
    match bg {
        Some(bg) if !i.is_multiple_of(2) => Style::new().bg(bg),
        _ => Style::new(),
    }
}

fn row(r: &Ref, lib: &Library, marked: bool, hits: &Hits, width: Option<usize>) -> Text<'static> {
    let year = r.year.map(|y| y.to_string()).unwrap_or_default();
    let author: String = r.authors.first().and_then(|a| a.split(',').next()).unwrap_or("").chars().take(16).collect();
    let mark = if marked { Span::styled("▌", Style::new().fg(Color::Yellow)) } else { Span::raw(" ") };
    let mut spans = vec![mark, Span::raw(format!("{} ", status_glyph(&r.status)))];
    spans.extend(hit_spans(&year, &hits.year, Style::new()));
    spans.push(Span::raw(format!("{}  ", " ".repeat(4usize.saturating_sub(year.chars().count())))));
    spans.extend(hit_spans(&author, &hits.author, Style::new()));
    spans.push(Span::raw(format!("{} ", " ".repeat(16 - author.chars().count()))));
    for t in r.tags.iter().filter(|t| lib.tag_colors.contains_key(*t)) {
        spans.push(Span::styled("●", tag_style(lib, t)));
    }
    spans.push(Span::raw(" "));
    if hits.text {
        spans.push(Span::styled("¶ ", Style::new().fg(Color::Cyan).bold()));
    }
    let title = hit_spans(&r.title, &hits.title, Style::new());
    if let Some(width) = width {
        let indent: usize = spans.iter().map(Span::width).sum();
        if width > indent {
            let mut parts = wrap_spans(title, width - indent).into_iter();
            spans.extend(parts.next().unwrap());
            let lines = std::iter::once(Line::from(spans)).chain(parts.map(|mut part| {
                part.insert(0, Span::raw(" ".repeat(indent)));
                Line::from(part)
            }));
            return Text::from(lines.collect::<Vec<_>>());
        }
    }
    spans.extend(title);
    Text::from(Line::from(spans))
}

fn labelled(rows: Vec<(String, Vec<Span<'static>>)>) -> Vec<Line<'static>> {
    let width = rows.iter().map(|(name, _)| name.chars().count()).max().unwrap_or(0).max(10) + 2;
    rows.into_iter().map(|(name, value)| Line::from([vec![Span::styled(format!("{name:<width$}"), Style::new().dim())], value].concat())).collect()
}

fn field(rows: &mut Vec<(String, Vec<Span<'static>>)>, name: &str, value: Vec<Span<'static>>) {
    if value.iter().any(|s| !s.content.is_empty()) {
        rows.push((name.to_owned(), value));
    }
}

fn hits_of<'a>(hits: &'a [FieldHit], field: &str, value: usize) -> &'a [u32] {
    hits.iter().find(|h| h.field == field && h.value == value).map_or(&[], |h| &h.indices)
}

fn details(r: &Ref, lib: &Library, hits: &[FieldHit], text_match: bool) -> Text<'static> {
    let mut rows: Vec<(String, Vec<Span<'static>>)> = Vec::new();
    let mut lines = vec![Line::from(hit_spans(&r.title, hits_of(hits, "title", 0), Style::new().bold())), Line::default()];
    let single = |name: &str, text: String| hit_spans(&text, hits_of(hits, name, 0), Style::new());
    let joined = |name: &str, values: &[String], separator: &'static str, style: &dyn Fn(&str) -> Style| -> Vec<Span<'static>> {
        values
            .iter()
            .enumerate()
            .flat_map(|(i, v)| [vec![Span::raw(if i > 0 { separator } else { "" })], hit_spans(v, hits_of(hits, name, i), style(v))].concat())
            .collect()
    };
    field(&mut rows, "key", single("key", r.key.clone()));
    if text_match {
        rows.push(("fulltext".into(), vec![Span::styled("matched in the PDF text", Style::new().fg(Color::Cyan))]));
    }
    field(&mut rows, "type", single("type", r.kind.clone()));
    field(&mut rows, "authors", joined("authors", &r.authors, "; ", &|_| Style::new()));
    field(&mut rows, "year", single("year", r.year.map(|y| y.to_string()).unwrap_or_default()));
    field(&mut rows, "doi", single("doi", r.doi.clone().unwrap_or_default()));
    field(&mut rows, "status", single("status", r.status.clone()));
    field(&mut rows, "tags", joined("tags", &r.tags, ", ", &|t| tag_style(lib, t)));
    field(&mut rows, "collections", joined("collections", &r.collections, ", ", &|_| Style::new()));
    for p in &r.pdfs {
        field(&mut rows, "pdf", vec![Span::raw(format!("{}:{}", p.storage, p.path))]);
    }
    for (k, v) in &r.extra {
        field(&mut rows, k, single(k, v.as_str().map(String::from).unwrap_or_else(|| v.to_string())));
    }
    lines.extend(labelled(rows));
    Text::from(lines)
}

fn annotation_text(a: &Annotation) -> Text<'static> {
    let mut lines = vec![Line::from(Span::styled(format!("{} · p. {}", a.kind, a.page), Style::new().dim()))];
    if let Some(t) = &a.text {
        let bar = Style::new().fg(a.color.as_deref().and_then(color).unwrap_or(Color::Yellow));
        lines.extend(t.lines().map(|l| Line::from(vec![Span::styled("▌ ", bar), Span::raw(l.to_string()).italic()])));
    }
    if let Some(c) = &a.comment {
        lines.push(Line::default());
        lines.extend(c.lines().map(|l| Line::from(l.to_string())));
    }
    Text::from(lines)
}

fn draw_annotations(f: &mut Frame, app: &mut App, area: Rect) {
    app.sync_annots();
    let focused = app.pane == Pane::Right;
    let [top, bottom] = Layout::vertical([Constraint::Percentage(35), Constraint::Percentage(65)]).areas(area);
    let several = app.annots.iter().any(|(p, _)| app.annots.first().is_some_and(|(first, _)| first.id != p.id));
    let items: Vec<ListItem> = app
        .annots
        .iter()
        .map(|(pdf, a)| {
            let color = a.color.as_deref().and_then(color).unwrap_or(Color::Gray);
            let summary = a.text.as_deref().or(a.comment.as_deref()).unwrap_or(&a.kind);
            let file = if several { format!("{} ", pdf_name(pdf)) } else { String::new() };
            ListItem::new(Line::from(vec![
                Span::styled("▌", Style::new().fg(color)),
                Span::styled(file, Style::new().dim()),
                Span::raw(format!("p.{:<4} {}", a.page, summary.replace('\n', " "))),
            ]))
        })
        .collect();
    let items = striped(items, app.stripe);
    let title = format!("Annotations ({})", app.annots.len());
    let mut state = ListState::default().with_selected(Some(app.annot_sel));
    f.render_stateful_widget(
        List::new(items)
            .block(block(title, focused))
            .highlight_style(Style::new().add_modifier(Modifier::REVERSED)),
        top,
        &mut state,
    );
    clickable(app, Pane::Right, top, Some(state.offset()));

    let outer = block(String::new(), false);
    let inner = outer.inner(bottom);
    f.render_widget(outer, bottom);
    let Some(a) = app.annots.get(app.annot_sel) else {
        let extract = app.keymap.key_for("annotations", "extract");
        f.render_widget(Paragraph::new(format!("No annotations. Press {extract} to extract them from the PDF.")).dim(), inner);
        return;
    };
    let text = annotation_text(&a.1);
    if app.image.is_none() {
        f.render_widget(Paragraph::new(text).wrap(Wrap { trim: false }), inner);
        return;
    }
    let [caption, picture] = Layout::vertical([Constraint::Length(text.height() as u16), Constraint::Fill(1)]).areas(inner);
    f.render_widget(Paragraph::new(text).wrap(Wrap { trim: false }), caption);
    if let Some(state) = &mut app.image {
        f.render_stateful_widget(StatefulImage::default(), picture, state);
    }
}

/// Shares `spare` columns of width between the columns narrower than they `want`, evenly, none
/// past what it wants.
fn widen(widths: &mut [u16], want: &[u16], mut spare: u16) {
    loop {
        let short: Vec<usize> = (0..widths.len()).filter(|&i| widths[i] < want[i]).collect();
        if short.is_empty() || spare == 0 {
            return;
        }
        let share = (spare / short.len() as u16).max(1);
        for i in short {
            let more = share.min(want[i] - widths[i]).min(spare);
            widths[i] += more;
            spare -= more;
        }
    }
}

fn draw_table(f: &mut Frame, app: &mut App, area: Rect) {
    let rows = app.table_rows();
    let focused = app.pane == Pane::Right;
    let Some(t) = &mut app.table else { return };
    let columns: Vec<String> = table::columns(&app.lib, &t.name).into_iter().map(|c| c.name).collect();
    t.row = t.row.min(rows.len().saturating_sub(1));
    t.col = t.col.min(columns.len().saturating_sub(1));
    let wants: Vec<u16> = columns
        .iter()
        .enumerate()
        .map(|(c, name)| {
            let widest = rows.iter().map(|r| r[c].lines().next().unwrap_or_default().chars().count()).max().unwrap_or(0);
            widest.max(name.chars().count()).max(4).min(u16::MAX as usize) as u16
        })
        .collect();
    let mut widths: Vec<u16> = columns.iter().zip(&wants).map(|(name, &w)| w.min(if name == "key" { 20 } else { 40 })).collect();
    let vis = t.visible(columns.len());
    if !vis.contains(&t.col) {
        t.col = vis.iter().copied().find(|&c| c > t.col).or(vis.last().copied()).unwrap_or(0);
    }
    let at = vis.iter().position(|&c| c == t.col).unwrap_or(0);
    let inner = area.inner(layout::Margin::new(1, 1));
    let fits = |from: usize, to: usize| vis[from..=to].iter().map(|&c| widths[c] + 1).sum::<u16>() <= inner.width;
    t.left = t.left.min(at);
    while t.left > 0 && fits(t.left - 1, at) {
        t.left -= 1;
    }
    while t.left < at && !fits(t.left, at) {
        t.left += 1;
    }
    let mut right = at + 1;
    while right < vis.len() && fits(t.left, right) {
        right += 1;
    }
    if t.left == 0 && right == vis.len() {
        let spare = inner.width.saturating_sub(vis.iter().map(|&c| widths[c] + 1).sum());
        let mut shown: Vec<u16> = vis.iter().map(|&c| widths[c]).collect();
        widen(&mut shown, &vis.iter().map(|&c| wants[c]).collect::<Vec<_>>(), spare);
        for (&c, w) in vis.iter().zip(shown) {
            widths[c] = w;
        }
    }
    let mut title = format!("Table {} ({})", t.name, rows.len());
    if let Some((c, descending)) = t.sort {
        title += &format!(" {} {}", if descending { "▼" } else { "▲" }, columns[c]);
    }
    if !t.query.is_empty() {
        title += &format!(" · /{}", t.query);
    }
    for (c, v) in &t.filters {
        title += &format!(" · {}:{v}", columns[*c]);
    }
    if !t.hidden.is_empty() {
        let show = app.keymap.key_for("table", "table-show");
        title += &format!(" · {} hidden ({show})", t.hidden.len());
    }
    let shown = &vis[t.left..right];
    let header = Row::new(shown.iter().map(|&c| Cell::from(columns[c].clone()))).style(Style::new().fg(Color::Cyan).bold());
    let near = t.row.saturating_sub(app.page)..=t.row + app.page;
    let words: Vec<String> = t.query.split_whitespace().map(String::from).collect();
    let filters = t.filters.clone();
    let body: Vec<Row> = rows
        .iter()
        .enumerate()
        .map(|(i, r)| {
            let cells = shown.iter().map(|&c| {
                let text = r[c].lines().next().unwrap_or_default();
                if (words.is_empty() && filters.is_empty()) || !near.contains(&i) {
                    return Cell::from(text.to_string());
                }
                let mut hits: Vec<u32> = words.iter().flat_map(|w| app.searcher.indices(w, text).unwrap_or_default()).collect();
                for (_, value) in filters.iter().filter(|(col, value)| *col == c && !value.is_empty() && !value.starts_with('!')) {
                    hits.extend(app.searcher.indices(value, text).unwrap_or_default());
                }
                hits.sort_unstable();
                hits.dedup();
                Cell::from(Line::from(hit_spans(text, &hits, Style::new())))
            });
            Row::new(cells).style(stripe(app.stripe, i))
        })
        .collect();
    let widget = Table::new(body, shown.iter().map(|&c| Constraint::Length(widths[c])))
        .header(header)
        .block(block(title, focused))
        .row_highlight_style(Style::new().add_modifier(Modifier::BOLD))
        .cell_highlight_style(Style::new().add_modifier(Modifier::REVERSED));
    let mut state = TableState::default().with_selected(Some(t.row)).with_selected_column(Some(at - t.left));
    f.render_stateful_widget(widget, area, &mut state);
    if t.open
        && let Some(r) = rows.get(t.row)
    {
        let cell = popup(area, area.width.saturating_sub(4), area.height.saturating_sub(4));
        f.render_widget(Clear, cell);
        let text = if r[t.col].trim().is_empty() { "—".to_string() } else { r[t.col].clone() };
        f.render_widget(Paragraph::new(text).wrap(Wrap { trim: false }).block(block(format!("{} · {}", columns[t.col], r[0]), true)), cell);
    }
    let rows_area = Rect { y: area.y + 1, height: area.height.saturating_sub(1), ..area };
    clickable(app, Pane::Right, rows_area, Some(state.offset()));
}

/// Narrower windows drop the right column, then the library column.
const THREE_COLUMNS: u16 = 120;
const TWO_COLUMNS: u16 = 80;

/// The search and filters applied to the focused column.
fn focused_search(app: &App) -> String {
    match (app.pane, &app.table) {
        (Pane::Sidebar, _) if !app.side_query.is_empty() => format!("library /{}", app.side_query),
        (Pane::List, _) if !app.query.is_empty() => format!("/{}", app.query),
        (Pane::Right, Some(t)) if app.right == RightView::Tables => {
            let columns = table::columns(&app.lib, &t.name);
            let mut parts = Vec::new();
            if !t.query.is_empty() {
                parts.push(format!("table /{}", t.query));
            }
            parts.extend(t.filters.iter().filter_map(|(c, v)| Some(format!("{}: {v}", columns.get(*c)?.name))));
            parts.join(" · ")
        }
        _ => String::new(),
    }
}

pub fn draw(f: &mut Frame, app: &mut App) {
    let [main, bar] = Layout::vertical([Constraint::Fill(1), Constraint::Length(1)]).areas(f.area());
    let [side, list, detail] = match (app.focus, app.pane) {
        (true, Pane::Sidebar) => [main, Rect::ZERO, Rect::ZERO],
        (true, Pane::List) => [Rect::ZERO, main, Rect::ZERO],
        (true, Pane::Right) => [Rect::ZERO, Rect::ZERO, main],
        (false, _) if main.width >= THREE_COLUMNS => {
            Layout::horizontal([Constraint::Percentage(20), Constraint::Percentage(40), Constraint::Percentage(40)]).areas(main)
        }
        (false, _) if main.width >= TWO_COLUMNS => {
            let [side, list] = Layout::horizontal([Constraint::Percentage(30), Constraint::Percentage(70)]).areas(main);
            [side, list, Rect::ZERO]
        }
        (false, _) => [Rect::ZERO, main, Rect::ZERO],
    };
    // A hidden column can't keep the focus; `c` still shows any column on its own.
    if !app.focus && [(Pane::Sidebar, side), (Pane::Right, detail)].iter().any(|&(p, r)| app.pane == p && r.is_empty()) {
        app.pane = Pane::List;
    }
    app.page = main.height.saturating_sub(2) as usize;
    app.clickable.clear();
    clickable(app, Pane::Sidebar, side, None);
    clickable(app, Pane::List, list, None);
    clickable(app, Pane::Right, detail, None);
    let hl = Style::new().add_modifier(Modifier::REVERSED);

    let group = |f: &Filter| match f {
        Filter::All => 0,
        Filter::Search(..) => 1,
        Filter::Collection(_) => 2,
        Filter::Tag(_) => 3,
    };
    let mut items: Vec<ListItem> = Vec::new();
    let mut row_item: Vec<usize> = Vec::new();
    let mut shown_row = 0;
    for (k, &i) in app.side_visible.iter().enumerate() {
        let filter = &app.sidebar[i];
        if k > 0 && group(filter) != group(&app.sidebar[app.side_visible[k - 1]]) {
            items.push(ListItem::new(""));
            row_item.push(k - 1);
        }
        if k == app.side_sel {
            shown_row = items.len();
        }
        let hits = if i == 0 || app.side_query.is_empty() { Vec::new() } else { app.searcher.indices(&app.side_query, filter.name()).unwrap_or_default() };
        items.push(ListItem::new(label(filter, &app.lib, &hits)));
        row_item.push(k);
    }
    app.side_row_item = row_item;
    let title = if app.side_query.is_empty() { "Library".into() } else { format!("Library /{}", app.side_query) };
    let mut state = ListState::default().with_selected(Some(shown_row));
    f.render_stateful_widget(List::new(items).block(block(title, app.pane == Pane::Sidebar)).highlight_style(hl), side, &mut state);
    clickable(app, Pane::Sidebar, side, Some(state.offset()));

    let query = (!app.query.is_empty()).then(|| search::parse(&app.query));
    let near = app.sel.saturating_sub(app.page)..=app.sel + app.page;
    let area = list.inner(layout::Margin::new(1, 1));
    let height = area.height as usize;
    let width = (app.wrap && !area.is_empty()).then_some(area.width as usize);
    let items: Vec<ListItem> = app
        .visible
        .iter()
        .enumerate()
        .map(|(n, &i)| {
            let r = &app.lib.refs[i];
            let hits = match &query {
                Some(q) if near.contains(&n) => app.searcher.hits(q, r),
                _ => Hits::default(),
            };
            let mut text = row(r, &app.lib, app.marked.contains(&r.key), &hits, width);
            if width.is_some() {
                // Ratatui does not render an item that is taller than the viewport.
                text.lines.truncate(height);
            }
            ListItem::new(text).style(stripe(app.stripe, n))
        })
        .collect();
    let heights: Vec<_> = items.iter().map(ListItem::height).collect();
    let order = if app.sort.descending { "▼" } else { "▲" };
    let mut title = format!("References ({}) {order} {}", app.visible.len(), app.sort.field.name());
    if !app.marked.is_empty() {
        title += &format!(" · {} marked", app.marked.len());
    }
    if app.visual.is_some() {
        title += " · VISUAL";
    }
    if !area.is_empty() && std::mem::take(&mut app.center) && !heights.is_empty() {
        app.list_offset = centered(&heights, app.sel, height);
    }
    let mut state = ListState::default().with_selected(Some(app.sel)).with_offset(app.list_offset);
    f.render_stateful_widget(List::new(items).block(block(title, app.pane == Pane::List)).highlight_style(hl), list, &mut state);
    app.list_offset = state.offset();
    app.list_row_item.clear();
    if !area.is_empty() {
        // Ratatui leaves the remaining lines blank if the next item cannot fit in full.
        let rows = heights.iter().enumerate().skip(app.list_offset).scan(height, |remaining, (i, &h)| {
            *remaining = remaining.checked_sub(h)?;
            Some(std::iter::repeat_n(i, h))
        });
        app.list_row_item.extend(rows.flatten());
    }
    clickable(app, Pane::List, list, Some(state.offset()));

    if app.right == RightView::Graph && app.graph.is_some() {
        draw_graph(f, app, detail);
    } else if app.right == RightView::Clusters && app.cluster.is_some() && !detail.is_empty() {
        draw_clusters(f, app, detail);
    } else if app.right == RightView::Annotations && !detail.is_empty() {
        draw_annotations(f, app, detail);
    } else if app.right == RightView::Tables && app.table.is_some() {
        draw_table(f, app, detail);
    } else {
        let text = match app.visible.get(app.sel) {
            Some(&i) => {
                let r = &app.lib.refs[i];
                let hits = query.as_ref().map_or_else(Vec::new, |q| app.searcher.field_hits(q, r));
                let text_match = query.as_ref().is_some_and(|q| app.searcher.text_matched(q, r));
                details(r, &app.lib, &hits, text_match)
            }
            None => Text::default(),
        };
        f.render_widget(
            Paragraph::new(text).wrap(Wrap { trim: false }).block(block("Details".into(), false)),
            detail,
        );
    }

    let prompt = prompt_parts(app);
    let status = match &prompt {
        Some((prefix, typed)) => format!("{prefix}{typed}"),
        None => match app.mode {
            Mode::Pick => app.chooser.as_ref().map_or_else(String::new, |c| {
                let mut label = chooser_label(c);
                if !app.input.is_empty() {
                    label.push_str(" /");
                    label.push_str(&app.input);
                }
                label
            }),
            Mode::SetupPick if app.status.is_empty() => app.setup_picker.as_ref().map_or_else(String::new, |p| {
                let kind = crate::setup::kind_name(p.kind);
                if app.input.is_empty() { kind.into() } else { format!("{kind} /{}", app.input) }
            }),
            _ if !app.status.is_empty() => app.status.clone(),
            _ => focused_search(app),
        },
    };
    let busy = app.busy();
    let spinner = (!busy.is_empty()).then(|| {
        const FRAMES: [char; 10] = ['⠋', '⠙', '⠹', '⠸', '⠼', '⠴', '⠦', '⠧', '⠇', '⠏'];
        let tick = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).unwrap_or_default().as_millis() / 200;
        format!(" {} {} ", FRAMES[tick as usize % FRAMES.len()], busy.join(", "))
    });
    let spinner_width = spinner.as_deref().map_or(0, |s| s.width()).min(bar.width as usize);
    match &prompt {
        Some((prefix, typed)) => {
            let total = (bar.width as usize).saturating_sub(spinner_width);
            let floor = total.min(10);
            let prefix = cut_left(prefix, total - floor);
            let prefix_width = prefix.width();
            let chars: Vec<char> = typed.chars().collect();
            let cursor = chars.len() - app.cursor_back.min(chars.len());
            let (start, end) = window(&chars, cursor, (total - prefix_width).max(floor));
            let mut spans = vec![Span::raw(prefix)];
            if start > 0 {
                spans.push(Span::raw("‹").dim());
            }
            spans.push(Span::raw(chars[start..end].iter().collect::<String>()));
            if end < chars.len() {
                spans.push(Span::raw("›").dim());
            }
            if let Some(c) = &app.completion
                && app.mode == Mode::Prompt(Prompt::Command)
            {
                spans.push(Span::raw("   "));
                // A few earlier candidates stay in view for context.
                for (i, candidate) in c.candidates.iter().enumerate().skip(c.at.saturating_sub(3)) {
                    let span = Span::raw(candidate.clone());
                    spans.push(if i == c.at { span.reversed() } else { span.dim() });
                    spans.push(Span::raw(" "));
                }
            }
            f.render_widget(Paragraph::new(Line::from(spans)), bar);
            let x = prefix_width + usize::from(start > 0) + chars[start..cursor].iter().map(|&c| cells(c)).sum::<usize>();
            f.set_cursor_position(Position { x: bar.x + (x as u16).min(bar.width.saturating_sub(1)), y: bar.y });
        }
        None => f.render_widget(Paragraph::new(status), bar),
    }
    if let Some(spinner) = spinner {
        let width = spinner_width as u16;
        f.render_widget(Paragraph::new(spinner).dim(), Rect { x: bar.right() - width, width, ..bar });
    }
    let anchor = if list.is_empty() { main } else { list };
    if let Some(c) = &app.chooser {
        let height = (c.options.len().min(10) as u16 + 2).min(bar.y);
        let filter = app.keymap.scheme().labels().filter;
        let hint = match c.kind {
            PickKind::Tags => format!(" Enter toggle · Ctrl-A new tag · {filter} filter · Ctrl-S save · Esc cancel "),
            PickKind::AddTags => format!(" Enter toggle · Ctrl-A new tag · {filter} filter · Ctrl-S add · Esc cancel "),
            PickKind::AddTo => format!(" Enter pick · Ctrl-A new collection · {filter} filter · Esc cancel "),
            PickKind::Move => format!(" Enter move · Ctrl-A new collection · {filter} filter · Esc cancel "),
        };
        let width = anchor.width.max(hint.chars().count() as u16 + 2).min(main.width);
        let area = Rect::new(anchor.x.min(main.right() - width), bar.y - height, width, height);
        let items: Vec<ListItem> = c.options.iter().map(|o| ListItem::new(Line::from(hit_spans(&o.label, &o.hits, Style::new())))).collect();
        let sel = (c.typing != Some(Typing::Name)).then_some(c.sel);
        f.render_widget(Clear, area);
        f.render_stateful_widget(
            List::new(items).block(block(hint, true)).highlight_style(hl),
            area,
            &mut ListState::default().with_selected(sel),
        );
    }
    match app.mode {
        Mode::Filter => draw_filter(f, app, main),
        Mode::Setup => draw_setup(f, app, main),
        Mode::InitLlm => draw_init_llm(f, app, main),
        Mode::SetupMenu => draw_setup_menu(f, app, main),
        Mode::SetupPick => draw_setup_pick(f, app, main),
        Mode::Confirm if app.setup_picker.is_some() => draw_setup_pick(f, app, main),
        Mode::Confirm if app.confirms_secret_delete() => draw_secrets(f, app, main),
        Mode::WebSearch => draw_web_search(f, app, main),
        Mode::Discover => draw_discover(f, app, main),
        Mode::Found => draw_found(f, app, main),
        Mode::Git => draw_git(f, app, main),
        Mode::Plan => draw_plan(f, app, main),
        Mode::Diff => draw_diff(f, app, main),
        Mode::Sort => draw_sort(f, app, main),
        Mode::TablePick => draw_table_pick(f, app, main),
        Mode::PdfPick => draw_pdf_pick(f, app, main),
        Mode::History => draw_history(f, app, main),
        Mode::Secrets => draw_secrets(f, app, main),
        Mode::Envvars => draw_envvars(f, app, main),
        Mode::Help(page) => draw_help(f, app, main, page),
        _ => {}
    }
}

fn popup(area: Rect, width: u16, height: u16) -> Rect {
    let [area] = Layout::horizontal([Constraint::Length(width.min(area.width))]).flex(layout::Flex::Center).areas(area);
    let [area] = Layout::vertical([Constraint::Length(height.min(area.height))]).flex(layout::Flex::Center).areas(area);
    area
}

fn draw_filter(f: &mut Frame, app: &App, main: Rect) {
    let Some(form) = &app.form else { return };
    let value_width = (main.width.min(76) as usize).saturating_sub(2 + 12);
    let labels = FILTER_FIELDS.iter().map(|(_, label)| *label).chain(["Text"]);
    let lines: Vec<Line> = labels
        .zip(&form.values)
        .enumerate()
        .map(|(i, (label, value))| {
            let edit = app.edit.as_ref().filter(|_| i == form.sel);
            let mut spans = vec![Span::raw(format!("{label:>10}  ")).bold()];
            if let Some(edit) = edit {
                spans.extend(editing_spans(edit, false, value_width));
            } else {
                spans.push(Span::raw(cut(value, value_width.saturating_sub(2))));
                if i < FILTER_FIELDS.len() { spans.push(Span::raw(" ▾").dim()); }
            }
            let line = Line::from(spans);
            if i == form.sel && edit.is_none() { line.reversed() } else { line }
        })
        .collect();
    let area = popup(main, 76, FILTER_FIELDS.len() as u16 + 3);
    let scroll = follow(form.sel, form.sel + 1, area.height.saturating_sub(2) as usize);
    f.render_widget(Clear, area);
    let delete = app.keymap.scheme().labels().delete;
    let title = format!(" Filter · Enter edit · Ctrl-S apply · {delete} clear · Ctrl-X clear all · Esc ");
    f.render_widget(Paragraph::new(lines).scroll((scroll, 0)).block(block(title, true)), area);
    if let Some(edit) = &app.edit {
        let y = (area.y + 1).saturating_add(form.sel as u16 - scroll);
        let x = area.x.saturating_add(13);
        if y < area.bottom().saturating_sub(1) {
            draw_options(f, edit, Rect::new(x, y, area.right().saturating_sub(x + 1), 1), main);
        }
    }
}

const CODE_INTRO: &str = "yeda opened this link in your browser; allow access, then paste the code it shows below and press Ctrl-S:";

fn draw_init_llm(f: &mut Frame, app: &App, main: Rect) {
    let Some((question, options, sel)) = app.init_llm_picker() else { return };
    let area = popup(main, 64, options.len() as u16 + 2);
    f.render_widget(Clear, area);
    f.render_stateful_widget(
        List::new(options.iter().map(|&(label, _)| ListItem::new(label)))
            .block(block(format!(" {question} · Esc skip LLM setup "), true))
            .highlight_style(Style::new().add_modifier(Modifier::REVERSED)),
        area,
        &mut ListState::default().with_selected(Some(sel)),
    );
}

fn draw_setup(f: &mut Frame, app: &App, main: Rect) {
    let Some(form) = &app.setup else { return };
    let l = app.keymap.scheme().labels();
    let fields = form.fields();
    let only = app.init_setup_field();
    let sign_in = app.init_sign_in();
    let selected_row = if only.is_some() { 0 } else { form.sel };
    let w = fields.iter().map(|(label, _)| label.chars().count()).max().unwrap_or(0).max(10);
    let value_width = (main.width.min(76) as usize).saturating_sub(2 + w + 2);
    let mut lines: Vec<Line> = fields
        .iter()
        .zip(&form.values)
        .enumerate()
        .filter(|(i, _)| only.is_none_or(|field| field == *i))
        .map(|(i, ((label, _), value))| {
            let edit = app.edit.as_ref().filter(|_| i == form.sel);
            let label = match (only, sign_in) {
                (Some(_), true) => "Sign in",
                (Some(_), false) => "API key",
                _ => label,
            };
            let mut spans = vec![Span::raw(format!("{label:>w$}  ")).bold()];
            if let Some(edit) = edit {
                spans.extend(editing_spans(edit, form.masked(i), value_width));
            } else if sign_in {
                spans.push(Span::raw(form.name()));
            } else {
                spans.push(Span::raw(cut(&if form.masked(i) { "•".repeat(value.chars().count()) } else { value.clone() }, value_width.saturating_sub(2))));
                if form.choice(i).is_some() && !form.locked(i) {
                    spans.push(Span::raw(" ▾").dim());
                }
            }
            let line = Line::from(spans);
            if i == form.sel && edit.is_none() { line.reversed() } else { line }
        })
        .collect();
    lines.push(Line::raw(""));
    let hint = if form.sign_in_url.is_some() {
        "waiting for you to finish signing in in the browser…".to_string()
    } else if form.testing && app.setup_waits_for_store() {
        crate::app::SECRET_WAIT.to_string()
    } else if form.testing {
        "testing the connection…".to_string()
    } else if sign_in {
        "Sign in through your browser".to_string()
    } else if only.is_some() {
        format!("Enter the API key for {}", form.name())
    } else {
        fields[form.sel].1.to_string()
    };
    // A hint too long for one line would be cut off, so it wraps; the popup grows for it.
    let width = main.width.min(76) as usize;
    let chars_per_line = width.saturating_sub(2 + w + 2).max(20);
    for hint in wrapped(&hint, chars_per_line) {
        lines.push(Line::raw(format!("{:>w$}  {hint}", "")).dim());
    }
    if let Some(warning) = form.warning() {
        lines.push(Line::raw(""));
        for line in wrapped(warning, chars_per_line) {
            lines.push(Line::raw(format!("{:>w$}  {line}", "")).style(Style::new().fg(Color::Yellow)));
        }
    }
    let link = form.sign_in_url.as_ref().map(|url| {
        let intro = format!("yeda opened the sign-in link in your browser; press {} to copy it, then finish signing in:", l.yes);
        (std::borrow::Cow::Owned(intro), url)
    }).or_else(|| form.code_link.as_ref().map(|(url, _)| (std::borrow::Cow::Borrowed(CODE_INTRO), url)));
    if let Some((intro, url)) = link {
        lines.push(Line::raw(""));
        for hint in wrapped(&intro, chars_per_line) {
            lines.push(Line::raw(format!("{:>w$}  {hint}", "")).dim());
        }
        for line in wrapped(url, chars_per_line) {
            lines.push(Line::raw(format!("{:>w$}  {line}", "")));
        }
        lines.push(Line::raw(""));
    }
    let what = match form.kind {
        crate::setup::Kind::Provider => "LLM › Provider",
        crate::setup::Kind::Llm => "LLM › Profile",
        crate::setup::Kind::Storage => "Storage",
        crate::setup::Kind::Search => "Saved search",
        crate::setup::Kind::Openalex => "OpenAlex API key",
        crate::setup::Kind::Reference => "New reference",
        crate::setup::Kind::Proxy => "Library proxies",
        crate::setup::Kind::Table => "Literature table",
        crate::setup::Kind::Keenable => "Keenable API key",
        crate::setup::Kind::Exa => "Exa API key",
        crate::setup::Kind::Parallel => "Parallel API key",
        crate::setup::Kind::Firecrawl => "Firecrawl API key",
        crate::setup::Kind::Searxng => "SearXNG",
        crate::setup::Kind::LlmDefaults => "LLM › Defaults",
    };
    let height = lines.len().saturating_add(2).min(u16::MAX as usize) as u16;
    let area = popup(main, 76, height.max(5));
    f.render_widget(Clear, area);
    let footer = if app.edit.is_some() {
        " Enter keep · Tab complete · Esc undo · Ctrl-S save ".into()
    } else if app.setting_up_init_llm() {
        if form.testing {
            " Esc skip LLM setup ".into()
        } else if sign_in {
            " Enter sign in · Esc skip LLM setup ".into()
        } else {
            " Enter edit · Ctrl-S save · Esc skip LLM setup ".into()
        }
    } else {
        let save = if matches!(form.kind, crate::setup::Kind::Search | crate::setup::Kind::Reference | crate::setup::Kind::Proxy | crate::setup::Kind::Table | crate::setup::Kind::Provider | crate::setup::Kind::LlmDefaults) { "save" } else { "test and save" };
        format!(" Enter edit · Ctrl-S {save} · {} clear · Esc cancel ", l.delete)
    };
    let scroll = follow(selected_row, selected_row + 1, area.height.saturating_sub(2) as usize);
    f.render_widget(Paragraph::new(lines).scroll((scroll, 0)).block(block(format!(" {what} ·{footer}"), true)), area);
    if let Some(edit) = &app.edit {
        let row_y = (area.y + 1).saturating_add(selected_row as u16 - scroll);
        let left = area.x.saturating_add(w as u16 + 3);
        if row_y < area.bottom().saturating_sub(1) {
            let row = Rect::new(left, row_y, area.right().saturating_sub(left + 1), 1);
            draw_options(f, edit, row, main);
        }
    }
}

/// `items` with every other one shaded.
fn striped(items: Vec<ListItem<'_>>, bg: Option<Color>) -> Vec<ListItem<'_>> {
    items.into_iter().enumerate().map(|(i, item)| item.style(stripe(bg, i))).collect()
}

/// ✓ found in OpenAlex, ◎ already in the library.
fn draw_found(f: &mut Frame, app: &App, main: Rect) {
    let l = app.keymap.scheme().labels();
    let area = popup(main, main.width.saturating_sub(4).min(120), main.height.saturating_sub(2));
    let inner_width = area.width.saturating_sub(2) as usize;
    let marked = match app.found_marked.len() {
        0 => String::new(),
        n => format!("{n} marked · "),
    };
    let frame = block(format!(" Found · {marked}✓ in OpenAlex · ◎ in library · {} mark · Ctrl-A add · {} open · {} close ", l.mark, l.open, l.close), true);
    let inner = frame.inner(area);
    let note = app.found_note.as_ref().map(|note| wrapped(note, inner.width as usize));
    let note_height = note.as_ref().map_or(0, |n| n.len() as u16).min(inner.height.saturating_sub(1));
    let [list, note_area] = Layout::vertical([Constraint::Fill(1), Constraint::Length(note_height)]).areas(inner);
    let blocks: Vec<Vec<Line>> = app
        .found
        .iter()
        .enumerate()
        .map(|(i, c)| {
            let marked = if app.found_marked.contains(&i) { Span::styled("▌", Style::new().fg(Color::Yellow)) } else { Span::raw(" ") };
            let mark = if app.found_in_library(c) { "◎" } else { "✓" };
            let year = c.found.year.or(c.work.as_ref().and_then(|w| w.year)).map(|y| y.to_string()).unwrap_or_default();
            let prefix = format!("{mark} {year:4}  {:<16.16} ", c.authors());
            let indent = 1 + prefix.chars().count();
            let width = inner_width.saturating_sub(indent).max(10);
            let mut lines: Vec<Line> = wrapped(c.title(), width)
                .into_iter()
                .enumerate()
                .map(|(n, line)| if n == 0 { Line::from(vec![marked.clone(), Span::raw(format!("{prefix}{line}"))]) } else { Line::raw(format!("{:indent$}{line}", "")) })
                .collect();
            lines.extend(wrapped(&c.found.why, width).into_iter().map(|line| Line::styled(format!("{:indent$}{line}", ""), Style::new().fg(Color::Gray))));
            lines
        })
        .collect();
    let total: usize = blocks.iter().map(Vec::len).sum::<usize>() + blocks.len().saturating_sub(1);
    // One blank line between results; when they would not fit, whole results alternate in shade instead.
    let spaced = total <= list.height as usize;
    let mut items: Vec<ListItem> = Vec::new();
    for (i, lines) in blocks.into_iter().enumerate() {
        if spaced && i > 0 {
            items.push(ListItem::new(""));
        }
        items.push(ListItem::new(lines).style(if spaced { Style::new() } else { stripe(app.stripe, i) }));
    }
    let selected = if spaced { app.found_sel * 2 } else { app.found_sel };
    f.render_widget(Clear, area);
    f.render_widget(frame, area);
    f.render_stateful_widget(
        List::new(items).highlight_style(Style::new().add_modifier(Modifier::REVERSED)),
        list,
        &mut ListState::default().with_selected(Some(selected)),
    );
    if let Some(note) = note {
        f.render_widget(Paragraph::new(note.join("\n")).style(Style::new().fg(Color::Yellow)), note_area);
    }
}

fn draw_secrets(f: &mut Frame, app: &App, main: Rect) {
    let l = app.keymap.scheme().labels();
    let width = app.secret_items.iter().map(|s| s.label.chars().count()).max().unwrap_or(0);
    let items: Vec<ListItem> = app
        .secret_items
        .iter()
        .map(|s| {
            let style = if s.status == "not set" { Style::new().dim() } else { Style::new().fg(Color::Green) };
            ListItem::new(Line::from(vec![Span::raw(format!("{:<width$}  ", s.label)), Span::styled(s.status.clone(), style)]))
        })
        .collect();
    let items = striped(items, app.stripe);
    let lines = items.iter().map(ListItem::width).max().unwrap_or(0) as u16;
    let area = popup(main, lines.max(48) + 2, items.len() as u16 + 2);
    let title = if app.mode == Mode::Confirm {
        format!(" {} deletes · any other key cancels ", l.yes)
    } else {
        format!(" Secrets · Enter set · {} remove · Esc close ", l.delete)
    };
    f.render_widget(Clear, area);
    f.render_stateful_widget(
        List::new(items)
            .block(block(title, true))
            .highlight_style(Style::new().add_modifier(Modifier::REVERSED)),
        area,
        &mut ListState::default().with_selected(Some(app.secret_sel)),
    );
}

fn draw_envvars(f: &mut Frame, app: &App, main: Rect) {
    let items: Vec<ListItem> = app
        .secret_items
        .iter()
        .map(|s| {
            let mut lines = vec![Line::raw(s.label.clone())];
            lines.extend(s.status.lines().map(|l| {
                let style = if l.starts_with('$') { Style::new().fg(Color::Green) } else { Style::new().fg(Color::Yellow) };
                Line::from(Span::styled(format!("  {l}"), style))
            }));
            ListItem::new(Text::from(lines))
        })
        .collect();
    let items = striped(items, app.stripe);
    let width = items.iter().map(ListItem::width).max().unwrap_or(0) as u16;
    let height = items.iter().map(ListItem::height).sum::<usize>() as u16;
    let area = popup(main, width.max(48) + 2, height + 2);
    f.render_widget(Clear, area);
    f.render_stateful_widget(
        List::new(items).block(block(" Environment variables · Enter copy name · Esc close ".into(), true)).highlight_style(Style::new().add_modifier(Modifier::REVERSED)),
        area,
        &mut ListState::default().with_selected(Some(app.secret_sel)),
    );
}

fn draw_setup_menu(f: &mut Frame, app: &App, main: Rect) {
    let title = if app.setup_menu_llm { " Setup › LLM · Enter change · Esc back " } else { " Setup · Enter change · Esc close " };
    let width = app.setup_menu.iter().map(|row| row.what.chars().count()).max().unwrap_or(0);
    let items = app.setup_menu.iter().map(|row| {
        let what = Span::raw(format!("{:<width$}  ", row.what));
        let (what, about) = match row.blocked {
            Some(reason) => (what.dim(), Span::raw(format!("{} · {reason}", row.about)).dim()),
            None => (what, Span::raw(row.about).dim()),
        };
        ListItem::new(Line::from(vec![what, about]))
    }).collect();
    let items = striped(items, app.stripe);
    let lines = items.iter().map(ListItem::width).max().unwrap_or(0) as u16;
    let area = popup(main, (lines + 2).clamp(50, main.width.saturating_sub(4)), items.len() as u16 + 2);
    f.render_widget(Clear, area);
    f.render_stateful_widget(
        List::new(items)
            .block(block(title.into(), true))
            .highlight_style(Style::new().add_modifier(Modifier::REVERSED)),
        area,
        &mut ListState::default().with_selected(Some(app.setup_menu_sel)),
    );
}

fn draw_setup_pick(f: &mut Frame, app: &App, main: Rect) {
    use crate::setup::Kind;

    let Some(picker) = &app.setup_picker else { return };
    let l = app.keymap.scheme().labels();
    let (default, gutter) = match picker.kind {
        Kind::Llm => (app.lib.llm_defaults.default.as_deref(), "  "),
        Kind::Storage => (app.lib.fulltext.storage.as_deref(), "  "),
        _ => (None, ""),
    };
    let width = picker.options.iter().map(|o| o.name.chars().count()).max().unwrap_or(0);
    let items: Vec<ListItem> = picker
        .options
        .iter()
        .map(|o| {
            let style = Style::new().fg(Color::Yellow).bold();
            let is_default = default == Some(o.name.as_str());
            let base = if is_default { style } else { Style::new() };
            let mut spans = vec![if is_default { Span::styled("★ ", style) } else { Span::raw(gutter) }];
            spans.extend(hit_spans(&o.name, &o.hits, base));
            spans.push(Span::styled(" ".repeat(width - o.name.chars().count() + 2), base));
            spans.push(Span::raw(o.detail.clone()).dim());
            ListItem::new(Line::from(spans))
        })
        .collect();
    let items = striped(items, app.stripe);
    let lines = items.iter().map(ListItem::width).max().unwrap_or(0) as u16;
    let hint = match (app.mode, picker.kind) {
        (Mode::Confirm, _) => format!(" {} deletes · any other key cancels ", l.yes),
        (_, Kind::Storage) => format!(" Enter edit · Ctrl-A add · {} delete · {} filter · {} set default · Esc back ", l.delete, l.filter, l.default),
        _ => format!(" Enter edit · Ctrl-A add · {} delete · {} filter · Esc back ", l.delete, l.filter),
    };
    let width = (lines + 2).max(hint.chars().count() as u16).min(main.width.saturating_sub(4));
    let area = popup(main, width, items.len().max(1) as u16 + 2);
    f.render_widget(Clear, area);
    f.render_stateful_widget(
        List::new(items).block(block(hint, true)).highlight_style(Style::new().add_modifier(Modifier::REVERSED)),
        area,
        &mut ListState::default().with_selected(Some(picker.sel)),
    );
}

fn draw_web_search(f: &mut Frame, app: &App, main: Rect) {
    let Some(form) = &app.web_search else { return };
    let l = app.keymap.scheme().labels();
    let width = main.width.saturating_sub(4).min(100);
    let inner_width = (width as usize).saturating_sub(2);
    let rows = form.rows();
    let mut lines: Vec<Line> = rows
        .iter()
        .enumerate()
        .map(|(i, row)| {
            use crate::websearch::Row;
            if let Some(edit) = app.edit.as_ref().filter(|_| i == form.sel) {
                let label = match row {
                    Row::Provider(p) => p.name(),
                    Row::Queries => "queries",
                    Row::Results => "results",
                    Row::Header(_) => "",
                };
                let mut spans = vec![Span::raw(format!("{label:<26}"))];
                spans.extend(editing_spans(edit, false, inner_width.saturating_sub(26)));
                return Line::from(spans);
            }
            let line = match row {
                Row::Header(text) => Line::raw(*text).dim(),
                Row::Provider(p) => Line::from(vec![Span::raw(format!("{:<26}{}", p.name(), form.state(*p))), Span::raw("  ▾").dim()]),
                Row::Queries => Line::raw(format!("{:<26}{}", "queries", form.settings.discover_queries)),
                Row::Results => Line::raw(format!("{:<26}{}", "results", form.settings.discover_results)),
            };
            if i == form.sel { line.reversed() } else { line }
        })
        .collect();
    lines.push(Line::raw(""));
    lines.extend(wrapped(&form.hint(l.edit), inner_width).into_iter().map(|line| Line::raw(line).dim()));
    if form.store_unavailable {
        lines.push(Line::raw("(secret store unavailable)").dim());
    }
    if form.keyless() {
        lines.extend(wrapped("Keyless providers use a shared free tier.", inner_width).into_iter().map(|line| Line::raw(line).dim()));
    }
    let height = (lines.len() as u16 + 3).min(main.height);
    let area = popup(main, width, height);
    let scroll = follow(form.sel, form.sel + 1, area.height.saturating_sub(2) as usize);
    let title = format!(" Web search · Enter change · {} key/URL · Ctrl-S save · Esc cancel ", l.edit);
    f.render_widget(Clear, area);
    f.render_widget(Paragraph::new(lines).scroll((scroll, 0)).block(block(title, true)), area);
    if let Some(edit) = &app.edit {
        let y = (area.y + 1).saturating_add(form.sel as u16 - scroll);
        let x = area.x.saturating_add(27);
        if y < area.bottom().saturating_sub(1) {
            draw_options(f, edit, Rect::new(x, y, area.right().saturating_sub(x + 1), 1), main);
        }
    }
}

fn draw_discover(f: &mut Frame, app: &App, main: Rect) {
    use crate::discoverform::Row;
    let Some(form) = &app.discover_form else { return };
    let l = app.keymap.scheme().labels();
    let width = main.width.saturating_sub(4).min(100);
    let inner_width = (width as usize).saturating_sub(2);
    let text_width = inner_width.saturating_sub(2).max(10);
    let indented = |text: &str| -> Vec<Line<'static>> { wrapped(text, text_width).into_iter().map(|line| Line::raw(format!("  {line}"))).collect() };
    let mut lines: Vec<Line> = Vec::new();
    let mut selected_lines = (0, 0);
    let mut editing_line = 0;
    for (i, row) in form.rows().iter().enumerate() {
        let first = lines.len();
        let editing = form.edit.as_ref().filter(|_| i == form.sel).map(|(_, edit)| edit);
        let mut row_lines: Vec<Line> = if let Some(edit) = editing {
            let prefix = if *row == Row::AddPaper { "  + " } else { "  " };
            let mut spans = vec![Span::raw(prefix)];
            spans.extend(editing_spans(edit, false, inner_width.saturating_sub(prefix.len())));
            vec![Line::from(spans)]
        } else {
            match row {
                Row::Header(text) => vec![Line::raw(*text).dim()],
                Row::Paper(p) => indented(&form.papers[*p].title),
                Row::AddPaper => vec![Line::raw("  + add a paper").dim()],
                Row::Text if form.text.is_empty() => indented("e.g. swarm exploration under comms loss, must have \"decentralized\" in the title").into_iter().map(|line| line.dim()).collect(),
                Row::Text => indented(&form.text),
                Row::Llm => vec![Line::from(vec![Span::raw(format!("  {}", form.llm_name().unwrap_or("no llm profile"))), Span::raw(" ▾").dim()])],
            }
        };
        if i == form.sel && editing.is_none() {
            row_lines = row_lines.into_iter().map(|line| line.reversed()).collect();
        }
        if *row == Row::Llm
            && let Some(note) = &form.llm_note
        {
            row_lines.extend(indented(note).into_iter().map(|line| line.yellow()));
        }
        if i == form.sel {
            selected_lines = (first, first + row_lines.len());
            editing_line = first;
        }
        lines.extend(row_lines);
    }
    let height = (lines.len() as u16 + 2).min(main.height);
    let area = popup(main, width, height);
    let scroll = follow(selected_lines.0, selected_lines.1, area.height.saturating_sub(2) as usize);
    let title = format!(" Discover · Ctrl-S search · {} search without cache · Esc close ", l.fresh);
    let footer = if form.edit.is_some() {
        " Enter use · Tab complete · Esc cancel ".into()
    } else {
        format!(" Enter edit · Ctrl-A add paper · {} remove ", l.delete)
    };
    let frame = block(title, true)
        .title(Line::from(format!(" {} ", form.summary())).bold().right_aligned())
        .title_bottom(Line::styled(footer, Style::new().fg(Color::Yellow)));
    f.render_widget(Clear, area);
    f.render_widget(Paragraph::new(lines).scroll((scroll, 0)).block(frame), area);
    if let Some((row, edit)) = &form.edit {
        let y = (area.y + 1).saturating_add((editing_line as u16).saturating_sub(scroll));
        let x = area.x.saturating_add(if *row == Row::AddPaper { 5 } else { 3 });
        if y < area.bottom().saturating_sub(1) {
            draw_options(f, edit, Rect::new(x, y, area.right().saturating_sub(x + 1), 1), main);
        }
    }
}

fn draw_sort(f: &mut Frame, app: &App, main: Rect) {
    let items: Vec<ListItem> = SortField::ALL
        .iter()
        .map(|&field| {
            let mark = match (field == app.sort.field, app.sort.descending) {
                (true, false) => "▲ ",
                (true, true) => "▼ ",
                _ => "  ",
            };
            ListItem::new(format!("{mark}{}", field.name()))
        })
        .collect();
    let area = popup(main, 44, items.len() as u16 + 2);
    f.render_widget(Clear, area);
    f.render_stateful_widget(
        List::new(items)
            .block(block(" Sort · Enter again reverses ".into(), true))
            .highlight_style(Style::new().add_modifier(Modifier::REVERSED)),
        area,
        &mut ListState::default().with_selected(Some(app.sort_sel)),
    );
}

fn pdf_name(pdf: &Pdf) -> &str {
    pdf.path.rsplit('/').next().unwrap_or(&pdf.path)
}

/// Breaks `text` into lines of at most `width` characters, on spaces where possible.
pub(crate) fn wrapped(text: &str, width: usize) -> Vec<String> {
    let mut lines = Vec::new();
    for text in text.split('\n') {
        let mut line = String::new();
        for word in text.split(' ') {
            let next = if line.is_empty() { word.to_string() } else { format!("{line} {word}") };
            if line.chars().count() + word.chars().count() + usize::from(!line.is_empty()) > width && !line.is_empty() {
                lines.push(std::mem::take(&mut line));
                line = word.to_string();
            } else {
                line = next;
            }
            // A word longer than the width is cut, so the rest of the hint still shows.
            while line.chars().count() > width {
                let cut: String = line.chars().take(width).collect();
                lines.push(cut);
                line = line.chars().skip(width).collect();
            }
        }
        lines.push(line);
    }
    lines
}

fn push_styled_char(line: &mut Vec<Span<'static>>, c: char, style: Style) {
    if let Some(span) = line.last_mut().filter(|span| span.style == style) {
        span.content.to_mut().push(c);
    } else {
        line.push(Span::styled(String::from(c), style));
    }
}

/// Breaks spans at spaces where possible, keeping each character's style.
fn wrap_spans(spans: Vec<Span<'static>>, width: usize) -> Vec<Vec<Span<'static>>> {
    let chars: Vec<_> = spans.iter().flat_map(|span| span.content.chars().map(|c| (c, span.style, cells(c)))).collect();
    let mut lines = Vec::new();
    let mut line = Vec::new();
    let (mut used, mut start, mut word_width) = (0, 0, 0);
    for end in 0..=chars.len() {
        if let Some(&(c, _, w)) = chars.get(end)
            && c != ' '
        {
            if w <= width {
                word_width += w;
            }
            continue;
        }
        if start > 0 && !line.is_empty() {
            if used + 1 + word_width > width {
                lines.push(std::mem::take(&mut line));
                used = 0;
            } else {
                push_styled_char(&mut line, ' ', chars[start - 1].1);
                used += 1;
            }
        }
        for &(c, style, w) in &chars[start..end] {
            if w > width {
                continue;
            }
            if used + w > width {
                lines.push(std::mem::take(&mut line));
                used = 0;
            }
            push_styled_char(&mut line, c, style);
            used += w;
        }
        start = end + 1;
        word_width = 0;
    }
    lines.push(line);
    lines
}

fn cells(c: char) -> usize {
    c.width().unwrap_or(0)
}

/// The part of `chars` to show in `width` cells so the cursor (at `cursor`, an extra cell at the end) stays visible, leaving a cell for each `‹` `›` marker.
fn window(chars: &[char], cursor: usize, width: usize) -> (usize, usize) {
    let len = chars.len();
    let cursor = cursor.min(len);
    if chars.iter().map(|&c| cells(c)).sum::<usize>() < width {
        return (0, len);
    }
    let markers = |start: usize, end: usize| usize::from(start > 0) + usize::from(end < len);
    let (mut start, mut end) = (cursor, (cursor + 1).min(len));
    let mut used = chars.get(cursor).map_or(1, |&c| cells(c).max(1));
    loop {
        let mut grew = false;
        if start > 0 {
            let w = cells(chars[start - 1]);
            if used + w + markers(start - 1, end) <= width {
                start -= 1;
                used += w;
                grew = true;
            }
        }
        if end < len {
            let w = cells(chars[end]);
            if used + w + markers(start, end + 1) <= width {
                used += w;
                end += 1;
                grew = true;
            }
        }
        if !grew {
            return (start, end);
        }
    }
}

/// `value` cut to `width` cells with `…`.
pub(crate) fn cut(value: &str, width: usize) -> String {
    if value.width() <= width {
        return value.to_owned();
    }
    let mut out = String::new();
    let mut used = 0;
    for c in value.chars() {
        if used + cells(c) + 1 > width {
            break;
        }
        out.push(c);
        used += cells(c);
    }
    if width > 0 {
        out.push('…');
    }
    out
}

/// `text` cut from the left to `width` cells behind a `…`.
fn cut_left(text: &str, width: usize) -> String {
    if text.width() <= width {
        return text.to_owned();
    }
    if width == 0 {
        return String::new();
    }
    let mut tail: Vec<char> = Vec::new();
    let mut used = 1;
    for c in text.chars().rev() {
        if used + cells(c) > width {
            break;
        }
        tail.push(c);
        used += cells(c);
    }
    std::iter::once('…').chain(tail.into_iter().rev()).collect()
}

/// The scroll offset that shows lines `top..bottom` in `height` lines, moving as little as possible.
fn follow(top: usize, bottom: usize, height: usize) -> u16 {
    bottom.saturating_sub(height).min(top) as u16
}

/// The list offset that puts item `sel` in the middle of `height` lines, given each item's height.
fn centered(heights: &[usize], sel: usize, height: usize) -> usize {
    let room = height.saturating_sub(heights[sel]) / 2;
    let (mut offset, mut used) = (sel, 0);
    while offset > 0 && used + heights[offset - 1] <= room {
        offset -= 1;
        used += heights[offset];
    }
    offset
}

fn chooser_label(c: &Chooser) -> String {
    match c.kind {
        PickKind::Tags | PickKind::AddTags => {
            let label = if c.kind == PickKind::AddTags { "add with tags" } else { "tags" };
            format!("{label}: {}", c.tags.iter().map(|t| format!("[{t}]")).collect::<Vec<_>>().join(" "))
        }
        PickKind::Move => "move to collection".into(),
        PickKind::AddTo => "add to collection".into(),
    }
}

/// The status bar's fixed text and the text being typed after it, while a prompt is open.
fn prompt_parts(app: &App) -> Option<(String, String)> {
    let input = || app.input.clone();
    Some(match app.mode {
        Mode::Search => ("/".into(), app.query.clone()),
        Mode::SideSearch => ("library /".into(), app.side_query.clone()),
        Mode::Prompt(Prompt::TagColor) => (format!("color for #{} (#rrggbb or name, empty removes): ", app.current_filter().name()), input()),
        Mode::Prompt(Prompt::Command) => (":".into(), input()),
        Mode::Prompt(Prompt::TableSearch) => ("table /".into(), input()),
        Mode::Prompt(Prompt::TableFilter) => {
            let column = app.table.as_ref().and_then(|t| table::columns(&app.lib, &t.name).into_iter().nth(t.col)).map(|c| c.name).unwrap_or_default();
            (format!("{column} (!x: not x, \"\": empty): "), input())
        }
        Mode::Prompt(Prompt::Add) => ("add DOIs / arXiv IDs / ISBNs: ".into(), app.input.replace('\n', "↵")),
        Mode::Prompt(Prompt::Secret) => (
            format!("secret for {} (Enter on empty cancels): ", app.asking.as_ref().map_or("", |p| p.label.as_str())),
            "•".repeat(app.input.chars().count()),
        ),
        Mode::Pick => {
            let c = app.chooser.as_ref()?;
            match c.typing? {
                Typing::Name => (format!("new {}: ", if matches!(c.kind, PickKind::Tags | PickKind::AddTags) { "tag" } else { "collection" }), input()),
                Typing::Filter => (format!("{} /", chooser_label(c)), input()),
            }
        }
        Mode::SetupPick if app.status.is_empty() => {
            let picker = app.setup_picker.as_ref().filter(|p| p.typing)?;
            (format!("{} /", crate::setup::kind_name(picker.kind)), input())
        }
        _ => return None,
    })
}

pub(crate) fn editing_spans(edit: &field::Edit, masked: bool, width: usize) -> Vec<Span<'static>> {
    let chars: Vec<char> = if masked { edit.buf.chars().map(|_| '•').collect() } else { edit.buf.chars().collect() };
    let cursor = chars.len() - edit.back.min(chars.len());
    let (start, end) = window(&chars, cursor, width);
    let text = |from: usize, to: usize| chars[from..to].iter().collect::<String>();
    let mut spans = Vec::new();
    if start > 0 {
        spans.push(Span::raw("‹").dim());
    }
    spans.push(Span::raw(text(start, cursor)));
    spans.push(Span::styled(chars.get(cursor).copied().unwrap_or(' ').to_string(), Style::new().add_modifier(Modifier::REVERSED)));
    spans.push(Span::raw(text((cursor + 1).min(end), end)));
    if end < chars.len() {
        spans.push(Span::raw("›").dim());
    }
    spans
}

pub(crate) fn draw_options(f: &mut Frame, edit: &field::Edit, row: Rect, limit: Rect) {
    if edit.shown.is_empty() && edit.note.is_none() { return; }
    let height = edit.shown.len().clamp(1, 8) as u16 + 2;
    let below = limit.bottom().saturating_sub(row.bottom());
    let (y, height) = if below >= 3 {
        (row.bottom(), height.min(below))
    } else {
        let height = height.min(row.y.saturating_sub(limit.y));
        (row.y - height, height)
    };
    let area = Rect::new(row.x, y, row.width, height).intersection(limit);
    if area.height < 3 || area.width < 3 { return; }
    let title = edit.note.as_deref().unwrap_or(if edit.kind == field::Kind::Folder {
        " Tab opens folder · Enter uses path · Esc cancels "
    } else {
        " Tab completes · Enter use · Esc cancel "
    });
    let inner = area.width.saturating_sub(2) as usize;
    let items = (0..edit.shown.len()).map(|i| ListItem::new(Line::from(hit_spans(&cut(edit.label(i), inner), edit.hits(i), Style::new()))));
    let mut state = ListState::default().with_selected(edit.sel);
    f.render_widget(Clear, area);
    f.render_stateful_widget(List::new(items).block(block(title.to_owned(), true))
        .highlight_style(Style::new().add_modifier(Modifier::REVERSED)), area, &mut state);
}

fn draw_history(f: &mut Frame, app: &App, main: Rect) {
    let width = main.width.saturating_sub(4).min(100);
    let items = striped(app.history_matches().into_iter().map(|c| ListItem::new(format!(":{c}"))).collect(), app.stripe);
    let height = (items.len().max(1) as u16 + 2).min(main.height.saturating_sub(2));
    let area = popup(main, width, height);
    f.render_widget(Clear, area);
    let title = if app.history_filter.is_empty() { " History · Enter edits ".into() } else { format!(" History: {} · Enter edits ", app.history_filter) };
    f.render_stateful_widget(
        List::new(items).block(block(title, true)).highlight_style(Style::new().add_modifier(Modifier::REVERSED)),
        area,
        &mut ListState::default().with_selected(Some(app.history_sel)),
    );
}

fn draw_pdf_pick(f: &mut Frame, app: &App, main: Rect) {
    let Some(pick) = &app.pdf_pick else { return };
    let width = main.width.saturating_sub(4).min(100);
    let items: Vec<ListItem> = pick
        .pdfs
        .iter()
        .map(|(pdf, n)| {
            let annotations = format!("  {n} annotation{}", if *n == 1 { "" } else { "s" });
            ListItem::new(vec![
                Line::from(vec![Span::raw(pdf_name(pdf).to_string()).bold(), Span::raw(annotations).dim()]),
                Line::from(format!("  {}:{}", pdf.storage, pdf.path)).dim(),
            ])
        })
        .collect();
    let area = popup(main, width, items.len() as u16 * 2 + 2);
    f.render_widget(Clear, area);
    f.render_stateful_widget(
        List::new(items).block(block(" PDF · Enter picks ".into(), true)).highlight_style(Style::new().add_modifier(Modifier::REVERSED)),
        area,
        &mut ListState::default().with_selected(Some(app.pdf_sel)),
    );
}

fn draw_git(f: &mut Frame, app: &App, main: Rect) {
    let Some(g) = &app.git else { return };
    let mut lines: Vec<Line> = g.lines.iter().map(|l| Line::raw(l.clone())).collect();
    match &g.done {
        Some(done) => lines.push(Line::raw(done.clone()).bold()),
        None => lines.push(Line::raw("…").dim()),
    }
    let width = main.width.saturating_sub(4).min(110);
    let height = (lines.len() as u16 + 2).min(main.height.saturating_sub(2));
    let scroll_to_newest = lines.len().saturating_sub(height.saturating_sub(2) as usize);
    let area = popup(main, width, height);
    f.render_widget(Clear, area);
    let title = format!(" :{} · {} ", g.title, if g.done.is_some() { "Esc closes" } else { "running; Esc hides it" });
    f.render_widget(Paragraph::new(lines.split_off(scroll_to_newest)).wrap(Wrap { trim: false }).block(block(title, true)), area);
}

fn draw_plan(f: &mut Frame, app: &App, main: Rect) {
    let Some(plan) = &app.plan else { return };
    let mut lines = Vec::new();
    for (i, step) in plan.steps.iter().enumerate() {
        lines.push(Line::from(vec![Span::raw(format!("{}. ", i + 1)), Span::styled(format!(":{}", step.command()), Style::new().bold())]));
        if matches!(step.action, Action::Tag { .. }) {
            lines.push(Line::raw(format!("   on: {}", tag_target(app, &plan.steps, i))).dim());
        }
        lines.push(Line::raw(format!("   {}", step.reason)).dim());
    }
    let width = main.width.saturating_sub(4).min(110);
    let height = (lines.len() as u16 + 2).min(main.height.saturating_sub(2));
    let area = popup(main, width, height);
    f.render_widget(Clear, area);
    f.render_widget(Paragraph::new(lines).wrap(Wrap { trim: false }).block(block(" :do · Enter runs · Esc cancels ".into(), true)), area);
}

fn tag_target(app: &App, steps: &[Step], i: usize) -> String {
    if let Some((n, ids)) = steps[..i].iter().enumerate().rev().find_map(|(n, step)| match &step.action {
        Action::Add { ids, .. } => Some((n, ids)),
        _ => None,
    }) {
        return format!("the references step {} adds or finds ({})", n + 1, ids.join(", "));
    }
    match app.targets().as_slice() {
        [] => "nothing selected".into(),
        [i] => {
            let r = &app.lib.refs[*i];
            format!("{} ({})", r.key, r.title)
        }
        list => format!("{} marked references", list.len()),
    }
}

fn draw_diff(f: &mut Frame, app: &App, main: Rect) {
    let Some(v) = &app.diff else { return };
    let area = popup(main, main.width.saturating_sub(4), main.height.saturating_sub(2));
    let width = v.changes.iter().map(|c| c.path.chars().count() as u16 + 6).max().unwrap_or(0).min(area.width / 3);
    let [files, diff] = Layout::horizontal([Constraint::Length(width), Constraint::Fill(1)]).areas(area);
    let items: Vec<ListItem> = v
        .changes
        .iter()
        .enumerate()
        .map(|(i, c)| {
            let marked = if v.marked.contains(&i) { Span::styled("▌", Style::new().fg(Color::Yellow)) } else { Span::raw(" ") };
            let color = match c.status {
                'A' => Color::Green,
                'D' => Color::Red,
                'M' => Color::Yellow,
                _ => Color::Magenta,
            };
            ListItem::new(Line::from(vec![marked, Span::styled(format!("{} ", c.status), Style::new().fg(color).bold()), Span::styled(c.path.clone(), Style::new().fg(color))]))
        })
        .collect();
    let items = striped(items, app.stripe);
    let lines: Vec<Line> = v
        .text
        .lines()
        .map(|l| match l.chars().next() {
            _ if l.starts_with("+++") || l.starts_with("---") => Line::raw(l).bold(),
            Some('+') => Line::styled(l, Style::new().fg(Color::Green)),
            Some('-') => Line::styled(l, Style::new().fg(Color::Red)),
            Some('@') => Line::styled(l, Style::new().fg(Color::Cyan)),
            _ => Line::raw(l),
        })
        .collect();
    f.render_widget(Clear, area);
    f.render_stateful_widget(
        List::new(items).block(block(format!(" Changes ({}) ", v.changes.len()), true)).highlight_style(Style::new().add_modifier(Modifier::REVERSED)),
        files,
        &mut ListState::default().with_selected(Some(v.sel)),
    );
    let l = app.keymap.scheme().labels();
    let title = v.changes.get(v.sel).map_or_else(String::new, |c| {
        format!(" {} · {} mark · {} undo · {} scroll · {} close ", c.path, l.mark, l.delete, l.half, l.close)
    });
    f.render_widget(Paragraph::new(lines).scroll((v.scroll, 0)).block(block(title, false)), diff);
}

fn draw_table_pick(f: &mut Frame, app: &App, main: Rect) {
    let width = main.width.saturating_sub(4).min(80);
    let items: Vec<ListItem> = app
        .lib
        .tables
        .iter()
        .map(|(name, t)| ListItem::new(vec![Line::from(name.clone()).bold(), Line::from(format!("  {}", t.columns.join(", "))).dim()]))
        .collect();
    let area = popup(main, width, items.len() as u16 * 2 + 2);
    f.render_widget(Clear, area);
    f.render_stateful_widget(
        List::new(items).block(block(" Table · Enter picks ".into(), true)).highlight_style(Style::new().add_modifier(Modifier::REVERSED)),
        area,
        &mut ListState::default().with_selected(Some(app.table_sel)),
    );
}

/// The keymap as it is, grouped by command, then the commands.
fn key_help(keymap: &Keymap) -> Vec<Line<'static>> {
    let contexts: Vec<(&str, keydoc::Bindings)> = keys::CONTEXTS
        .iter()
        .map(|context| (*context, keymap.bindings(context).iter().map(|(seq, command)| (seq.concat(), command.clone())).collect()))
        .collect();
    let modal = match keymap.scheme() {
        Scheme::Vim => keydoc::MODAL_KEYS,
        Scheme::NonVim => keydoc::MODAL_KEYS_NON_VIM,
    };
    let rows = keydoc::rows(&contexts, modal);
    let width = rows.iter().map(|(k, _)| k.chars().count()).max().unwrap_or(0);
    rows.into_iter()
        .map(|(k, v)| {
            let style = if k.starts_with('[') { Style::new().fg(Color::Cyan).bold() } else { Style::new().fg(Color::Cyan) };
            Line::from(vec![Span::styled(format!("{k:<width$}  "), style), Span::raw(v)])
        })
        .collect()
}

fn draw_help(f: &mut Frame, app: &mut App, main: Rect, page: HelpPage) {
    let l = app.keymap.scheme().labels();
    let (mut title, lines): (String, Vec<Line>) = match page {
        HelpPage::Keys => (
            format!(" yeda {} · Keys · {} scroll · {} search · {} close · :help for the guide ", env!("CARGO_PKG_VERSION"), l.scroll, l.filter, l.close),
            key_help(&app.keymap),
        ),
        HelpPage::Guide => {
            let lines = GUIDE
                .lines()
                .map(|l| if l.starts_with(' ') || l.is_empty() { Line::from(l) } else { Line::from(l).bold().fg(Color::Cyan) })
                .collect();
            (format!(" Guide · {} {} scroll · {} search · {} close ", l.scroll, l.half, l.filter, l.close), lines)
        }
        HelpPage::Providers => {
            let lines = yeda_core::llm::PRESETS
                .lines()
                .map(|l| if l.starts_with('[') { Line::from(l).bold().fg(Color::Cyan) } else { Line::from(l) })
                .collect();
            (format!(" Providers · {} {} scroll · {} search · {} close ", l.scroll, l.half, l.filter, l.close), lines)
        }
        HelpPage::Failed => {
            let copied = if app.report_copied { " · copied to the clipboard" } else { "" };
            (format!(" Failed{copied} · {} close ", l.close), app.report.iter().map(|l| Line::from(l.as_str())).collect())
        }
    };
    app.help_lines = lines.iter().map(|l| l.spans.iter().map(|s| s.content.as_ref()).collect()).collect();
    let lines: Vec<Line> = lines.into_iter().enumerate().map(|(i, l)| highlight(l, &app.help_query, app.help_hit == Some(i))).collect();
    let area = main;
    app.help_scroll = app.help_scroll.min((lines.len() as u16).saturating_sub(area.height.saturating_sub(2)));
    if app.help_typing || !app.help_query.is_empty() {
        title = format!(" /{}{} · {} next/previous · Esc clears ", app.help_query, if app.help_typing { "▏" } else { "" }, l.next_prev);
    }
    f.render_widget(Clear, area);
    f.render_widget(Paragraph::new(lines).scroll((app.help_scroll, 0)).block(block(title, true)), area);
}

/// `line` with each case-insensitive occurrence of `query` highlighted.
/// Marks each occurrence of `query` in `line`; those in the `current` match stand out.
fn highlight<'a>(line: Line<'a>, query: &str, current: bool) -> Line<'a> {
    let text: String = line.spans.iter().map(|s| s.content.as_ref()).collect();
    let lower = text.to_lowercase();
    let query = query.to_lowercase();
    // Lower-casing can change byte lengths outside ASCII; such lines go unhighlighted.
    if query.is_empty() || lower.len() != text.len() || !lower.contains(&query) {
        return line;
    }
    let mut spans = Vec::new();
    let mut at = 0;
    for (i, _) in lower.match_indices(&query) {
        if i < at {
            continue;
        }
        spans.push(Span::raw(text[at..i].to_string()));
        let hit = Span::raw(text[i..i + query.len()].to_string()).black();
        spans.push(if current { hit.on_magenta() } else { hit.on_yellow() });
        at = i + query.len();
    }
    spans.push(Span::raw(text[at..].to_string()));
    Line::from(spans).style(line.style)
}

/// Rows by year, newest at the top; ◉ seeds, ● other library papers, ○ papers outside it. The
/// selected paper is yellow, its neighbours cyan, and the neighbour highlighted in the list a magenta ◆.
/// Unused for edges away from the selection, which would fill a large graph; the selected
/// paper's darker, the picked neighbour's brightest.
const EDGE_COLORS: [Color; 3] = [Color::DarkGray, Color::Yellow, Color::LightYellow];
/// The selected paper's edges in the citation graph, normal and picked: to papers it cites, and from papers citing it.
const CITES_COLORS: [Color; 2] = [Color::Yellow, Color::LightYellow];
const CITED_BY_COLORS: [Color; 2] = [Color::Magenta, Color::LightMagenta];

/// Text rows a year may take before its least important nodes lose their labels.
const MAX_LANES: usize = 4;

#[derive(Clone, Copy, PartialEq)]
enum Label {
    None,
    Right,
    /// Near the right edge.
    Left,
}

struct Placement {
    /// Node → its text row and where its label goes.
    at: HashMap<usize, (usize, Label)>,
    /// Each year's first row.
    years: Vec<(usize, Option<i32>)>,
    rows: usize,
}

/// Splits years into lanes, filled most important node first, so labels never overlap.
fn place(g: &Graph, shown: &[usize], rank: &dyn Fn(usize) -> u8, col: &dyn Fn(usize) -> i32, width: i32) -> Placement {
    let mut out = HashMap::new();
    let mut starts = Vec::new();
    let mut next = 0;
    for (row, year) in g.years.iter().enumerate() {
        let mut members: Vec<usize> = shown.iter().copied().filter(|&i| g.nodes[i].row == row).collect();
        if members.is_empty() {
            continue;
        }
        members.sort_by_key(|&i| (std::cmp::Reverse(rank(i)), col(i)));
        let mut lanes: Vec<Vec<(i32, i32)>> = Vec::new();
        let free = |lane: &[(i32, i32)], (a, b): (i32, i32)| lane.iter().all(|&(s, e)| b <= s || e <= a);
        for i in members {
            let (c, len) = (col(i), node_label(&g.nodes[i]).chars().count() as i32);
            // A cell of margin on each side absorbs rounding in where the canvas prints.
            let (text, side) = if c + 3 + len <= width { ((c - 1, c + 4 + len), Label::Right) } else { ((c - 3 - len, c + 2), Label::Left) };
            let glyph = (c - 1, c + 2);
            let (lane, label) = match lanes.iter().position(|l| free(l, text)) {
                Some(l) => (l, side),
                None if lanes.len() < MAX_LANES => {
                    lanes.push(Vec::new());
                    (lanes.len() - 1, side)
                }
                None => (lanes.iter().position(|l| free(l, glyph)).unwrap_or(0), Label::None),
            };
            lanes[lane].push(if label == Label::None { glyph } else { text });
            out.insert(i, (next + lane, label));
        }
        starts.push((next, *year));
        next += lanes.len();
    }
    Placement { at: out, years: starts, rows: next }
}

/// Starting seeds ⊚, seeds added while exploring ⊙, other library papers ◎, outside papers ○.
fn marker(n: &yeda_core::graph::Node) -> &'static str {
    if n.explored {
        "⊙"
    } else if n.seed {
        "⊚"
    } else if n.key.is_some() {
        "◎"
    } else {
        "○"
    }
}

fn node_label(n: &yeda_core::graph::Node) -> String {
    format!("{} {}", n.first_author, n.year.map(|y| y.to_string()).unwrap_or_default())
}

/// Colours for labels without a tag colour of their own.
const LABEL_COLORS: [Color; 6] = [Color::Green, Color::Blue, Color::Magenta, Color::Red, Color::LightCyan, Color::LightGreen];

fn draw_clusters(f: &mut Frame, app: &mut App, area: Rect) {
    let focused = app.pane == Pane::Right;
    let Some(v) = &app.cluster else { return };
    let nodes = &v.clusters.nodes;
    let near = v.entries();
    let list_height = (near.len() as u16 + 2).clamp(5, area.height / 2);
    let [top, bottom] = Layout::vertical([Constraint::Min(6), Constraint::Length(list_height)]).areas(area);
    let picked = near.get(v.nbr).copied().filter(|_| focused);
    let is_label = |i: usize| nodes[i].kind == Kind::Label;
    let rank = |i: usize| match i {
        _ if i == v.sel => 4,
        _ if Some(i) == picked => 3,
        _ if nodes[v.sel].links.contains(&i) => 2,
        _ if is_label(i) => 1,
        _ => 0,
    };
    let label_color = |i: usize| {
        let colors = nodes.iter().take(i).filter(|n| n.kind == Kind::Label).count();
        let tag = (v.what == "tags").then(|| app.lib.tag_colors.get(&nodes[i].name).and_then(|c| color(c))).flatten();
        tag.unwrap_or(LABEL_COLORS[colors % LABEL_COLORS.len()])
    };
    let text = |i: usize| {
        let n = &nodes[i];
        if !is_label(i) {
            return n.name.clone();
        }
        let name: String = n.name.chars().take(28).collect();
        let cut = if name.len() < n.name.len() { "…" } else { "" };
        format!("{name}{cut} ({})", n.links.len())
    };
    // Text cells already taken, so labels never overlap: the most important nodes claim theirs first.
    let (w, h) = (top.width.saturating_sub(2).max(1) as i32, top.height.saturating_sub(2).max(1) as i32);
    let pos = |i: usize| (nodes[i].x * 0.96 + 0.02, nodes[i].y * 0.9 + 0.05);
    // The cell the canvas prints a point in: it truncates, it doesn't round.
    let cell = |i: usize| {
        let (x, y) = pos(i);
        ((x * (w - 1) as f64) as i32, ((1.0 - y) * (h - 1) as f64) as i32)
    };
    let cell_point = |c: i32, r: i32| (((c as f64 + 0.01) / (w - 1).max(1) as f64).min(1.0), (1.0 - (r as f64 + 0.01) / (h - 1).max(1) as f64).max(0.0));
    let mut order: Vec<usize> = (0..nodes.len()).collect();
    order.sort_by_key(|&i| std::cmp::Reverse(rank(i)));
    let mut taken: Vec<(i32, i32, i32)> = Vec::new();
    let mut labelled = vec![None; nodes.len()];
    for &i in &order {
        let (c, r) = cell(i);
        let len = text(i).chars().count() as i32;
        let free = |(a, b): (i32, i32)| a >= -1 && b <= w + 1 && !taken.iter().any(|&(row, x, y)| row == r && a < y && x < b);
        let side = [(Label::Right, (c - 1, c + 3 + len)), (Label::Left, (c - 2 - len, c + 2))].into_iter().find(|&(_, span)| free(span));
        match side.filter(|_| rank(i) > 0 || is_label(i)) {
            Some((label, (a, b))) => {
                taken.push((r, a, b));
                labelled[i] = Some(label);
            }
            None => taken.push((r, c - 1, c + 2)),
        }
    }
    let canvas = Canvas::default()
        .block(block(format!("{} of {} papers · {} values", v.what, nodes.iter().filter(|n| !matches!(n.kind, Kind::Label)).count(), nodes.iter().filter(|n| n.kind == Kind::Label).count()), focused))
        .marker(Marker::Braille)
        .x_bounds([0.0, 1.0])
        .y_bounds([0.0, 1.0])
        .paint(|ctx| {
            for (level, &color) in EDGE_COLORS.iter().enumerate().skip(1) {
                for &j in &nodes[v.sel].links {
                    if (level == 2) == (Some(j) == picked) {
                        let ((x1, y1), (x2, y2)) = (pos(v.sel), pos(j));
                        ctx.draw(&CanvasLine { x1, y1, x2, y2, color });
                    }
                }
                ctx.layer();
            }
            for &i in order.iter().rev() {
                let style = match rank(i) {
                    4 => Style::new().fg(Color::Yellow),
                    3 => Style::new().fg(Color::LightYellow).bold(),
                    2 => Style::new().fg(Color::Cyan),
                    1 => Style::new().fg(label_color(i)),
                    _ => Style::new().dim(),
                };
                let glyph = match (rank(i), is_label(i)) {
                    (3, _) => "◆",
                    (_, true) => "■",
                    _ => "•",
                };
                let (c, r) = cell(i);
                let (x, y) = cell_point(c, r);
                ctx.print(x, y, Span::styled(glyph, style));
                let start = match labelled[i] {
                    Some(Label::Right) => c + 2,
                    Some(Label::Left) => c - 1 - text(i).chars().count() as i32,
                    _ => continue,
                };
                let (x, y) = cell_point(start, r);
                ctx.print(x, y, Span::styled(text(i), style));
            }
        });
    f.render_widget(canvas, top);

    let row = |i: usize| {
        let n = &nodes[i];
        match n.kind {
            Kind::Label => Line::from(vec![Span::styled("■ ", Style::new().fg(label_color(i))), Span::raw(format!("{} ({})", n.name, n.links.len()))]),
            Kind::Paper(_) => Line::from(format!("• {:<16.16} {}", n.name, n.title)),
        }
    };
    let items: Vec<ListItem> = near.iter().map(|&i| ListItem::new(row(i))).collect();
    let items = striped(items, app.stripe);
    let mut title: Vec<Span> = Vec::new();
    for (all, name) in [(false, "Linked"), (true, "All")] {
        let span = Span::raw(format!(" {name} "));
        title.push(if all == v.all { span.reversed() } else { span.dim() });
    }
    title.push(Span::raw(format!(" · Tab · {} ", nodes[v.sel].name)));
    let mut state = ListState::default().with_selected(focused.then_some(v.nbr));
    let border = if focused { Style::new().fg(Color::Cyan) } else { Style::new() };
    let list = List::new(items).block(Block::bordered().title(Line::from(title)).border_style(border)).highlight_style(Style::new().add_modifier(Modifier::REVERSED));
    f.render_stateful_widget(list, bottom, &mut state);
    clickable(app, Pane::Right, bottom, Some(state.offset()));
}

fn draw_graph(f: &mut Frame, app: &mut App, area: Rect) {
    if area.height < 10 || app.graph.is_none() {
        return;
    }
    let focused = app.pane == Pane::Right;
    let v = app.graph.as_mut().unwrap();
    let near = v.entries();
    let blocks: Vec<Vec<Line<'static>>> = near.iter().map(|(mark, i)| {
        let n = &v.graph.nodes[*i];
        let year = n.year.map(|y| y.to_string()).unwrap_or_default();
        let prefix = format!("{mark:<4}{} {year:4} {:>6} {:<12.12} ", marker(n), n.cited_by, n.first_author);
        let gutter = if v.marked.contains(&n.id) { Span::styled("▌", Style::new().fg(Color::Yellow)) } else { Span::raw(" ") };
        let indent = 1 + prefix.chars().count();
        let width = (area.width as usize).saturating_sub(2 + indent).max(10);
        let mut lines = wrapped(&n.title, width).into_iter();
        let first = Line::from(vec![gutter, Span::raw(format!("{prefix}{}", lines.next().unwrap()))]);
        std::iter::once(first).chain(lines.map(|line| Line::raw(format!("{:indent$}{line}", "")))).collect()
    }).collect();
    let list_height = (blocks.iter().map(Vec::len).sum::<usize>() + 3).clamp(5, (area.height / 2) as usize) as u16;
    let [top, bottom] = Layout::vertical([Constraint::Min(6), Constraint::Length(list_height)]).areas(area);
    let g = &v.graph;
    let picked = near.get(v.nbr).map(|&(_, j)| j).filter(|_| focused);
    let shown: Vec<usize> = if v.ego {
        let (citing, cited) = g.neighbours(v.sel);
        let mut s: Vec<usize> = std::iter::once(v.sel).chain(citing).chain(cited).filter(|&i| !g.nodes[i].hidden).collect();
        s.sort();
        s.dedup();
        s
    } else {
        (0..g.nodes.len()).filter(|&i| !g.nodes[i].hidden).collect()
    };
    let rank = |i: usize| match i {
        _ if i == v.sel => 4,
        _ if Some(i) == picked => 3,
        _ if near.iter().any(|&(_, j)| j == i) => 2,
        _ if g.nodes[i].seed => 1,
        _ => 0,
    };
    let ranks: Vec<u8> = (0..g.nodes.len()).map(rank).collect();
    let rank = |i: usize| ranks[i];
    let width = top.width.saturating_sub(2).max(1) as f64;
    let canvas_column = |i: usize| ((g.nodes[i].x + 0.15) / 1.15 * (width - 1.0)).round() as i32;
    let Placement { at: placed, years: starts, rows: total } = place(g, &shown, &rank, &canvas_column, width as i32);
    let height = top.height.saturating_sub(2).max(1) as usize;
    let target = picked.unwrap_or(v.sel);
    if v.scroll_for != Some(target) {
        if let Some(&(r, _)) = placed.get(&target) {
            v.scroll = v.scroll.min(r).max((r + 1).saturating_sub(height));
        }
        v.scroll_for = Some(target);
    }
    v.scroll = v.scroll.min(total.saturating_sub(height));
    let v = app.graph.as_ref().unwrap();
    let g = &v.graph;
    let rows = height as f64;
    // The canvas spreads y over height - 1 rows, so these bounds put text row r exactly on screen row r.
    let y = |r: usize| rows - 1.0 - (r as f64 - v.scroll as f64);
    let pos = |i: usize| (g.nodes[i].x, y(placed[&i].0));
    let is_shown = |i: usize| placed.contains_key(&i);
    let label_gap = 2.0 * 1.15 / (width - 1.0);
    let edge = |(a, b): (usize, usize), color| {
        let ((x1, y1), (x2, y2)) = (pos(a), pos(b));
        CanvasLine { x1, y1, x2, y2, color }
    };
    let edges: Vec<(usize, usize)> = g.edges.iter().copied().filter(|&(a, b)| is_shown(a) && is_shown(b)).collect();
    let touches = |(a, b): (usize, usize), i: usize| a == i || b == i;
    // 2: the edge to the picked neighbour, 1: the selected paper's other edges, 0: the rest.
    let edge_level = |e: (usize, usize)| match () {
        _ if touches(e, v.sel) && picked.is_some_and(|p| touches(e, p)) => 2,
        _ if touches(e, v.sel) => 1,
        _ => 0,
    };
    let mut title = format!("Graph of {} ({} papers)", v.scope, g.nodes.iter().filter(|n| !n.hidden).count());
    let key = |action| app.keymap.key_for("graph", action);
    let neighbourhood = key("neighbourhood");
    if v.ego {
        title += &format!(" · neighbourhood: {} · {neighbourhood}: all", shown.len());
    } else {
        title += &format!(" · {neighbourhood}: neighbourhood");
    }
    if total > height {
        let (down, up) = (key("graph-scroll-down"), key("graph-scroll-up"));
        title += &format!(" · rows {}–{} of {} · ", v.scroll + 1, (v.scroll + height).min(total), total);
        if down == "ctrl-e" && up == "ctrl-y" {
            title += "Ctrl-e/y";
        } else {
            title += &format!("{down}/{up}");
        }
    }
    let canvas = Canvas::default()
        .block(block(title, focused))
        .marker(Marker::Braille)
        .x_bounds([-0.15, 1.0])
        .y_bounds([0.0, (rows - 1.0).max(1.0)])
        .paint(|ctx| {
            // The picked neighbour's edge on a later layer, so it crosses over the others.
            for level in 1..=2 {
                for &e in edges.iter().filter(|&&e| edge_level(e) == level) {
                    let colors = if e.0 == v.sel { CITES_COLORS } else { CITED_BY_COLORS };
                    ctx.draw(&edge(e, colors[level - 1]));
                }
                ctx.layer();
            }
            ctx.layer();
            for &(r, year) in &starts {
                if (v.scroll..v.scroll + height).contains(&r) {
                    ctx.print(-0.15, y(r), Span::raw(year.map_or("?".to_string(), |y| y.to_string())).dim());
                }
            }
            // Later prints cover earlier ones, so the papers that matter most go last.
            let mut order = shown.clone();
            order.sort_by_key(|&i| ranks[i]);
            for i in order {
                let (r, label) = placed[&i];
                if !(v.scroll..v.scroll + height).contains(&r) {
                    continue;
                }
                let n = &g.nodes[i];
                let (glyph, style) = match ranks[i] {
                    // Not bold: most terminals turn bold ANSI yellow into the bright yellow of the edges.
                    4 => (None, Style::new().fg(Color::Yellow)),
                    3 => (Some("◆"), Style::new().fg(Color::LightYellow).bold()),
                    2 => (None, Style::new().fg(Color::Cyan)),
                    _ => (None, Style::new().dim()),
                };
                let glyph = glyph.unwrap_or(marker(n));
                let (x, y) = pos(i);
                ctx.print(x, y, Span::styled(glyph, style));
                let text = node_label(n);
                match label {
                    Label::Right => ctx.print(x + label_gap, y, Span::styled(text, style)),
                    Label::Left => ctx.print(x - label_gap / 2.0 * (text.chars().count() + 1) as f64, y, Span::styled(text, style)),
                    Label::None => {}
                }
            }
        });
    f.render_widget(canvas, top);

    let inner_height = bottom.height.saturating_sub(2) as usize;
    // Ratatui skips entire items that are taller than the viewport.
    let heights: Vec<_> = blocks.iter().map(|lines| lines.len().min(inner_height)).collect();
    let items = striped(blocks.into_iter().map(|mut lines| {
        lines.truncate(inner_height);
        ListItem::new(lines)
    }).collect(), app.stripe);
    let mut title: Vec<Span> = Vec::new();
    for tab in GraphTab::ALL {
        let span = Span::raw(format!(" {} ", tab.name()));
        let span = match tab {
            GraphTab::Cites => span.fg(CITES_COLORS[0]),
            GraphTab::CitedBy => span.fg(CITED_BY_COLORS[0]),
            _ => span,
        };
        title.push(if tab == v.tab { span.reversed() } else { span.dim() });
    }
    if !v.marked.is_empty() {
        title.push(Span::raw(format!(" · {} marked · {} mark", v.marked.len(), key("graph-mark"))));
    }
    let order = if v.by_year { "year" } else { "citations" };
    title.push(Span::raw(format!(" · {} · by {order} ({}) · {} {} ", key("graph-tab"), key("graph-sort"), marker(&g.nodes[v.sel]), node_label(&g.nodes[v.sel]))));
    // Start at an offset that includes the selection so rendering and hit-testing fit the same items.
    let selected = focused.then_some(v.nbr).filter(|&i| i < heights.len());
    let offset = selected.map_or(0, |i| {
        let mut room = inner_height - heights[i];
        i - heights[..i].iter().rev().take_while(|&&h| {
            if h > room { return false; }
            room -= h;
            true
        }).count()
    });
    let mut state = ListState::default().with_offset(offset).with_selected(selected);
    let border = if focused { Style::new().fg(Color::Cyan) } else { Style::new() };
    let list = List::new(items).block(Block::bordered().title(Line::from(title)).border_style(border)).highlight_style(Style::new().add_modifier(Modifier::REVERSED));
    f.render_stateful_widget(list, bottom, &mut state);
    let rows = &mut app.graph.as_mut().unwrap().row_item;
    rows.clear();
    for (i, &h) in heights.iter().enumerate().skip(state.offset()) {
        if rows.len() + h > inner_height {
            break;
        }
        rows.resize(rows.len() + h, i);
    }
    clickable(app, Pane::Right, bottom, Some(0));
}

#[cfg(test)]
mod tests {
    #[test]
    fn draws_the_tag_command_and_its_target_in_the_plan() {
        use yeda_core::assist::{Action, Plan, Step};
        let lib = yeda_core::library::Library::parse(None, None, [], None).unwrap();
        let mut app = crate::app::App::new(std::env::temp_dir(), lib, ratatui_image::picker::Picker::halfblocks(), crate::keys::Keymap::load(None).unwrap());
        app.plan = Some(Plan {
            steps: vec![
                Step { action: Action::Add { ids: vec!["2006.11239".into()], to: None }, reason: "Add the paper".into() },
                Step { action: Action::Tag { tags: vec!["diffusion".into()] }, reason: "Tag it".into() },
            ],
            reply: String::new(),
        });
        app.mode = crate::app::Mode::Plan;
        let mut terminal = ratatui::Terminal::new(ratatui::backend::TestBackend::new(100, 30)).unwrap();
        terminal.draw(|f| super::draw(f, &mut app)).unwrap();
        let text: String = terminal.backend().buffer().content().iter().map(|c| c.symbol()).collect();
        assert!(text.contains(":tag diffusion"));
        assert!(text.contains("on: the references step 1 adds or finds (2006.11239)"));
    }

    #[test]
    fn draws_the_discover_form_with_what_it_uses() {
        let lib = yeda_core::library::Library::parse(Some("[providers.p]\nprotocol = \"chat-completions\"\nbase_url = \"https://x.test/v1\"\nauth = \"api-key\"\n[llm.a]\nprovider = \"p\"\nmodel = \"m\"\n"), None, [], None).unwrap();
        let seed = yeda_core::library::Ref { key: "seed".into(), title: "Seed paper".into(), ..Default::default() };
        let mut app = crate::app::App::new(std::path::PathBuf::from("/tmp"), lib, ratatui_image::picker::Picker::halfblocks(), crate::keys::Keymap::load(None).unwrap());
        let mut form = crate::discoverform::DiscoverForm::new(&app.lib, &[&seed], None);
        form.text = "robots".into();
        app.discover_form = Some(form);
        app.mode = crate::app::Mode::Discover;
        let mut terminal = ratatui::Terminal::new(ratatui::backend::TestBackend::new(100, 30)).unwrap();
        terminal.draw(|f| super::draw(f, &mut app)).unwrap();
        let text: String = terminal.backend().buffer().content().iter().map(|c| c.symbol()).collect();
        for want in ["Seed paper", "robots", "add a paper", "uses 1 paper · text · a"] {
            assert!(text.contains(want), "missing {want:?}");
        }
    }

    #[test]
    fn widens_cut_off_columns_into_spare_room() {
        let mut widths = [20, 40, 40, 10];
        super::widen(&mut widths, &[20, 120, 45, 10], 30);
        assert_eq!(widths, [20, 65, 45, 10]);
        let mut widths = [40, 40];
        super::widen(&mut widths, &[100, 100], 11);
        assert_eq!(widths, [46, 45]);
    }

    #[test]
    fn shades_alternate_rows() {
        let bg = Some(super::alternate((30, 30, 46)));
        assert_eq!(super::stripe(bg, 0), super::stripe(bg, 2));
        assert_ne!(super::stripe(bg, 0), super::stripe(bg, 1));
        assert_eq!(super::stripe(bg, 1).bg, bg);
        assert_eq!(super::stripe(None, 1), ratatui::style::Style::new());
    }

    #[test]
    fn lightens_the_background_a_little() {
        assert_eq!(super::alternate((30, 30, 46)), ratatui::style::Color::Rgb(42, 42, 56));
        assert_eq!(super::alternate((255, 255, 255)), ratatui::style::Color::Rgb(240, 240, 240));
        assert_eq!(super::alternate((0, 0, 0)), ratatui::style::Color::Rgb(15, 15, 15));
    }

    fn screen(terminal: &ratatui::Terminal<ratatui::backend::TestBackend>) -> String {
        terminal.backend().buffer().content().iter().map(|c| c.symbol()).collect()
    }

    fn app() -> crate::app::App {
        let lib = yeda_core::library::Library::parse(Some("[providers.p]\nprotocol = \"chat-completions\"\nbase_url = \"https://x.test/v1\"\nauth = \"api-key\"\n[llm.a]\nprovider = \"p\"\nmodel = \"m\"\n"), None, [], None).unwrap();
        crate::app::App::new(std::path::PathBuf::from("/tmp"), lib, ratatui_image::picker::Picker::halfblocks(), crate::keys::Keymap::load(None).unwrap())
    }

    #[test]
    fn the_window_keeps_the_cursor_in_view() {
        let ascii: Vec<char> = "x".repeat(200).chars().collect();
        let wide: Vec<char> = "漢".repeat(100).chars().collect();
        for chars in [&ascii, &wide] {
            for cursor in [0, 100, chars.len()] {
                let (start, end) = super::window(chars, cursor, 20);
                assert!(start <= cursor && cursor <= end && (cursor < chars.len() || end == chars.len()), "{cursor}: {start}..{end}");
                let shown: usize = chars[start..end].iter().map(|&c| super::cells(c)).sum();
                let cells = shown + usize::from(cursor == chars.len()) + usize::from(start > 0) + usize::from(end < chars.len());
                assert!(cells <= 20, "{cursor}: {cells} cells");
            }
        }
    }

    #[test]
    fn discover_wraps_long_text_and_scrolls_to_the_selected_row() {
        let words = |prefix: &str, n: usize| (0..n).map(|i| format!("{prefix}{i:02}")).collect::<Vec<_>>();
        let title = words("title", 16);
        let mut app = app();
        let seed: Vec<yeda_core::library::Ref> = (0..15).map(|i| yeda_core::library::Ref { key: format!("k{i}"), title: if i == 0 { title.join(" ") } else { format!("Paper number {i}") }, ..Default::default() }).collect();
        let mut form = crate::discoverform::DiscoverForm::new(&app.lib, &seed.iter().take(1).collect::<Vec<_>>(), None);
        let text = words("word", 24);
        form.text = text.join(" ");
        form.sel = form.rows().iter().position(|r| *r == crate::discoverform::Row::Text).unwrap();
        app.discover_form = Some(form);
        app.mode = crate::app::Mode::Discover;
        let mut terminal = ratatui::Terminal::new(ratatui::backend::TestBackend::new(60, 12)).unwrap();
        terminal.draw(|f| super::draw(f, &mut app)).unwrap();
        let shown = screen(&terminal);
        for word in title.iter().chain(&text) {
            assert!(shown.contains(word.as_str()), "missing {word}");
        }

        let mut form = crate::discoverform::DiscoverForm::new(&app.lib, &seed.iter().skip(1).collect::<Vec<_>>(), None);
        form.sel = form.papers.len();
        app.discover_form = Some(form);
        terminal.draw(|f| super::draw(f, &mut app)).unwrap();
        assert!(screen(&terminal).contains("Paper number 14"));
    }

    #[test]
    fn a_long_search_scrolls_so_the_end_and_cursor_stay_visible() {
        let mut app = app();
        app.mode = crate::app::Mode::Search;
        app.query = format!("{}tail-end", "q".repeat(300));
        app.cursor_back = 0;
        let mut terminal = ratatui::Terminal::new(ratatui::backend::TestBackend::new(80, 24)).unwrap();
        terminal.draw(|f| super::draw(f, &mut app)).unwrap();
        let bar: String = (0..80).map(|x| terminal.backend().buffer()[(x, 23)].symbol().to_owned()).collect();
        assert!(bar.contains("tail-end"), "{bar}");
        assert!(terminal.get_cursor_position().unwrap().x < 80);
    }

    #[test]
    fn found_wraps_titles_and_the_models_reason() {
        let mut app = app();
        let why: Vec<String> = (0..40).map(|i| format!("why{i:02}")).collect();
        let title: Vec<String> = (0..30).map(|i| format!("name{i:02}")).collect();
        let found = yeda_core::discover::Found { title: title.join(" "), authors: "Doe".into(), year: None, doi: None, url: None, why: why.join(" ") };
        app.found = vec![crate::discover::Candidate { found, work: None, text: None }];
        app.found_note = Some("note ".repeat(40));
        app.mode = crate::app::Mode::Found;
        let mut terminal = ratatui::Terminal::new(ratatui::backend::TestBackend::new(80, 24)).unwrap();
        terminal.draw(|f| super::draw(f, &mut app)).unwrap();
        let shown = screen(&terminal);
        for word in why.iter().chain(&title) {
            assert!(shown.contains(word.as_str()), "missing {word}");
        }
    }

    #[test]
    fn the_graph_list_wraps_long_titles() {
        use crate::app::tests::{graph_app, graph_seed};
        use ratatui::crossterm::event::{KeyModifiers, MouseButton, MouseEvent, MouseEventKind};
        let title: Vec<_> = (0..30).map(|i| format!("name{i:02}")).collect();
        let mut app = graph_app(vec![graph_seed("A", &title.join(" "), 2), graph_seed("B", "Other paper", 1)]);
        app.focus = false;
        app.graph.as_mut().unwrap().nbr = 1;
        let mut terminal = ratatui::Terminal::new(ratatui::backend::TestBackend::new(140, 40)).unwrap();
        terminal.draw(|f| super::draw(f, &mut app)).unwrap();
        let shown = screen(&terminal);
        for word in title {
            assert!(shown.contains(&word), "missing {word}");
        }
        assert_eq!(app.graph.as_ref().unwrap().row_item.get(1), Some(&0));
        let (_, area, _) = *app.clickable.last().unwrap();
        app.on_mouse(MouseEvent { kind: MouseEventKind::Down(MouseButton::Left), column: area.x, row: area.y + 1, modifiers: KeyModifiers::NONE });
        assert_eq!(app.graph.as_ref().unwrap().nbr, 0);
    }

    #[test]
    fn hit_spans_style_exactly_the_matched_chars() {
        let spans = super::hit_spans("Deep Learning", &[0, 3, 5], ratatui::style::Style::new());
        let hit: String = spans.iter().filter(|s| s.style == super::HIT).map(|s| s.content.as_ref()).collect();
        let rest: String = spans.iter().filter(|s| s.style != super::HIT).map(|s| s.content.as_ref()).collect();
        assert_eq!((hit.as_str(), rest.as_str()), ("DpL", "ee earning"));
    }

    fn underlined(terminal: &ratatui::Terminal<ratatui::backend::TestBackend>, x: std::ops::Range<u16>) -> String {
        let buffer = terminal.backend().buffer();
        let hit = |c: &ratatui::buffer::Cell| c.fg == ratatui::style::Color::Yellow && c.modifier.contains(ratatui::style::Modifier::UNDERLINED);
        (0..buffer.area.height).flat_map(|y| x.clone().map(move |x| (x, y))).filter(|&(x, y)| hit(&buffer[(x, y)])).map(|(x, y)| buffer[(x, y)].symbol().to_owned()).collect()
    }

    #[test]
    fn a_fuzzy_search_underlines_what_matched_in_the_list_and_in_the_details() {
        use ratatui::crossterm::event::{KeyCode, KeyEvent};
        let r = "title = \"Deep Learning\"\nauthors = [\"Smith, John\"]\ntags = [\"ml\"]\n";
        let lib = yeda_core::library::Library::parse(None, None, [("a".to_string(), r.to_string())], None).unwrap();
        let mut app = crate::app::App::new(std::path::PathBuf::from("/tmp"), lib, ratatui_image::picker::Picker::halfblocks(), crate::keys::Keymap::load(None).unwrap());
        for key in "/dplearn".chars().map(KeyCode::Char).chain([KeyCode::Enter]) {
            app.on_key(KeyEvent::from(key));
        }
        let mut terminal = ratatui::Terminal::new(ratatui::backend::TestBackend::new(140, 20)).unwrap();
        terminal.draw(|f| super::draw(f, &mut app)).unwrap();
        assert_eq!(underlined(&terminal, 28..84), "DpLearn", "list");
        assert_eq!(underlined(&terminal, 84..140), "DpLearn", "details title; the author and tags did not match");

        for key in [KeyEvent::new(KeyCode::Char('/'), ratatui::crossterm::event::KeyModifiers::NONE), KeyEvent::new(KeyCode::Char('u'), ratatui::crossterm::event::KeyModifiers::CONTROL)] {
            app.on_key(key);
        }
        for key in "tag:ml author:smth".chars().map(KeyCode::Char).chain([KeyCode::Enter]) {
            app.on_key(KeyEvent::from(key));
        }
        terminal.draw(|f| super::draw(f, &mut app)).unwrap();
        assert_eq!(underlined(&terminal, 84..140), "Smthml", "details authors then tags; not the title");
    }

    fn lines(terminal: &ratatui::Terminal<ratatui::backend::TestBackend>) -> Vec<String> {
        let buffer = terminal.backend().buffer();
        (0..buffer.area.height).map(|y| (0..buffer.area.width).map(|x| buffer[(x, y)].symbol()).collect()).collect()
    }

    #[test]
    fn found_results_are_separated_by_a_blank_line_and_summaries_align_with_titles() {
        let mut app = app();
        let found = |title: &str, why: &str| crate::discover::Candidate {
            found: yeda_core::discover::Found { title: title.into(), authors: "Doe".into(), year: None, doi: None, url: None, why: why.into() },
            work: None,
            text: None,
        };
        app.found = vec![found("TitleA", "whyA"), found("TitleB", "whyB")];
        app.mode = crate::app::Mode::Found;
        let mut terminal = ratatui::Terminal::new(ratatui::backend::TestBackend::new(80, 24)).unwrap();
        terminal.draw(|f| super::draw(f, &mut app)).unwrap();
        let rows = lines(&terminal);
        let at = |needle: &str| rows.iter().position(|l| l.contains(needle)).unwrap();
        let col = |needle: &str| rows[at(needle)].split(needle).next().unwrap().chars().count();
        assert_eq!(col("TitleA"), col("whyA"));
        assert_eq!(at("TitleB"), at("whyA") + 2, "one blank line between results: {rows:#?}");
        assert!(rows[at("whyA") + 1].trim_matches(|c| c == '│' || c == ' ').is_empty());
    }

    #[test]
    fn details_leave_a_gap_after_the_longest_label() {
        let r = "title = \"T\"\n[extra]\njournalAbbreviation = \"J Abbr\"\n";
        let lib = yeda_core::library::Library::parse(None, None, [("a".to_string(), r.to_string())], None).unwrap();
        let mut app = crate::app::App::new(std::path::PathBuf::from("/tmp"), lib, ratatui_image::picker::Picker::halfblocks(), crate::keys::Keymap::load(None).unwrap());
        for key in [ratatui::crossterm::event::KeyCode::Char('/'), ratatui::crossterm::event::KeyCode::Enter] {
            app.on_key(key.into());
        }
        let mut terminal = ratatui::Terminal::new(ratatui::backend::TestBackend::new(140, 20)).unwrap();
        terminal.draw(|f| super::draw(f, &mut app)).unwrap();
        let rows = lines(&terminal);
        let row = rows.iter().find(|l| l.contains("journalAbbreviation")).unwrap();
        assert!(row.contains("journalAbbreviation  J Abbr"), "{row}");
    }

    #[test]
    fn the_library_column_has_a_gap_between_groups() {
        let refs = [("a".to_string(), "title = \"A\"\ntags = [\"t1\"]\ncollections = [\"c1\"]\n".to_string())];
        let lib = yeda_core::library::Library::parse(Some("[searches]\n\"S1\" = { query = \"x\" }\n"), None, refs, None).unwrap_or_else(|e| panic!("{e:#}"));
        let mut app = crate::app::App::new(std::path::PathBuf::from("/tmp"), lib, ratatui_image::picker::Picker::halfblocks(), crate::keys::Keymap::load(None).unwrap());
        let mut terminal = ratatui::Terminal::new(ratatui::backend::TestBackend::new(140, 20)).unwrap();
        terminal.draw(|f| super::draw(f, &mut app)).unwrap();
        let rows: Vec<String> = lines(&terminal).iter().map(|l| l.chars().take(28).collect::<String>()).collect();
        let at = |needle: &str| rows.iter().position(|l| l.contains(needle)).unwrap();
        for (above, below) in [("All", "S1"), ("S1", "c1"), ("c1", "#t1")] {
            assert_eq!(at(below), at(above) + 2, "{above} / {below}");
        }
    }

    #[test]
    fn z_z_centers_the_selected_reference() {
        use ratatui::crossterm::event::KeyCode;
        let refs = (0..40).map(|i| (format!("r{i:02}"), format!("title = \"Paper {i:02}\"\n")));
        let lib = yeda_core::library::Library::parse(None, None, refs, None).unwrap();
        let mut app = crate::app::App::new(std::env::temp_dir(), lib, ratatui_image::picker::Picker::halfblocks(), crate::keys::Keymap::load(None).unwrap());
        let mut terminal = ratatui::Terminal::new(ratatui::backend::TestBackend::new(140, 20)).unwrap();
        app.on_key(KeyCode::Char('G').into());
        terminal.draw(|f| super::draw(f, &mut app)).unwrap();
        assert_eq!(app.list_offset, 23);
        for key in ['z', 'z'] {
            app.on_key(KeyCode::Char(key).into());
        }
        terminal.draw(|f| super::draw(f, &mut app)).unwrap();
        assert_eq!(app.list_offset, 31);
        assert_eq!(app.list_row_item[8], 39);
        assert!(lines(&terminal)[9].contains("Paper 39"));
        assert!(terminal.backend().buffer()[(29, 9)].modifier.contains(ratatui::style::Modifier::REVERSED));

        app.on_key(KeyCode::Char('k').into());
        terminal.draw(|f| super::draw(f, &mut app)).unwrap();
        assert_eq!(app.list_offset, 31);
        assert_eq!(app.sel, 38);
    }

    #[test]
    fn w_wraps_long_titles_under_the_title() {
        use ratatui::crossterm::event::{KeyCode, KeyModifiers, MouseButton, MouseEvent, MouseEventKind};
        let title = (1..=30).map(|i| format!("word{i:02}")).collect::<Vec<_>>().join(" ");
        let refs = [
            ("a".into(), "title = \"First paper\"\n".into()),
            ("b".into(), format!("title = \"{title}\"\n")),
            ("c".into(), "title = \"Last paper\"\n".into()),
        ];
        let lib = yeda_core::library::Library::parse(None, None, refs, None).unwrap();
        let mut app = crate::app::App::new(std::env::temp_dir(), lib, ratatui_image::picker::Picker::halfblocks(), crate::keys::Keymap::load(None).unwrap());
        let mut terminal = ratatui::Terminal::new(ratatui::backend::TestBackend::new(60, 20)).unwrap();
        terminal.draw(|f| super::draw(f, &mut app)).unwrap();
        assert!(!screen(&terminal).contains("word30"));

        app.on_key(KeyCode::Char('w').into());
        terminal.draw(|f| super::draw(f, &mut app)).unwrap();
        let rows = lines(&terminal);
        let col = rows.iter().find_map(|line| line.split_once("word01").map(|(prefix, _)| prefix.chars().count())).unwrap();
        let last = rows.iter().position(|line| line.contains("word30")).unwrap();
        assert_eq!(rows[last].chars().enumerate().find(|&(i, c)| i > 0 && c != ' ').unwrap().0, col);

        assert_eq!(app.lib.refs[app.visible[app.sel]].key, "a");
        app.on_mouse(MouseEvent { kind: MouseEventKind::Down(MouseButton::Left), column: col as u16, row: last as u16, modifiers: KeyModifiers::NONE });
        assert_eq!(app.lib.refs[app.visible[app.sel]].key, "b");

        app.on_key(KeyCode::Char('w').into());
        terminal.draw(|f| super::draw(f, &mut app)).unwrap();
        assert!(!screen(&terminal).contains("word30"));
    }

    #[test]
    fn a_wrapped_reference_taller_than_the_view_still_shows_its_start() {
        use ratatui::crossterm::event::KeyCode;
        let title = format!("TitleStart {}", "oversized ".repeat(120));
        let refs = [("a".into(), format!("title = \"{title}\"\n"))];
        let lib = yeda_core::library::Library::parse(None, None, refs, None).unwrap();
        let mut app = crate::app::App::new(std::env::temp_dir(), lib, ratatui_image::picker::Picker::halfblocks(), crate::keys::Keymap::load(None).unwrap());
        let mut terminal = ratatui::Terminal::new(ratatui::backend::TestBackend::new(60, 10)).unwrap();
        app.on_key(KeyCode::Char('w').into());
        terminal.draw(|f| super::draw(f, &mut app)).unwrap();
        assert!(lines(&terminal)[1].contains("TitleStart"));
    }

    #[test]
    fn a_fulltext_match_is_marked_on_the_row_and_in_the_details() {
        use ratatui::crossterm::event::{KeyCode, KeyEvent};
        let lib = yeda_core::library::Library::parse(None, None, [("a".to_string(), "title = \"Cats\"\n".to_string()), ("b".to_string(), "title = \"Dogs\"\n".to_string())], None).unwrap();
        let mut app = crate::app::App::new(std::path::PathBuf::from("/tmp"), lib, ratatui_image::picker::Picker::halfblocks(), crate::keys::Keymap::load(None).unwrap());
        app.searcher.add_text("a", "robot swarm exploration");
        for key in "/text:swarm".chars().map(KeyCode::Char).chain([KeyCode::Enter]) {
            app.on_key(KeyEvent::from(key));
        }
        let mut terminal = ratatui::Terminal::new(ratatui::backend::TestBackend::new(140, 20)).unwrap();
        terminal.draw(|f| super::draw(f, &mut app)).unwrap();
        let rows = lines(&terminal);
        assert!(rows.iter().any(|l| l.contains("¶ Cats")), "{rows:#?}");
        assert!(rows.iter().any(|l| l.contains("matched in the PDF text")));
        assert!(!rows.iter().any(|l| l.contains("Dogs")));
    }
}

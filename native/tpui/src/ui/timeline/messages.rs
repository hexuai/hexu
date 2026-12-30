use super::quotes::AssistantQuote;
use super::{FOOTER_HEIGHT, RowContext, TimelineAction};
use crate::display::{format_duration_secs, home_relative, model_name};
use crate::icons::{FileIcon, Icon};
use crate::protocol::{AgentMetric, ProviderSnapshotEntry};
use crate::state::{AppState, UserImage};
use crate::theme::{Palette, ui_font, ui_row};
use crate::toast::Toast;
use crate::ui::better_paseo::{format_cost, format_tokens};
use crate::ui::find;
use crate::ui::widgets::{
    IconButton, Tone, cached_no_wrap_galley, copy_button, hover_fill, menu_caption, menu_separator,
    paint_file_icon, paint_icon, paint_truncated_text, pointer_in, row_galley_top, tooltip, truncated_galley,
    wrapped_galley,
};
use egui::{Align, CornerRadius, Layout, Margin, Pos2, Rect, Sense, Stroke, StrokeKind, Ui, Vec2};
use fastframe_fonts::Weight;
use std::path::{Path, PathBuf};
use std::sync::{Arc, PoisonError};

#[derive(Clone, Debug, PartialEq, Eq)]
struct AttachedFile {
    name: String,
    path: PathBuf,
    display_path: String,
}

fn is_previewable_image_path(path: &Path) -> bool {
    path.extension()
        .and_then(|e| e.to_str())
        .is_some_and(|ext| {
            matches!(
                ext.to_ascii_lowercase().as_str(),
                "png" | "jpg" | "jpeg" | "webp" | "gif" | "svg"
            )
        })
}

fn is_probably_text_file(path: &Path) -> bool {
    let Ok(meta) = std::fs::metadata(path) else {
        return false;
    };
    if !meta.is_file() || meta.len() > 2 * 1024 * 1024 {
        return false;
    }
    let Ok(mut file) = std::fs::File::open(path) else {
        return false;
    };
    use std::io::Read as _;
    let mut sample = [0u8; 4096];
    let Ok(n) = file.read(&mut sample) else {
        return false;
    };
    !sample[..n].contains(&0) && std::str::from_utf8(&sample[..n]).is_ok()
}

pub(super) fn open_attached_file(ctx: &egui::Context, state: &mut AppState, path: PathBuf) {
    if !path.is_file() {
        state.show_toast(
            Toast::warning("File not found").detail(crate::display::home_relative(&path)),
        );
        return;
    }
    if is_previewable_image_path(&path) {
        crate::media::open_image_file(ctx, &path);
        return;
    }
    if is_probably_text_file(&path) {
        crate::markdown::request_file_preview(ctx, path);
        return;
    }
    if let Err(err) = crate::browser::open_external_file(&path) {
        state.show_toast(Toast::failed("Could not open the file").detail(err));
    }
}

fn resolve_candidate_file(raw: &str, cwd: Option<&str>) -> Option<PathBuf> {
    let trimmed = raw.trim();
    if trimmed.is_empty() || trimmed.contains('\n') || trimmed.contains('\r') {
        return None;
    }
    let resolved = if let Some(rest) = trimmed.strip_prefix("~/") {
        PathBuf::from(std::env::var_os("HOME")?).join(rest)
    } else if Path::new(trimmed).is_absolute() {
        PathBuf::from(trimmed)
    } else if let Some(base) = cwd.filter(|c| !c.trim().is_empty()) {
        Path::new(base.trim()).join(trimmed)
    } else {
        return None;
    };
    resolved.is_file().then_some(resolved)
}

/// Finds `@path` and quoted `"path"` file attachments in a user message that exist on disk.
fn extract_attached_files(text: &str, cwd: Option<&str>, images: &[UserImage]) -> Vec<AttachedFile> {
    if text.is_empty() || (!text.contains('@') && !text.contains('"')) {
        return Vec::new();
    }
    let mut out: Vec<AttachedFile> = Vec::new();
    let mut seen: Vec<PathBuf> = images
        .iter()
        .filter(|im| !im.path.is_empty())
        .map(|im| PathBuf::from(&im.path))
        .collect();

    let mut try_push = |candidate: &str| {
        let path = resolve_candidate_file(candidate, cwd).or_else(|| {
            let trimmed = candidate.trim_end_matches(|c: char| matches!(c, ',' | ';' | ')' | ']' | '.' | ':'));
            (trimmed != candidate).then(|| resolve_candidate_file(trimmed, cwd)).flatten()
        });
        let Some(path) = path else {
            return;
        };
        if seen.iter().any(|existing| existing == &path) {
            return;
        }
        seen.push(path.clone());
        let name = path
            .file_name()
            .and_then(|n| n.to_str())
            .unwrap_or(candidate)
            .to_owned();
        let display_path = home_relative(&path);
        out.push(AttachedFile { name, path, display_path });
    };

    // 1. `@path` tokens (inserted by drag-and-drop).
    let bytes = text.as_bytes();
    let mut i = 0;
    while i < bytes.len() {
        if bytes[i] == b'@' {
            let prev_ok = i == 0
                || text[..i]
                    .chars()
                    .next_back()
                    .is_some_and(|c| c.is_whitespace() || matches!(c, '(' | '[' | '{'));
            if prev_ok {
                let start = i + 1;
                let mut end = start;
                while end < bytes.len() {
                    let ch = text[end..].chars().next().unwrap_or(' ');
                    if ch.is_whitespace() {
                        break;
                    }
                    end += ch.len_utf8();
                }
                if end > start {
                    try_push(&text[start..end]);
                }
                i = end;
                continue;
            }
        }
        i += text[i..].chars().next().map_or(1, char::len_utf8);
    }

    // 2. Quoted `"path"` tokens (inserted by `@` file completion).
    let mut chars = text.char_indices().peekable();
    while let Some((idx, ch)) = chars.next() {
        if ch != '"' {
            continue;
        }
        let mut buf = String::new();
        let mut closed = false;
        while let Some((_, c)) = chars.next() {
            if c == '\\'
                && let Some(&(_, next_c)) = chars.peek()
                && (next_c == '"' || next_c == '\\')
            {
                chars.next();
                buf.push(next_c);
                continue;
            }
            if c == '"' {
                closed = true;
                break;
            }
            if c == '\n' || c == '\r' {
                break;
            }
            buf.push(c);
        }
        let _ = idx;
        if closed && !buf.is_empty() && (buf.contains('/') || buf.contains('.')) {
            try_push(&buf);
        }
    }

    out
}

fn cached_attached_files(
    ui: &Ui,
    row_id: u64,
    text: &str,
    cwd: Option<&str>,
    images: &[UserImage],
) -> Vec<AttachedFile> {
    if text.is_empty() || (!text.contains('@') && !text.contains('"')) {
        return Vec::new();
    }
    let key = ui.scope_id().with(("user_attached_files", row_id, text.len(), images.len(), cwd));
    if let Some(cached) = ui.data(|d| d.get_temp::<Vec<AttachedFile>>(key)) {
        return cached;
    }
    let parsed = extract_attached_files(text, cwd, images);
    ui.data_mut(|d| d.insert_temp(key, parsed.clone()));
    parsed
}

/// The widest the bubble of a user message gets in a conversation `column` wide.
pub(super) fn user_bubble_width(column: f32, percent: u8) -> f32 {
    /// Keeps the text readable where the share of a narrow column is only a few words wide.
    const LEAST: f32 = 320.0;
    (column * f32::from(percent) / 100.0).max(LEAST).min(column)
}

pub(super) fn show_user_message(
    ui: &mut Ui,
    row_id: u64,
    text: &str,
    images: &[UserImage],
    time: &str,
    ctx: &RowContext<'_>,
) {
    const PAD_X: i8 = 14;
    const PAD_Y: i8 = 10;
    let p = ctx.p;
    let column = ui.available_width();
    let markdown = crate::markdown::may_have_code_markup(text);
    let frame = egui::Frame::new()
        .inner_margin(Margin::symmetric(PAD_X, PAD_Y))
        .corner_radius(CornerRadius {
            nw: 16,
            ne: 5,
            sw: 16,
            se: 16,
        })
        .fill(if markdown { p.surface1 } else { p.surface2 })
        .stroke(Stroke::new(1.0, p.border));
    let margins = frame.total_margin().sum().x;
    let max_text = (user_bubble_width(column, ctx.opts.user_bubble_percent) - margins).max(1.0);
    let style = ctx.md_style();
    let parsed = markdown.then(|| crate::ui::detail_render::cached_markdown_doc(text));
    let mut parsed = parsed
        .as_ref()
        .map(|parsed| parsed.lock().unwrap_or_else(PoisonError::into_inner));
    let text_palette = p.on_card();
    let paragraph = parsed
        .as_mut()
        .and_then(|md| md.single_paragraph_galley(ui, &text_palette, style.font_size, max_text));
    let galley = (!markdown && !text.is_empty()).then(|| {
        let body = Weight::Regular.font_id(ctx.opts.content_font_size);
        wrapped_galley(ui, text, body, p.foreground, max_text)
    });
    let attached_files = cached_attached_files(ui, row_id, text, ctx.cwd, images);
    let file_galleys: Vec<_> = attached_files
        .iter()
        .map(|file| {
            ui.painter().layout_no_wrap(
                file.name.clone(),
                ui_font(Weight::Regular, 12.0),
                p.foreground,
            )
        })
        .collect();
    let files_width = if file_galleys.is_empty() {
        0.0
    } else {
        let mut total = 0.0f32;
        for (idx, g) in file_galleys.iter().enumerate() {
            if idx > 0 {
                total += 6.0;
            }
            total += (g.size().x + 34.0).min(max_text);
        }
        total.min(max_text)
    };
    let images_width = crate::media::user_images_width(ui, images, ctx.remote_images, max_text);
    let text_width = match (&paragraph, &galley) {
        (Some(g), _) | (_, Some(g)) => g.size().x,
        _ if markdown => max_text,
        _ => 0.0,
    };
    let inner_w = text_width.max(images_width).max(files_width).min(max_text);
    let top = ui.cursor().top();
    let right = ui.cursor().left() + column;
    let bubble_left = right - inner_w - margins;
    let mut bubble = ui.new_child(
        egui::UiBuilder::new()
            .id_salt(("user_message", row_id))
            .max_rect(Rect::from_min_max(
                Pos2::new(bubble_left, top),
                Pos2::new(right, f32::INFINITY),
            ))
            .layout(Layout::top_down(Align::Min)),
    );
    let shown = frame.show(&mut bubble, |ui| {
        ui.set_min_width(inner_w);
        ui.spacing_mut().item_spacing.y = 0.0;
        let mut has_above = false;
        if let Some(md) = parsed.as_mut() {
            if let Some(galley) = paragraph {
                md.render_single_paragraph(ui, &text_palette, galley, ctx.cwd);
            } else {
                md.render_with_images(ui, &text_palette, style, ctx.cwd, None, Some(ctx.images()));
            }
            md.active_selection_text(ui, ctx.agent_id);
            has_above = true;
        } else if let Some(galley) = galley {
            let slot = find::slot(ui);
            let label = ui.add(egui::Label::new(Arc::clone(&galley)).selectable(true));
            find::mark(ui, slot, label.rect.min, &galley);
            let row = AssistantQuote::row_id(ui, ctx.agent_id, row_id);
            AssistantQuote::observe_row(ui, row, label.rect, ctx.agent_id);
            has_above = true;
        }
        if !images.is_empty() {
            if has_above {
                ui.add_space(8.0);
            }
            let needed = crate::media::show_user_images(ui, p, images, ctx.remote_images, inner_w);
            if !needed.is_empty() {
                ctx.remote_image_requests.borrow_mut().extend(needed);
            }
            has_above = true;
        }
        if !attached_files.is_empty() {
            if has_above {
                ui.add_space(8.0);
            }
            ui.horizontal_wrapped(|ui| {
                ui.spacing_mut().item_spacing = Vec2::splat(6.0);
                for (file, label) in attached_files.iter().zip(file_galleys) {
                    let chip_w = (label.size().x + 34.0).min(inner_w);
                    let (rect, resp) = ui.allocate_exact_size(
                        Vec2::new(chip_w, 26.0),
                        Sense::click(),
                    );
                    let resp = resp.on_hover_cursor(egui::CursorIcon::PointingHand);
                    let active = resp.hovered() || resp.has_focus();
                    let fill = if active { hover_fill(p) } else { p.surface3 };
                    let stroke = if active {
                        Stroke::new(1.0, p.accent_bright)
                    } else {
                        Stroke::new(1.0, p.border)
                    };
                    ui.painter().rect(
                        rect,
                        CornerRadius::same(8),
                        fill,
                        stroke,
                        StrokeKind::Inside,
                    );
                    let cy = rect.center().y;
                    let icon_at = Pos2::new(rect.left() + 13.0, cy);
                    paint_file_icon(ui, FileIcon::for_name(&file.name), icon_at, 14.0);
                    paint_truncated_text(
                        ui.painter(),
                        rect.left() + 25.0,
                        cy,
                        (rect.width() - 33.0).max(1.0),
                        &file.name,
                        ui_font(Weight::Regular, 12.0),
                        p.foreground,
                    );
                    let tip = format!("{} · Click to view", file.display_path);
                    resp.widget_info(|| {
                        egui::WidgetInfo::labeled(egui::Role::Button, ui.is_enabled(), &tip)
                    });
                    if resp.clicked() {
                        *ctx.action.borrow_mut() =
                            Some(TimelineAction::OpenAttachedFile(file.path.clone()));
                    }
                    tooltip(resp, p, &tip, None);
                }
            });
        }
    });
    if let Some(g) = p.glass {
        crate::ui::glass::paint_glass_overlay_chrome(bubble.painter(), shown.response.rect, 14.0, g, 0.72);
    }

    let row_h = shown.response.rect.bottom() - top + 4.0 + FOOTER_HEIGHT;
    let (row, _) = ui.allocate_exact_size(Vec2::new(column, row_h), Sense::hover());
    if pointer_in(ui, row) {
        let footer = Rect::from_min_max(
            Pos2::new(row.left(), row.bottom() - FOOTER_HEIGHT),
            row.max,
        );
        let mut child = ui.new_child(
            egui::UiBuilder::new()
                .max_rect(footer)
                .layout(Layout::right_to_left(Align::Center)),
        );
        child.spacing_mut().item_spacing.x = 4.0;
        copy_button(&mut child, p, "Copy message", text);
        copy_message_link(&mut child, p, ctx.agent_id, row_id);
        if !text.is_empty() {
            quote_button(&mut child, ctx, text);
        }
        child.label(time_text(p, time));
    }
}

fn copy_message_link(ui: &mut Ui, p: &Palette, agent: &str, row: u64) {
    if IconButton::new(Icon::Link, "Copy message link").small().show(ui, p).clicked() {
        let link = crate::board::Reference::Conversation { agent: agent.to_owned(), row: Some(row) };
        crate::clipboard::write_clipboard_text(ui.ctx(), &link.markdown("Conversation message"));
    }
}

fn quote_button(ui: &mut Ui, ctx: &RowContext<'_>, source: &str) {
    if ctx.opts.quote_actions
        && IconButton::new(Icon::Quote, "Quote in the message box")
            .small()
            .show(ui, ctx.p)
            .clicked()
    {
        *ctx.action.borrow_mut() = Some(TimelineAction::Quote(source.to_owned()));
    }
}

pub(super) fn time_text(p: &Palette, time: &str) -> egui::RichText {
    egui::RichText::new(time)
        .font(ui_font(Weight::Regular, 12.0))
        .color(p.foreground_extra_muted)
}

pub(super) fn show_message_footer(
    ui: &mut Ui,
    ctx: &RowContext<'_>,
    row_id: u64,
    source: &str,
    time: &str,
    worked_secs: Option<i64>,
    latest: bool,
    metrics: &[AgentMetric],
) {
    let p = ctx.p;
    let size = Vec2::new(ui.available_width(), FOOTER_HEIGHT);
    let (row, _) = ui.allocate_exact_size(size, Sense::hover());
    // The button's padding hangs out so its icon starts at the text column.
    // It is laid out in a child that leaves the column's own bounds alone.
    let bounds = row.with_min_x(row.left() - 5.0);
    let mut child = ui.new_child(
        egui::UiBuilder::new()
            .max_rect(bounds)
            .layout(Layout::left_to_right(Align::Center)),
    );
    child.spacing_mut().item_spacing.x = 2.0;
    copy_button(&mut child, p, "Copy message", source);
    copy_message_link(&mut child, p, ctx.agent_id, row_id);
    let quote_row = AssistantQuote::row_id(ui, ctx.agent_id, row_id);
    if ctx.opts.quote_actions
        && let (_, Some(text)) = AssistantQuote::show_button(&mut child, p, quote_row, source)
    {
        *ctx.action.borrow_mut() = Some(TimelineAction::Quote(text));
    }
    let measured = ctx.opts.rich_turn_footer && !metrics.is_empty();
    if measured {
        show_metrics_button(&mut child, ctx, row_id, metrics, latest && !ctx.live);
    }
    child.add_space(4.0);

    let details = ctx.opts.rich_turn_footer && latest && !ctx.live
        && (!measured || metrics.iter().all(|m| m.label.eq_ignore_ascii_case("Model")));
    if !details && !ui.clip_rect().intersects(row.expand(160.0)) {
        return;
    }
    let mut parts = vec![(None, time.to_owned())];
    if let Some(secs) = worked_secs.filter(|secs| *secs > 0)
        && !(measured && metrics.iter().any(|metric| metric.label.eq_ignore_ascii_case("Elapsed")))
    {
        parts.push((None, format!("Worked for {}", format_duration_secs(secs))));
    }
    if measured {
        parts.extend(summary_metrics(ctx, metrics).filter(|(_, text)| !text.is_empty()));
    }
    if details && !measured && let Some(model) = &ctx.model {
        parts.push((ctx.provider.map(Icon::for_provider), model.clone()));
        parts.extend(ctx.thinking.clone().map(|thinking| (None, thinking)));
    }
    let tokens = ctx.usage.map_or(0, |u| u.input_tokens.unwrap_or(0).saturating_add(u.output_tokens.unwrap_or(0)));
    if details && tokens > 0 {
        parts.push((None, format!("{} tokens", format_tokens(tokens))));
    }
    if details && let Some(cost) = ctx.usage.and_then(|u| u.total_cost_usd).filter(|c| *c > 0.0) {
        parts.push((None, format!("{} reported", format_cost(cost))));
    }
    let color = p.foreground_extra_muted;
    // The icons of Windows 2000 have 16 pixels.
    let mark = if p.win2k { 16.0 } else { 12.0 };
    let mut x = child.cursor().left();
    let line = Rect::from_x_y_ranges(x..=row.right(), row.y_range());
    for (i, (icon, text)) in parts.into_iter().enumerate() {
        let font = ui_font(Weight::Regular, 12.0);
        let dot = if i > 0 { 12.0 } else { 0.0 };
        let galley = cached_no_wrap_galley(ui.painter(), &text, font, color);
        let icon_w = if icon.is_some() { mark + 6.0 } else { 0.0 };
        if x + dot + icon_w + galley.size().x > row.right() {
            break;
        }
        if i > 0 {
            ui.painter().circle_filled(Pos2::new(x + 1.0, row.center().y), 1.0, color);
            x += dot - 2.0;
        }
        if let Some(icon) = icon {
            paint_icon(ui, icon, Pos2::new(x + 1.0 + mark / 2.0, row.center().y), mark, color);
            x += icon_w;
        }
        let at = Pos2::new(x, row_galley_top(ui.painter(), row.center().y, &galley));
        x += galley.size().x + 9.0;
        ui.painter().galley(at, galley, color);
    }
    if details && let Some(usage) = ctx.usage {
        let tokens = [
            ("Input", usage.input_tokens),
            ("Cached", usage.cache_read_input_tokens),
            ("Output", usage.output_tokens),
        ];
        let tip: Vec<_> = tokens
            .into_iter()
            .filter_map(|(name, count)| Some(format!("{name} {}", format_tokens(count?))))
            .collect();
        if !tip.is_empty() {
            let id = ui.scope_id().with(("footer_usage", row.top() as i64));
            let resp = ui.interact(line.with_max_x(x), id, Sense::hover());
            tooltip(resp, p, &format!("Latest reported usage · {}", tip.join(", ")), None);
        }
    }
}

fn summary_metrics<'a>(
    ctx: &'a RowContext<'_>,
    metrics: &'a [AgentMetric],
) -> impl Iterator<Item = (Option<Icon>, String)> + 'a {
    ["Elapsed", "Tokens", "Speed", "Cache", "Cost", "Model"]
        .into_iter()
        .filter_map(|label| {
            let metric = metrics.iter().find(|m| m.label.eq_ignore_ascii_case(label))?;
            let value = metric_value(ctx.providers, ctx.provider, metric);
            Some((None, if label == "Cache" { format!("{value} cached") } else { value.into_owned() }))
        })
}

/// What a figure says. The daemon gives models by their id.
fn metric_value<'a>(
    providers: &'a [ProviderSnapshotEntry],
    provider: Option<&str>,
    metric: &'a AgentMetric,
) -> std::borrow::Cow<'a, str> {
    if metric.label.eq_ignore_ascii_case("Model") {
        model_name(providers, provider.unwrap_or_default(), &metric.value)
    } else {
        metric.value.as_str().into()
    }
}

pub(super) fn metric_summary(ctx: &RowContext<'_>, metrics: &[AgentMetric]) -> String {
    summary_metrics(ctx, metrics).map(|(_, value)| value).collect::<Vec<_>>().join(" · ")
}

pub(super) fn show_metrics_button(
    ui: &mut Ui,
    ctx: &RowContext<'_>,
    row_id: u64,
    metrics: &[AgentMetric],
    show_last_usage: bool,
) {
    let response = IconButton::new(Icon::Gauge, "Turn statistics").small().show(ui, ctx.p);
    egui::Popup::menu(&response).id(ui.make_persistent_id(("turn_metrics", row_id))).show(|ui| {
        ui.set_width(260.0);
        ui.spacing_mut().item_spacing.y = 0.0;
        menu_caption(ui, ctx.p, "Turn statistics");
        show_metric_table(ui, ctx, metrics);
        if show_last_usage && let Some(usage) = ctx.usage {
            let context = match (usage.context_window_used_tokens, usage.context_window_max_tokens) {
                (Some(used), Some(max)) => Some(format!("{} of {} tokens", format_tokens(used), format_tokens(max))),
                (Some(used), None) => Some(format!("{} tokens", format_tokens(used))),
                _ => None,
            };
            if let Some(context) = context {
                show_metric(ui, ctx.p, "Context window", &context, None);
            }
        }
        if !ctx.session_metrics.is_empty() {
            menu_separator(ui, ctx.p);
            menu_caption(ui, ctx.p, "Session totals");
            show_metric_table(ui, ctx, ctx.session_metrics);
        }
    });
}

fn show_metric_table(ui: &mut Ui, ctx: &RowContext<'_>, metrics: &[AgentMetric]) {
    for metric in metrics {
        let tone = match metric.tone.as_deref() {
            Some("ok") => Some(Tone::Success),
            Some("warning") => Some(Tone::Warning),
            Some("danger") => Some(Tone::Danger),
            _ => None,
        };
        let value = metric_value(ctx.providers, ctx.provider, metric);
        show_metric(ui, ctx.p, &metric.label, &value, tone);
    }
}

/// A figure with its name at the left and its value at the right.
fn show_metric(ui: &mut Ui, p: &Palette, name: &str, value: &str, tone: Option<Tone>) {
    let size = Vec2::new(ui.available_width(), ui_row(22.0));
    let (rect, _) = ui.allocate_exact_size(size, Sense::hover());
    let rect = rect.shrink2(Vec2::new(8.0, 0.0));
    let cy = rect.center().y;
    let font = ui_font(Weight::Regular, 12.5);
    let name_width =
        paint_truncated_text(ui.painter(), rect.left(), cy, rect.width() * 0.6, name, font, p.foreground_muted);
    let color = tone.map_or(p.foreground, |tone| p.status_text(tone.color(p), p.surface1));
    let room = rect.width() - name_width - 12.0;
    let value = truncated_galley(ui.painter(), value, ui_font(Weight::Medium, 12.5), color, room);
    let at = Pos2::new(rect.right() - value.size().x, row_galley_top(ui.painter(), cy, &value));
    ui.painter().galley(at, value, color);
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn figures_name_the_model_as_the_message_box_does() {
        let providers: Vec<ProviderSnapshotEntry> = serde_json::from_value(serde_json::json!([{
            "provider": "codex", "status": "ready",
            "models": [{ "provider": "codex", "id": "gpt-9-sol", "label": "GPT-9 Sol" }],
        }]))
        .expect("providers");
        let metric = |label: &str, value: &str| AgentMetric { label: label.into(), value: value.into(), tone: None };
        let told = |metric: &AgentMetric| metric_value(&providers, Some("codex"), metric).into_owned();
        assert_eq!(told(&metric("Model", "gpt-9-sol")), "GPT-9 Sol");
        assert_eq!(told(&metric("Model", "older-model")), "older-model");
        assert_eq!(told(&metric("Tokens", "gpt-9-sol")), "gpt-9-sol");
    }

    #[test]
    fn a_user_bubble_takes_its_share_of_the_column() {
        assert_eq!(user_bubble_width(1000.0, 60), 600.0);
        assert_eq!(user_bubble_width(2000.0, 60), 1200.0);
        assert_eq!(user_bubble_width(1000.0, 100), 1000.0);
        assert_eq!(user_bubble_width(400.0, 60), 320.0);
        assert_eq!(user_bubble_width(240.0, 60), 240.0);
    }

    #[test]
    fn extract_attached_files_finds_dropped_and_quoted_files_only() {
        let dir = std::env::temp_dir().join(format!(
            "tpui-attached-files-test-{}",
            std::process::id()
        ));
        let _ = std::fs::create_dir_all(dir.join("src"));
        let drop_file = dir.join("report.md");
        let rel_file = dir.join("src/main.rs");
        let img_file = dir.join("shot.png");
        std::fs::write(&drop_file, "# Report").unwrap();
        std::fs::write(&rel_file, "fn main() {}").unwrap();
        std::fs::write(&img_file, [0u8; 4]).unwrap();

        let text = format!(
            "Email user@example.com about @{} and \"src/main.rs\" and @{} and @/nonexistent/file.txt and @{}",
            drop_file.display(),
            drop_file.display(),
            img_file.display(),
        );
        let already_images = vec![UserImage::from_uploaded(crate::protocol::UploadedImage {
            id: "u1".into(),
            file_name: "shot.png".into(),
            mime_type: "image/png".into(),
            size: 4,
            path: img_file.to_string_lossy().into_owned(),
        })];

        let files = extract_attached_files(&text, dir.to_str(), &already_images);
        assert_eq!(files.len(), 2);
        assert_eq!(files[0].name, "report.md");
        assert_eq!(files[0].path, drop_file);
        assert_eq!(files[1].name, "main.rs");
        assert_eq!(files[1].path, rel_file);

        let _ = std::fs::remove_dir_all(&dir);
    }
}

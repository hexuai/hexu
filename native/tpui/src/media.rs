use crate::icons::Icon;
use egui::emath::GuiRounding;
use crate::markdown::{
    BlockKind, CachedMarkdown, InlineSpan, ListMarker, MdStyle, TableCell, code_area,
    highlighted_source,
};
use crate::session::{forget, recall, remember, remember_flag};
use crate::state::error_text;
use crate::theme::{Palette, ThemeKind, ui_font};
use crate::ui::widgets::{
    IconButton, MenuRow, context_menu, copy_button, copy_icon, mark_copied, menu_row, paint_icon, paint_spinner,
    paint_truncated_text, segmented_control, titled_block, tooltip, tooltip_text,
};
use egui::{
    Align2, Color32, CornerRadius, CursorIcon, Id, Key, Margin, Rect, Sense, Stroke, StrokeKind,
    Ui, Vec2, load::{ImagePoll, SizeHint, TexturePoll}, pos2, vec2,
};
use fastframe_fonts::Weight;
use std::borrow::Cow;
use std::collections::HashMap;
use std::hash::{Hash, Hasher};
use std::path::{Component, Path, PathBuf};
use std::sync::{Arc, Mutex, OnceLock};

const MAX_INLINE_IMAGE_HEIGHT: f32 = 420.0;
const MAX_CACHE_ENTRIES: usize = 256;

const LIGHTBOX_KEY: &str = "lightbox";

fn svg_has_text(bytes: &[u8]) -> bool {
    let Ok(s) = std::str::from_utf8(bytes) else {
        return false;
    };
    find_ascii_case_insensitive(s, "<text").is_some()
        || find_ascii_case_insensitive(s, "<tspan").is_some()
}

const MAX_SVG_CACHE_ENTRIES: usize = 256;
const MAX_SVG_CACHE_BYTES: usize = 64 * 1024 * 1024;

type CachedSvgImage = Result<Arc<egui::ColorImage>, String>;

fn svg_entry_bytes(entry: &CachedSvgImage) -> usize {
    match entry {
        Ok(img) => std::mem::size_of_val(img.pixels()),
        Err(err) => err.len(),
    }
}

#[derive(Default)]
struct SvgImageCache {
    entries: HashMap<String, Vec<(SizeHint, CachedSvgImage, u64)>>,
    pending: HashMap<(String, SizeHint), u64>,
    clock: u64,
    bytes: usize,
    count: usize,
}

impl SvgImageCache {
    fn get(&mut self, uri: &str, size_hint: SizeHint) -> Option<CachedSvgImage> {
        let variants = self.entries.get_mut(uri)?;
        let (_, result, last_used) = variants.iter_mut().find(|(h, _, _)| *h == size_hint)?;
        self.clock += 1;
        *last_used = self.clock;
        Some(result.clone())
    }

    fn insert(&mut self, uri: String, size_hint: SizeHint, result: CachedSvgImage) {
        self.clock += 1;
        let tick = self.clock;
        let new_bytes = svg_entry_bytes(&result);
        let variants = self.entries.entry(uri).or_default();
        if let Some((_, existing, last_used)) = variants.iter_mut().find(|(h, _, _)| *h == size_hint)
        {
            self.bytes = self.bytes.saturating_sub(svg_entry_bytes(existing)) + new_bytes;
            *existing = result;
            *last_used = tick;
        } else {
            variants.push((size_hint, result, tick));
            self.bytes += new_bytes;
            self.count += 1;
        }
        while self.count > MAX_SVG_CACHE_ENTRIES || self.bytes > MAX_SVG_CACHE_BYTES {
            let mut oldest: Option<(String, usize, u64)> = None;
            for (k, list) in &self.entries {
                for (idx, (_, _, used)) in list.iter().enumerate() {
                    if oldest.as_ref().is_none_or(|(_, _, min_used)| *used < *min_used) {
                        oldest = Some((k.clone(), idx, *used));
                    }
                }
            }
            let Some((evict_key, evict_idx, _)) = oldest else {
                break;
            };
            if let Some(list) = self.entries.get_mut(&evict_key) {
                let (_, removed, _) = list.swap_remove(evict_idx);
                self.bytes = self.bytes.saturating_sub(svg_entry_bytes(&removed));
                self.count = self.count.saturating_sub(1);
                if list.is_empty() {
                    self.entries.remove(&evict_key);
                }
            }
        }
    }

    fn forget(&mut self, uri: &str) {
        self.pending.retain(|(key, _), _| key != uri);
        if let Some(list) = self.entries.remove(uri) {
            for (_, entry, _) in list {
                self.bytes = self.bytes.saturating_sub(svg_entry_bytes(&entry));
                self.count = self.count.saturating_sub(1);
            }
        }
    }

    fn forget_all(&mut self) {
        self.entries.clear();
        self.pending.clear();
        self.bytes = 0;
        self.count = 0;
    }
}

struct SvgRasterJob {
    key: (String, SizeHint),
    ticket: u64,
    bytes: egui::load::Bytes,
    ctx: egui::Context,
}

struct LazySvgLoader {
    cache: Arc<Mutex<SvgImageCache>>,
    worker: OnceLock<Option<crossbeam_channel::Sender<SvgRasterJob>>>,
}

impl LazySvgLoader {
    const ID: &'static str = "tpui::media::LazySvgLoader";

    fn new() -> Self {
        Self {
            cache: Arc::default(),
            worker: OnceLock::new(),
        }
    }

    fn worker(&self) -> Option<&crossbeam_channel::Sender<SvgRasterJob>> {
        self.worker.get_or_init(|| {
            let (tx, rx) = crossbeam_channel::bounded::<SvgRasterJob>(16);
            let cache = Arc::clone(&self.cache);
            std::thread::Builder::new()
                .name("tpui-svg".into())
                .spawn(move || {
                    crate::perf::lower_worker_thread_priority();
                    while let Ok(job) = rx.recv() {
                        let result = raster_svg(&job.bytes, job.key.1);
                        let mut cache = cache.lock().unwrap_or_else(|e| e.into_inner());
                        if cache.pending.get(&job.key) == Some(&job.ticket) {
                            cache.pending.remove(&job.key);
                            cache.insert(job.key.0, job.key.1, result);
                        }
                        drop(cache);
                        job.ctx.request_repaint();
                    }
                })
                .ok()
                .map(|_| tx)
        }).as_ref()
    }
}

fn raster_svg(bytes: &[u8], size_hint: SizeHint) -> CachedSvgImage {
    let plain_opts = resvg::usvg::Options::default();
    let opts = if svg_has_text(bytes) {
        crate::mermaid::svg_options()
    } else {
        &plain_opts
    };
    egui_extras::image::load_svg_bytes_with_size(bytes, size_hint, opts).map(Arc::new)
}

impl egui::load::ImageLoader for LazySvgLoader {
    fn id(&self) -> &str {
        Self::ID
    }

    fn load(
        &self,
        ctx: &egui::Context,
        uri: &str,
        size_hint: SizeHint,
    ) -> egui::load::ImageLoadResult {
        let is_svg_uri = egui::load::has_extension(uri, "svg");
        if let Some(cached) = self
            .cache
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .get(uri, size_hint)
        {
            return match cached {
                Ok(image) => Ok(ImagePoll::Ready { image }),
                Err(err) => Err(egui::load::LoadError::Loading(err)),
            };
        }
        match ctx.try_load_bytes(uri) {
            Ok(egui::load::BytesPoll::Ready { bytes, mime, .. }) => {
                let is_svg_mime = mime.as_deref().is_some_and(|m| m.contains("svg"));
                if !is_svg_uri && !is_svg_mime {
                    return Err(egui::load::LoadError::NotSupported);
                }
                if matches!(size_hint, SizeHint::Size { maintain_aspect_ratio: true, .. })
                    && let Some(worker) = self.worker()
                {
                    let mut cache = self.cache.lock().unwrap_or_else(|e| e.into_inner());
                    if let Some(result) = cache.get(uri, size_hint) {
                        return match result {
                            Ok(image) => Ok(ImagePoll::Ready { image }),
                            Err(err) => Err(egui::load::LoadError::Loading(err)),
                        };
                    }
                    let key = (uri.to_owned(), size_hint);
                    if !cache.pending.contains_key(&key) {
                        cache.clock += 1;
                        let ticket = cache.clock;
                        let job = SvgRasterJob { key: key.clone(), ticket, bytes, ctx: ctx.clone() };
                        if worker.try_send(job).is_ok() {
                            cache.pending.insert(key, ticket);
                        }
                    }
                    return Ok(ImagePoll::Pending { size: None });
                }
                let result = raster_svg(&bytes, size_hint);
                self.cache
                    .lock()
                    .unwrap_or_else(|e| e.into_inner())
                    .insert(uri.to_owned(), size_hint, result.clone());
                match result {
                    Ok(image) => Ok(ImagePoll::Ready { image }),
                    Err(err) => Err(egui::load::LoadError::Loading(err)),
                }
            }
            Ok(egui::load::BytesPoll::Pending { size }) => {
                if !is_svg_uri {
                    return Err(egui::load::LoadError::NotSupported);
                }
                Ok(ImagePoll::Pending { size })
            }
            Err(err) => Err(err),
        }
    }

    fn forget(&self, uri: &str) {
        self.cache
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .forget(uri);
    }

    fn forget_all(&self) {
        self.cache
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .forget_all();
    }

    fn byte_size(&self) -> usize {
        self.cache.lock().unwrap_or_else(|e| e.into_inner()).bytes
    }

    fn has_pending(&self) -> bool {
        !self.cache.lock().unwrap_or_else(|e| e.into_inner()).pending.is_empty()
    }
}

/// Installs raster and lazy-font SVG image loaders without scanning system fonts on startup.
pub fn install_fast_image_loaders(ctx: &egui::Context) {
    egui_extras::install_image_loaders(ctx);
    if !ctx.is_loader_installed(LazySvgLoader::ID) {
        ctx.add_image_loader(Arc::new(LazySvgLoader::new()));
    }
}

#[derive(Clone, Default)]
struct LightboxState {
    uri: String,
    title: String,
    bytes: Option<Arc<[u8]>>,
}

#[derive(Clone)]
struct CachedSvg {
    uri: String,
    bytes: Arc<[u8]>,
}

fn lightbox_id() -> Id {
    Id::unique("paseo_image_lightbox")
}

fn hash_bytes(data: &[u8]) -> u64 {
    let mut h = std::collections::hash_map::DefaultHasher::new();
    data.hash(&mut h);
    h.finish()
}

fn svg_cache() -> &'static Mutex<HashMap<u64, CachedSvg>> {
    static CACHE: OnceLock<Mutex<HashMap<u64, CachedSvg>>> = OnceLock::new();
    CACHE.get_or_init(|| Mutex::new(HashMap::new()))
}

fn html_cache() -> &'static Mutex<HashMap<u64, Arc<Mutex<CachedMarkdown>>>> {
    static CACHE: OnceLock<Mutex<HashMap<u64, Arc<Mutex<CachedMarkdown>>>>> = OnceLock::new();
    CACHE.get_or_init(|| Mutex::new(HashMap::new()))
}

fn normalize_path(path: &Path) -> PathBuf {
    let mut out = PathBuf::new();
    for comp in path.components() {
        match comp {
            Component::CurDir => {}
            Component::ParentDir => {
                if !out.pop() {
                    out.push(comp);
                }
            }
            other => out.push(other),
        }
    }
    out
}

/// Resolves an image `src` into a URI suitable for `egui::Image`.
///
/// - Preserves `http://`, `https://`, `file://`, `bytes://`, and `data:` URIs.
/// - Converts absolute local paths (`/foo/bar.png`) to `file:///foo/bar.png`.
/// - Resolves relative paths against `cwd` into `file://<cwd>/<path>`.
pub fn resolve_image_uri(src: &str, cwd: Option<&str>) -> String {
    let trimmed = src.trim();
    if trimmed.is_empty() {
        return String::new();
    }

    let lower = trimmed.to_ascii_lowercase();
    if lower.starts_with("http://")
        || lower.starts_with("https://")
        || lower.starts_with("file://")
        || lower.starts_with("bytes://")
        || lower.starts_with("data:")
    {
        return trimmed.to_owned();
    }

    if let Some(rest) = trimmed.strip_prefix("~/")
        && let Ok(home) = std::env::var("HOME")
    {
        let joined = normalize_path(&Path::new(&home).join(rest));
        return format!("file://{}", joined.to_string_lossy());
    }

    let path = Path::new(trimmed);
    if path.is_absolute() {
        let norm = normalize_path(path);
        return format!("file://{}", norm.to_string_lossy());
    }

    if let Some(base) = cwd
        && !base.trim().is_empty()
    {
        let joined = normalize_path(&Path::new(base.trim()).join(path));
        return format!("file://{}", joined.to_string_lossy());
    }

    let norm = normalize_path(path);
    format!("file://{}", norm.to_string_lossy())
}

/// `size` scaled down to fit in `bounds`, never up.
fn fit_within(size: Vec2, bounds: Vec2) -> Vec2 {
    let scale = (bounds.x / size.x).min(bounds.y / size.y).min(1.0);
    (size * scale).round().max(Vec2::splat(1.0))
}

/// Shows an image at its own size or smaller, with `alt` as its caption unless that says no more
/// than "image". A click opens it in the lightbox.
pub fn show_inline_image(
    ui: &mut Ui,
    alt: &str,
    src: &str,
    cwd: Option<&str>,
    p: &Palette,
    max_width: f32,
) {
    let uri = resolve_image_uri(src, cwd);
    if uri.is_empty() {
        return;
    }
    let alt = if alt.trim().eq_ignore_ascii_case("image") { "" } else { alt };
    let name = match src.rsplit('/').next() {
        Some(name) if !src.starts_with("data:") => name,
        _ => "Image",
    };
    let title = if alt.is_empty() { name } else { alt };
    let bounds = vec2(max_width.max(64.0), MAX_INLINE_IMAGE_HEIGHT);
    show_image(ui, p, uri, None, title, bounds);
    if !alt.is_empty() {
        ui.add_space(6.0);
        let caption = egui::RichText::new(alt)
            .font(ui_font(Weight::Regular, 12.0))
            .color(p.foreground_muted);
        ui.add(egui::Label::new(caption).selectable(true));
    }
}

fn image_source(uri: String, bytes: Option<&Arc<[u8]>>) -> egui::Image<'static> {
    match bytes {
        Some(bytes) => egui::Image::from_bytes(
            Cow::Owned(uri),
            egui::load::Bytes::Shared(Arc::clone(bytes)),
        ),
        None => egui::Image::new(uri),
    }
}

/// Paints an image within `bounds`, or a placeholder while it loads or when it cannot.
fn show_image(
    ui: &mut Ui,
    p: &Palette,
    uri: String,
    bytes: Option<&Arc<[u8]>>,
    title: &str,
    bounds: Vec2,
) {
    let radius = CornerRadius::same(8);
    let image = image_source(uri.clone(), bytes)
        .fit_to_exact_size(bounds)
        .maintain_aspect_ratio(true)
        .corner_radius(radius);
    let texture = match image.load_for_size(ui.ctx(), bounds) {
        Ok(TexturePoll::Ready { texture }) => texture,
        Ok(TexturePoll::Pending { size }) => {
            let size = size.map_or(vec2(bounds.x.min(320.0), 160.0), |s| fit_within(s, bounds));
            let (rect, _) = ui.allocate_exact_size(size, Sense::hover());
            if !ui.is_rect_visible(rect) {
                return;
            }
            ui.painter().rect_filled(rect, radius, p.surface1);
            let time = ui.input(|i| i.time);
            paint_spinner(ui.painter(), rect.center(), 8.0, p.foreground_muted, time);
            ui.ctx().request_repaint();
            return;
        }
        Err(error) => {
            let (rect, resp) = ui.allocate_exact_size(vec2(bounds.x, 44.0), Sense::hover());
            if !ui.is_rect_visible(rect) {
                return;
            }
            ui.painter().rect(
                rect,
                radius,
                p.surface1,
                Stroke::new(1.0, p.border),
                StrokeKind::Inside,
            );
            let cy = rect.center().y;
            let icon_at = pos2(rect.left() + 20.0, cy);
            paint_icon(ui, Icon::ImageOff, icon_at, 16.0, p.foreground_muted);
            paint_truncated_text(
                ui.painter(),
                rect.left() + 36.0,
                cy,
                rect.width() - 48.0,
                &format!("Could not load {title}"),
                ui_font(Weight::Regular, 13.0),
                p.foreground_muted,
            );
            tooltip(resp, p, &error_text(&error), None);
            return;
        }
    };
    let size = fit_within(texture.size, bounds);
    let (rect, resp) = ui.allocate_exact_size(size, Sense::click());
    if !ui.is_rect_visible(rect) {
        return;
    }
    egui::widgets::paint_texture_at(
        ui.painter(),
        rect.round_to_pixels(ui.pixels_per_point()),
        image.image_options(),
        &texture,
    );
    ui.painter().rect_stroke(
        rect,
        radius,
        Stroke::new(1.0, p.border),
        StrokeKind::Inside,
    );
    image_menu(&resp, p, || copy_image(ui.ctx(), &uri, bytes));
    if resp.clicked() {
        let lightbox = LightboxState {
            uri,
            title: title.to_owned(),
            bytes: bytes.cloned(),
        };
        // An image that only the page has is not there to come back to.
        if lightbox.bytes.is_none() {
            remember(LIGHTBOX_KEY, (&lightbox.uri, &lightbox.title));
        }
        ui.data_mut(|d| d.insert_temp(lightbox_id(), lightbox));
    }
    let resp = resp.on_hover_cursor(CursorIcon::ZoomIn);
    // The image can be taller than the window, so the hint follows the pointer.
    resp.on_hover_ui_at_pointer(|ui| {
        tooltip_text(ui, p, "Open full size", None);
    });
}

/// The right-click menu of an image. `copy` returns whether the image is on the clipboard.
pub fn image_menu(resp: &egui::Response, p: &Palette, copy: impl FnOnce() -> bool) {
    context_menu(resp, |ui| {
        let row = MenuRow { icon: Some(Icon::Copy), label: "Copy image", ..Default::default() };
        if menu_row(ui, p, row).clicked() {
            let notice = if copy() { "Image copied" } else { "Could not copy the image" };
            ui.data_mut(|d| d.insert_temp(notice_id(), notice));
        }
    });
}

fn notice_id() -> Id {
    Id::unique("paseo_image_notice")
}

/// What an image menu has to say since the last call.
pub fn take_notice(ctx: &egui::Context) -> Option<&'static str> {
    ctx.data_mut(|d| d.remove_temp(notice_id()))
}

/// Whether the image lightbox covers the window.
pub fn is_lightbox_open(ctx: &egui::Context) -> bool {
    ctx.data(|d| d.get_temp::<LightboxState>(lightbox_id()).is_some())
        || recall::<(String, String)>(LIGHTBOX_KEY).is_some()
}

/// Draws the open lightbox, if any. A click outside its buttons, or Esc, closes it. `app` is the
/// palette of the app, which the menu uses.
pub fn show_lightbox_if_open(ctx: &egui::Context, app: &Palette) {
    const BAR_HEIGHT: f32 = 48.0;
    let id = lightbox_id();
    let restored = || {
        let (uri, title) = recall(LIGHTBOX_KEY)?;
        Some(LightboxState {
            uri,
            title,
            bytes: None,
        })
    };
    let lightbox = ctx.data(|d| d.get_temp::<LightboxState>(id));
    let Some(lightbox) = lightbox.or_else(restored) else {
        return;
    };
    // The backdrop is dark in every theme, so the controls are too.
    let p = Palette::for_theme(ThemeKind::PureBlack);
    // An open menu closes first.
    let menu_open = egui::Popup::is_any_open(ctx);
    let mut close = !menu_open && ctx.input_mut(|i| i.consume_key(egui::Modifiers::NONE, Key::Escape));
    let screen = ctx.viewport_rect();
    egui::Area::new(id)
        .order(egui::Order::Foreground)
        .fixed_pos(screen.min)
        .show(ctx, |ui| {
            let backdrop = ui.allocate_rect(screen, Sense::click());
            close |= backdrop.clicked() && !menu_open;
            let copy = || copy_image(ctx, &lightbox.uri, lightbox.bytes.as_ref());
            image_menu(&backdrop, app, copy);
            ui.painter()
                .rect_filled(screen, 0.0, Color32::from_black_alpha(240));

            let cy = screen.top() + BAR_HEIGHT * 0.5;
            let close_at = pos2(screen.right() - 26.0, cy);
            let copy_at = close_at - vec2(34.0, 0.0);
            close |= IconButton::new(Icon::X, "Close")
                .shortcut("Esc")
                .show_at(ui, &p, close_at, id.with("close"))
                .clicked();
            let copy_id = id.with("copy");
            let button = copy_icon(ui, copy_id, "Copy image");
            if button.show_at(ui, &p, copy_at, copy_id).clicked() && copy() {
                mark_copied(ui, copy_id);
            }
            paint_truncated_text(
                ui.painter(),
                screen.left() + 20.0,
                cy,
                copy_at.x - screen.left() - 60.0,
                &lightbox.title,
                ui_font(Weight::Medium, 13.0),
                p.foreground,
            );

            let area = Rect::from_min_max(
                screen.min + vec2(24.0, BAR_HEIGHT),
                screen.max - Vec2::splat(24.0),
            );
            let image = image_source(lightbox.uri.clone(), lightbox.bytes.as_ref());
            match image.load_for_size(ctx, area.size()) {
                Ok(TexturePoll::Ready { texture }) => {
                    // Vector images have no size of their own to respect.
                    let is_vector = lightbox.uri.to_ascii_lowercase().ends_with(".svg");
                    let scale = (area.size() / texture.size).min_elem();
                    let size = if is_vector {
                        (texture.size * scale).round()
                    } else {
                        fit_within(texture.size, area.size())
                    };
                    let at = (area.center() - size * 0.5).round();
                    image.paint_at(ui, Rect::from_min_size(at, size));
                }
                Ok(TexturePoll::Pending { .. }) => {
                    let time = ui.input(|i| i.time);
                    let center = area.center();
                    paint_spinner(ui.painter(), center, 10.0, p.foreground_muted, time);
                    ctx.request_repaint();
                }
                Err(_) => {
                    ui.painter().text(
                        area.center(),
                        Align2::CENTER_CENTER,
                        "Could not load the image",
                        ui_font(Weight::Regular, 13.0),
                        p.foreground_muted,
                    );
                }
            }
        });
    if close {
        ctx.data_mut(|d| d.remove_temp::<LightboxState>(id));
        forget(LIGHTBOX_KEY);
    }
}

/// Copies an image from any source the app can draw, vector images at twice their size. Returns
/// whether it is on the clipboard now.
pub fn copy_image(ctx: &egui::Context, uri: &str, bytes: Option<&Arc<[u8]>>) -> bool {
    let Some((width, height, rgba)) = image_pixels(ctx, uri, bytes) else {
        return false;
    };
    let copied = crate::clipboard::write_clipboard_rgba(width, height, rgba);
    if !copied {
        log::warn!("could not copy the image");
    }
    copied
}

/// The size of an image and its RGBA bytes. `None` when it cannot load or has not loaded yet.
fn image_pixels(
    ctx: &egui::Context,
    uri: &str,
    bytes: Option<&Arc<[u8]>>,
) -> Option<(usize, usize, Vec<u8>)> {
    if let Some(bytes) = bytes {
        ctx.include_bytes(uri.to_owned(), Arc::clone(bytes));
    }
    match ctx.try_load_image(uri, SizeHint::Scale(2.0.into())) {
        Ok(ImagePoll::Ready { image }) => {
            let rgba = image.pixels().iter().flat_map(|px| px.to_srgba_unmultiplied()).collect();
            let [width, height] = image.size();
            Some((width, height, rgba))
        }
        Ok(ImagePoll::Pending { .. }) => None,
        Err(error) => {
            log::warn!("could not read the image to copy: {error}");
            None
        }
    }
}

fn get_or_cache_svg(svg_source: &str) -> CachedSvg {
    let hash = hash_bytes(svg_source.as_bytes());
    let mut cache = svg_cache().lock().unwrap_or_else(|e| e.into_inner());
    if let Some(entry) = cache.get(&hash) {
        return entry.clone();
    }
    if cache.len() >= MAX_CACHE_ENTRIES {
        cache.clear();
    }

    // Ensure `xmlns="http://www.w3.org/2000/svg"` is present so resvg renders standalone snippets.
    let bytes: Arc<[u8]> = if let Some(svg_pos) = find_ascii_case_insensitive(svg_source, "<svg") {
        let tag_end = svg_source[svg_pos..]
            .find('>')
            .map_or(svg_source.len(), |off| svg_pos + off);
        let open_tag = &svg_source[svg_pos..tag_end];
        if find_ascii_case_insensitive(open_tag, "xmlns=").is_some() {
            Arc::from(svg_source.as_bytes())
        } else {
            let mut fixed = String::with_capacity(svg_source.len() + 36);
            fixed.push_str(&svg_source[..svg_pos + 4]);
            fixed.push_str(r#" xmlns="http://www.w3.org/2000/svg""#);
            fixed.push_str(&svg_source[svg_pos + 4..]);
            Arc::from(fixed.into_bytes())
        }
    } else {
        Arc::from(svg_source.as_bytes())
    };

    let entry = CachedSvg {
        uri: format!("bytes://paseo-inline-svg-{hash:016x}.svg"),
        bytes,
    };
    cache.insert(hash, entry.clone());
    entry
}

/// Draws the Preview and Source choices and returns whether the preview is showing.
fn preview_toggle(ui: &mut Ui, p: &Palette, mode_id: Id) {
    let preview = shows_preview(mode_id);
    let choices = [(true, "Preview"), (false, "Source")];
    if let Some(picked) = segmented_control(ui, p, &choices, preview) {
        remember_flag(&source_key(mode_id), !picked);
    }
}

fn shows_preview(mode_id: Id) -> bool {
    !recall(&source_key(mode_id)).unwrap_or(false)
}

fn source_key(mode_id: Id) -> String {
    format!("source/{:016x}", mode_id.value())
}

/// SVG markup, drawn or as source.
pub fn show_inline_svg(
    ui: &mut Ui,
    id_salt: impl Hash + std::fmt::Debug,
    source: &str,
    p: &Palette,
    code_font_size: f32,
) {
    let mode_id = ui.make_persistent_id(("paseo_svg_preview_mode", &id_salt));
    titled_block(
        ui,
        p,
        "svg",
        |ui| {
            copy_button(ui, p, "Copy source", source);
            preview_toggle(ui, p, mode_id);
        },
        |ui| {
            if shows_preview(mode_id) {
                egui::Frame::new()
                    .inner_margin(Margin::same(12))
                    .show(ui, |ui| {
                        let svg = get_or_cache_svg(source);
                        let bounds = vec2(ui.available_width(), MAX_INLINE_IMAGE_HEIGHT);
                        show_image(ui, p, svg.uri, Some(&svg.bytes), "SVG", bounds);
                    });
            } else {
                let job = highlighted_source(ui, p, source, "svg", code_font_size);
                code_area(ui, ("svg_source", &id_salt), job);
            }
        },
    );
}

/// An HTML document, as formatted text or as source.
pub fn show_html_viewer(
    ui: &mut Ui,
    id_salt: impl Hash + std::fmt::Debug,
    source: &str,
    file_path: Option<&str>,
    p: &Palette,
    code_font_size: f32,
) {
    let mode_id = ui.make_persistent_id(("paseo_html_preview_mode", &id_salt));
    titled_block(
        ui,
        p,
        "html",
        |ui| {
            copy_button(ui, p, "Copy source", source);
            let open_embedded = IconButton::new(Icon::Globe, "Open in Paseo Browser").small();
            if open_embedded.show(ui, p).clicked()
                && let Some(target) = prepare_html_preview_file(source, file_path)
            {
                crate::browser::request_open_in_paseo_browser(
                    ui.ctx(),
                    crate::browser::path_to_file_url(&target),
                );
            }
            let open = IconButton::new(Icon::ExternalLink, "Open in browser").small();
            if open.show(ui, p).clicked() {
                open_html_in_browser(source, file_path);
            }
            preview_toggle(ui, p, mode_id);
        },
        |ui| {
            if shows_preview(mode_id) {
                let document = get_or_parse_html(source);
                let mut document = document.lock().unwrap_or_else(|e| e.into_inner());
                let base = file_path
                    .and_then(|path| Path::new(path).parent())
                    .and_then(Path::to_str);
                let style = MdStyle {
                    font_size: 14.0,
                    code_font_size,
                    muted: false,
                };
                egui::Frame::new()
                    .inner_margin(Margin::symmetric(16, 14))
                    .show(ui, |ui| {
                        ui.set_width(ui.available_width());
                        document.render(ui, p, style, base);
                    });
            } else {
                let job = highlighted_source(ui, p, source, "html", code_font_size);
                code_area(ui, ("html_source", &id_salt), job);
            }
        },
    );
}

fn prepare_html_preview_file(html_source: &str, file_path: Option<&str>) -> Option<PathBuf> {
    if let Some(fp) = file_path
        && Path::new(fp).exists()
    {
        return Some(PathBuf::from(fp));
    }
    let hash = hash_bytes(html_source.as_bytes());
    let tmp = std::env::temp_dir().join(format!("paseo-html-preview-{hash:016x}.html"));
    if let Err(err) = std::fs::write(&tmp, html_source) {
        log::warn!("failed to write temporary HTML preview: {err}");
        return None;
    }
    Some(tmp)
}

fn open_html_in_browser(html_source: &str, file_path: Option<&str>) {
    let Some(target) = prepare_html_preview_file(html_source, file_path) else {
        return;
    };
    if let Err(err) = crate::browser::open_external_file(&target) {
        log::warn!("failed to open HTML in browser: {err}");
    }
}

// ---------------------------------------------------------------------------
// Fast native HTML-to-egui parser and renderer (cached by content hash)
// ---------------------------------------------------------------------------

#[derive(Clone, Debug)]
struct HtmlSpan {
    text: String,
    bold: bool,
    italic: bool,
    code: bool,
    href: Option<String>,
}

impl HtmlSpan {
    fn into_inline(self) -> InlineSpan {
        match (self.href, self.code, self.bold, self.italic) {
            (Some(url), ..) => InlineSpan::Link {
                label: self.text,
                url,
            },
            (None, true, ..) => InlineSpan::Code(self.text),
            (None, false, true, true) => InlineSpan::BoldItalic(self.text),
            (None, false, true, false) => InlineSpan::Bold(self.text),
            (None, false, false, true) => InlineSpan::Italic(self.text),
            (None, false, false, false) => InlineSpan::Text(self.text),
        }
    }
}

fn into_inline(spans: Vec<HtmlSpan>) -> Vec<InlineSpan> {
    spans.into_iter().map(HtmlSpan::into_inline).collect()
}

#[derive(Clone, Debug)]
struct HtmlTableCell {
    header: bool,
    spans: Vec<HtmlSpan>,
}

#[derive(Clone, Debug)]
enum HtmlBlock {
    Heading {
        level: u8,
        spans: Vec<HtmlSpan>,
    },
    Paragraph(Vec<HtmlSpan>),
    CodeBlock(String),
    ListItem {
        ordered_index: Option<usize>,
        spans: Vec<HtmlSpan>,
    },
    Blockquote(Vec<HtmlSpan>),
    Rule,
    Image {
        alt: String,
        src: String,
    },
    Table(Vec<Vec<HtmlTableCell>>),
}

/// The document as markdown blocks, so both kinds of text share one renderer.
fn html_to_markdown(source: &str) -> CachedMarkdown {
    let mut out = CachedMarkdown::default();
    let mut in_list = false;
    for block in parse_html(source) {
        let quoted = matches!(block, HtmlBlock::Blockquote(_));
        let opens_list = !std::mem::replace(
            &mut in_list,
            matches!(block, HtmlBlock::ListItem { .. }),
        );
        let kind = match block {
            HtmlBlock::Heading { level, spans } => BlockKind::Heading {
                level,
                spans: into_inline(spans),
            },
            HtmlBlock::Paragraph(spans) | HtmlBlock::Blockquote(spans) => BlockKind::Paragraph {
                spans: into_inline(spans),
            },
            HtmlBlock::CodeBlock(code) => BlockKind::CodeBlock {
                lang: String::new(),
                code,
            },
            HtmlBlock::ListItem {
                ordered_index,
                spans,
            } => BlockKind::ListItem {
                depth: 1,
                opens_list: opens_list || ordered_index == Some(1),
                marker: ordered_index.map_or(ListMarker::Bullet, |n| ListMarker::Number(n as u64)),
                spans: into_inline(spans),
            },
            HtmlBlock::Rule => BlockKind::Rule,
            HtmlBlock::Image { alt, src } => BlockKind::Image { alt, src },
            HtmlBlock::Table(rows) => BlockKind::Table {
                has_header: rows
                    .first()
                    .is_some_and(|row| row.iter().any(|cell| cell.header)),
                alignments: Vec::new(),
                rows: rows
                    .into_iter()
                    .map(|row| {
                        row.into_iter()
                            .map(|cell| TableCell::new(into_inline(cell.spans)))
                            .collect()
                    })
                    .collect(),
            },
        };
        out.push_block(kind, quoted);
    }
    out
}

fn get_or_parse_html(html_source: &str) -> Arc<Mutex<CachedMarkdown>> {
    let hash = hash_bytes(html_source.as_bytes());
    let mut cache = html_cache().lock().unwrap_or_else(|e| e.into_inner());
    if let Some(doc) = cache.get(&hash) {
        return Arc::clone(doc);
    }
    if cache.len() >= MAX_CACHE_ENTRIES {
        cache.clear();
    }
    let doc = Arc::new(Mutex::new(html_to_markdown(html_source)));
    cache.insert(hash, Arc::clone(&doc));
    doc
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum BlockCtx {
    Paragraph,
    Heading(u8),
    ListItem(Option<usize>),
    Blockquote,
}

fn parse_html(input: &str) -> Vec<HtmlBlock> {
    let mut blocks = Vec::new();
    let mut cur_spans: Vec<HtmlSpan> = Vec::new();
    let mut cur_ctx = BlockCtx::Paragraph;

    let mut bold_depth: u32 = 0;
    let mut italic_depth: u32 = 0;
    let mut code_depth: u32 = 0;
    let mut link_stack: Vec<String> = Vec::new();
    let mut list_stack: Vec<Option<usize>> = Vec::new(); // None = ul, Some(next_idx) = ol

    let mut in_pre = false;
    let mut pre_buf = String::new();

    let mut in_table = false;
    let mut table_rows: Vec<Vec<HtmlTableCell>> = Vec::new();
    let mut cur_row: Vec<HtmlTableCell> = Vec::new();
    let mut cur_cell: Option<(bool, Vec<HtmlSpan>)> = None;

    let flush_block = |blocks: &mut Vec<HtmlBlock>, cur_spans: &mut Vec<HtmlSpan>, ctx: BlockCtx| {
        trim_edge_whitespace(cur_spans);
        if cur_spans.is_empty() {
            return;
        }
        let spans = std::mem::take(cur_spans);
        match ctx {
            BlockCtx::Paragraph => blocks.push(HtmlBlock::Paragraph(spans)),
            BlockCtx::Heading(level) => blocks.push(HtmlBlock::Heading { level, spans }),
            BlockCtx::ListItem(ordered_index) => {
                blocks.push(HtmlBlock::ListItem {
                    ordered_index,
                    spans,
                });
            }
            BlockCtx::Blockquote => blocks.push(HtmlBlock::Blockquote(spans)),
        }
    };

    let bytes = input.as_bytes();
    let mut i = 0;

    while i < bytes.len() {
        if bytes[i] == b'<' {
            // HTML comment <!-- ... -->
            if input[i..].starts_with("<!--") {
                if let Some(end) = input[i + 4..].find("-->") {
                    i = i + 4 + end + 3;
                    continue;
                }
                break;
            }
            // DOCTYPE or processing instruction
            if input[i..].starts_with("<!") || input[i..].starts_with("<?") {
                if let Some(end) = input[i..].find('>') {
                    i += end + 1;
                    continue;
                }
                break;
            }

            let Some(tag_end_rel) = find_tag_end(&input[i..]) else {
                break;
            };
            let raw_tag = &input[i + 1..i + tag_end_rel];
            i += tag_end_rel + 1;

            let trimmed_tag = raw_tag.trim();
            if trimmed_tag.is_empty() {
                continue;
            }
            let is_closing = trimmed_tag.starts_with('/');
            let tag_body = trimmed_tag
                .strip_prefix('/')
                .unwrap_or(trimmed_tag)
                .trim_end_matches('/')
                .trim();

            let (name_raw, attrs) = split_tag_name_and_attrs(tag_body);
            let name = name_raw.to_ascii_lowercase();

            // Skip entire <script>, <style>, <head> blocks
            if !is_closing && matches!(name.as_str(), "script" | "style" | "head") {
                let close_pat = format!("</{name}");
                if let Some(close_pos) = find_ascii_case_insensitive(&input[i..], &close_pat) {
                    let after_close = i + close_pos;
                    if let Some(gt) = input[after_close..].find('>') {
                        i = after_close + gt + 1;
                        continue;
                    }
                }
                break;
            }

            if in_pre {
                if is_closing && name == "pre" {
                    in_pre = false;
                    let text = decode_html_entities(pre_buf.trim_matches('\n'));
                    if !text.is_empty() {
                        blocks.push(HtmlBlock::CodeBlock(text));
                    }
                    pre_buf.clear();
                } else if !is_closing && name == "br" {
                    pre_buf.push('\n');
                }
                continue;
            }

            match name.as_str() {
                "h1" | "h2" | "h3" | "h4" | "h5" | "h6" => {
                    let level = name.as_bytes()[1] - b'0';
                    flush_block(&mut blocks, &mut cur_spans, cur_ctx);
                    cur_ctx = if is_closing {
                        BlockCtx::Paragraph
                    } else {
                        BlockCtx::Heading(level)
                    };
                }
                "p" | "div" | "section" | "article" | "main" | "header" | "footer" => {
                    if !in_table {
                        flush_block(&mut blocks, &mut cur_spans, cur_ctx);
                        cur_ctx = BlockCtx::Paragraph;
                    }
                }
                "blockquote" => {
                    flush_block(&mut blocks, &mut cur_spans, cur_ctx);
                    cur_ctx = if is_closing {
                        BlockCtx::Paragraph
                    } else {
                        BlockCtx::Blockquote
                    };
                }
                "ul" => {
                    flush_block(&mut blocks, &mut cur_spans, cur_ctx);
                    cur_ctx = BlockCtx::Paragraph;
                    if is_closing {
                        list_stack.pop();
                    } else {
                        list_stack.push(None);
                    }
                }
                "ol" => {
                    flush_block(&mut blocks, &mut cur_spans, cur_ctx);
                    cur_ctx = BlockCtx::Paragraph;
                    if is_closing {
                        list_stack.pop();
                    } else {
                        list_stack.push(Some(1));
                    }
                }
                "li" => {
                    flush_block(&mut blocks, &mut cur_spans, cur_ctx);
                    if is_closing {
                        cur_ctx = BlockCtx::Paragraph;
                    } else {
                        let ordered_idx = match list_stack.last_mut() {
                            Some(Some(n)) => {
                                let cur = *n;
                                *n += 1;
                                Some(cur)
                            }
                            _ => None,
                        };
                        cur_ctx = BlockCtx::ListItem(ordered_idx);
                    }
                }
                "pre" => {
                    if !is_closing {
                        flush_block(&mut blocks, &mut cur_spans, cur_ctx);
                        cur_ctx = BlockCtx::Paragraph;
                        in_pre = true;
                        pre_buf.clear();
                    }
                }
                "hr" => {
                    if !is_closing {
                        flush_block(&mut blocks, &mut cur_spans, cur_ctx);
                        cur_ctx = BlockCtx::Paragraph;
                        blocks.push(HtmlBlock::Rule);
                    }
                }
                "br" => {
                    if !is_closing {
                        let target = cur_cell
                            .as_mut()
                            .map(|(_, s)| s)
                            .unwrap_or(&mut cur_spans);
                        push_span(
                            target,
                            "\n",
                            bold_depth > 0,
                            italic_depth > 0,
                            code_depth > 0,
                            link_stack.last().cloned(),
                        );
                    }
                }
                "img" => {
                    if !is_closing
                        && let Some(src) = parse_attr(attrs, "src")
                        && !src.trim().is_empty()
                    {
                        flush_block(&mut blocks, &mut cur_spans, cur_ctx);
                        cur_ctx = BlockCtx::Paragraph;
                        let alt = parse_attr(attrs, "alt").unwrap_or_default();
                        blocks.push(HtmlBlock::Image {
                            alt: decode_html_entities(&alt),
                            src: decode_html_entities(&src),
                        });
                    }
                }
                "b" | "strong" => {
                    if is_closing {
                        bold_depth = bold_depth.saturating_sub(1);
                    } else {
                        bold_depth += 1;
                    }
                }
                "i" | "em" => {
                    if is_closing {
                        italic_depth = italic_depth.saturating_sub(1);
                    } else {
                        italic_depth += 1;
                    }
                }
                "code" => {
                    if is_closing {
                        code_depth = code_depth.saturating_sub(1);
                    } else {
                        code_depth += 1;
                    }
                }
                "a" => {
                    if is_closing {
                        link_stack.pop();
                    } else {
                        let href = parse_attr(attrs, "href")
                            .map(|h| decode_html_entities(&h))
                            .unwrap_or_default();
                        link_stack.push(href);
                    }
                }
                "table" => {
                    if is_closing {
                        if let Some((hdr, mut spans)) = cur_cell.take() {
                            trim_edge_whitespace(&mut spans);
                            cur_row.push(HtmlTableCell { header: hdr, spans });
                        }
                        if !cur_row.is_empty() {
                            table_rows.push(std::mem::take(&mut cur_row));
                        }
                        if !table_rows.is_empty() {
                            blocks.push(HtmlBlock::Table(std::mem::take(&mut table_rows)));
                        }
                        in_table = false;
                    } else {
                        flush_block(&mut blocks, &mut cur_spans, cur_ctx);
                        cur_ctx = BlockCtx::Paragraph;
                        in_table = true;
                        table_rows.clear();
                        cur_row.clear();
                        cur_cell = None;
                    }
                }
                "tr" if in_table => {
                    if let Some((hdr, mut spans)) = cur_cell.take() {
                        trim_edge_whitespace(&mut spans);
                        cur_row.push(HtmlTableCell { header: hdr, spans });
                    }
                    if !cur_row.is_empty() {
                        table_rows.push(std::mem::take(&mut cur_row));
                    }
                }
                "th" | "td" if in_table => {
                    if is_closing {
                        if let Some((hdr, mut spans)) = cur_cell.take() {
                            trim_edge_whitespace(&mut spans);
                            cur_row.push(HtmlTableCell { header: hdr, spans });
                        }
                    } else {
                        if let Some((hdr, mut spans)) = cur_cell.take() {
                            trim_edge_whitespace(&mut spans);
                            cur_row.push(HtmlTableCell { header: hdr, spans });
                        }
                        cur_cell = Some((name == "th", Vec::new()));
                    }
                }
                _ => {}
            }
        } else {
            let next_tag = input[i..].find('<').map_or(bytes.len(), |off| i + off);
            let raw_text = &input[i..next_tag];
            i = next_tag;

            if in_pre {
                pre_buf.push_str(raw_text);
                continue;
            }

            let decoded = decode_html_entities(raw_text);
            let collapsed = collapse_whitespace(&decoded);
            if collapsed.is_empty() {
                continue;
            }
            let target = if let Some((_, cell_spans)) = cur_cell.as_mut() {
                cell_spans
            } else if in_table {
                // Ignore stray whitespace between table tags.
                continue;
            } else {
                &mut cur_spans
            };
            push_span(
                target,
                &collapsed,
                bold_depth > 0,
                italic_depth > 0,
                code_depth > 0,
                link_stack.last().filter(|h| !h.is_empty()).cloned(),
            );
        }
    }

    if in_pre && !pre_buf.is_empty() {
        let text = decode_html_entities(pre_buf.trim_matches('\n'));
        if !text.is_empty() {
            blocks.push(HtmlBlock::CodeBlock(text));
        }
    }
    if in_table {
        if let Some((hdr, mut spans)) = cur_cell.take() {
            trim_edge_whitespace(&mut spans);
            cur_row.push(HtmlTableCell { header: hdr, spans });
        }
        if !cur_row.is_empty() {
            table_rows.push(cur_row);
        }
        if !table_rows.is_empty() {
            blocks.push(HtmlBlock::Table(table_rows));
        }
    }
    flush_block(&mut blocks, &mut cur_spans, cur_ctx);

    blocks
}

fn push_span(
    spans: &mut Vec<HtmlSpan>,
    text: &str,
    bold: bool,
    italic: bool,
    code: bool,
    href: Option<String>,
) {
    if text.is_empty() {
        return;
    }
    if let Some(last) = spans.last_mut()
        && last.bold == bold
        && last.italic == italic
        && last.code == code
        && last.href == href
    {
        if last.text.ends_with(' ') && text.starts_with(' ') {
            last.text.push_str(&text[1..]);
        } else {
            last.text.push_str(text);
        }
        return;
    }
    spans.push(HtmlSpan {
        text: text.to_owned(),
        bold,
        italic,
        code,
        href,
    });
}

fn trim_edge_whitespace(spans: &mut Vec<HtmlSpan>) {
    while let Some(first) = spans.first_mut() {
        let trimmed = first.text.trim_start_matches([' ', '\t']);
        if trimmed.is_empty() {
            spans.remove(0);
        } else {
            if trimmed.len() != first.text.len() {
                first.text = trimmed.to_owned();
            }
            break;
        }
    }
    while let Some(last) = spans.last_mut() {
        let trimmed = last.text.trim_end_matches([' ', '\t']);
        if trimmed.is_empty() {
            spans.pop();
        } else {
            if trimmed.len() != last.text.len() {
                last.text = trimmed.to_owned();
            }
            break;
        }
    }
}

fn collapse_whitespace(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    let mut prev_ws = false;
    for ch in s.chars() {
        if ch.is_whitespace() {
            if !prev_ws {
                out.push(' ');
                prev_ws = true;
            }
        } else {
            out.push(ch);
            prev_ws = false;
        }
    }
    out
}

fn find_tag_end(s: &str) -> Option<usize> {
    let mut quote: Option<u8> = None;
    for (idx, b) in s.bytes().enumerate() {
        match quote {
            Some(q) => {
                if b == q {
                    quote = None;
                }
            }
            None => {
                if b == b'"' || b == b'\'' {
                    quote = Some(b);
                } else if b == b'>' {
                    return Some(idx);
                }
            }
        }
    }
    None
}

fn split_tag_name_and_attrs(tag_body: &str) -> (&str, &str) {
    match tag_body.find(|c: char| c.is_ascii_whitespace()) {
        Some(pos) => (&tag_body[..pos], tag_body[pos..].trim()),
        None => (tag_body, ""),
    }
}

fn parse_attr(attrs: &str, name: &str) -> Option<String> {
    let bytes = attrs.as_bytes();
    let mut i = 0;
    while i < bytes.len() {
        while i < bytes.len() && bytes[i].is_ascii_whitespace() {
            i += 1;
        }
        let key_start = i;
        while i < bytes.len() && !bytes[i].is_ascii_whitespace() && bytes[i] != b'=' {
            i += 1;
        }
        let key = &attrs[key_start..i];
        while i < bytes.len() && bytes[i].is_ascii_whitespace() {
            i += 1;
        }
        let mut val = "";
        if i < bytes.len() && bytes[i] == b'=' {
            i += 1;
            while i < bytes.len() && bytes[i].is_ascii_whitespace() {
                i += 1;
            }
            if i < bytes.len() && (bytes[i] == b'"' || bytes[i] == b'\'') {
                let q = bytes[i];
                i += 1;
                let v_start = i;
                while i < bytes.len() && bytes[i] != q {
                    i += 1;
                }
                val = &attrs[v_start..i];
                if i < bytes.len() {
                    i += 1;
                }
            } else {
                let v_start = i;
                while i < bytes.len() && !bytes[i].is_ascii_whitespace() {
                    i += 1;
                }
                val = &attrs[v_start..i];
            }
        }
        if key.eq_ignore_ascii_case(name) {
            return Some(val.to_owned());
        }
    }
    None
}

fn find_ascii_case_insensitive(haystack: &str, needle: &str) -> Option<usize> {
    if needle.is_empty() {
        return Some(0);
    }
    let h = haystack.as_bytes();
    let n = needle.as_bytes();
    if n.len() > h.len() {
        return None;
    }
    h.windows(n.len())
        .position(|w| w.eq_ignore_ascii_case(n))
}

fn decode_html_entities(s: &str) -> String {
    if !s.contains('&') {
        return s.to_owned();
    }
    let mut out = String::with_capacity(s.len());
    let mut rest = s;
    while let Some(amp) = rest.find('&') {
        out.push_str(&rest[..amp]);
        let after = &rest[amp + 1..];
        if let Some(semi) = after.find(';')
            && semi <= 12
        {
            let entity = &after[..semi];
            let decoded = match entity {
                "amp" => Some("&".to_owned()),
                "lt" => Some("<".to_owned()),
                "gt" => Some(">".to_owned()),
                "quot" => Some("\"".to_owned()),
                "apos" | "#39" | "#x27" => Some("'".to_owned()),
                "nbsp" => Some(" ".to_owned()),
                "mdash" => Some("—".to_owned()),
                "ndash" => Some("–".to_owned()),
                "hellip" => Some("…".to_owned()),
                "copy" => Some("©".to_owned()),
                _ if entity.starts_with("#x") || entity.starts_with("#X") => {
                    u32::from_str_radix(&entity[2..], 16)
                        .ok()
                        .and_then(char::from_u32)
                        .map(|c| c.to_string())
                }
                _ if entity.starts_with('#') => entity[1..]
                    .parse::<u32>()
                    .ok()
                    .and_then(char::from_u32)
                    .map(|c| c.to_string()),
                _ => None,
            };
            if let Some(rep) = decoded {
                out.push_str(&rep);
                rest = &after[semi + 1..];
                continue;
            }
        }
        out.push('&');
        rest = after;
    }
    out.push_str(rest);
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn lazy_svg_loader_detects_text_and_renders_both_kinds() {
        assert!(svg_has_text(br#"<svg><text x="0" y="10">hi</text></svg>"#));
        assert!(svg_has_text(br#"<svg><TEXT x="0" y="10">HI</TEXT></svg>"#));
        assert!(!svg_has_text(br#"<svg><path d="M0 0 L10 10"/></svg>"#));

        let ctx = egui::Context::default();
        install_fast_image_loaders(&ctx);
        assert!(ctx.is_loader_installed(LazySvgLoader::ID));

        let plain_svg: Arc<[u8]> =
            br##"<svg xmlns="http://www.w3.org/2000/svg" width="4" height="4"><rect width="4" height="4" fill="#112233"/></svg>"##
                .as_slice()
                .into();
        let (w, h, rgba) =
            image_pixels(&ctx, "bytes://lazy-plain.svg", Some(&plain_svg)).expect("plain svg loads");
        assert_eq!((w, h), (8, 8));
        assert_eq!(rgba[..4], [0x11, 0x22, 0x33, 0xff]);
    }

    #[test]
    fn fitted_svg_loads_in_background_with_original_layout_size() {
        let ctx = egui::Context::default();
        install_fast_image_loaders(&ctx);
        let uri = "bytes://fitted.svg";
        ctx.include_bytes(
            uri,
            br#"<svg xmlns="http://www.w3.org/2000/svg" width="12" height="6"/>"#.as_slice(),
        );
        let hint = SizeHint::Size {
            width: 40,
            height: 40,
            maintain_aspect_ratio: true,
        };
        assert!(matches!(ctx.try_load_image(uri, hint), Ok(ImagePoll::Pending { .. })));
        let image = (0..200).find_map(|_| match ctx.try_load_image(uri, hint).unwrap() {
            ImagePoll::Ready { image } => Some(image),
            ImagePoll::Pending { .. } => {
                std::thread::sleep(std::time::Duration::from_millis(10));
                None
            }
        }).expect("background raster completes");
        assert_eq!(image.size(), [40, 20]);
        assert_eq!(image.source_size(), vec2(12.0, 6.0));
    }

    #[test]
    fn pictures_and_drawings_both_give_pixels_to_copy() {
        let ctx = egui::Context::default();
        egui_extras::install_image_loaders(&ctx);
        let mut png = Vec::new();
        image::RgbaImage::from_pixel(3, 2, image::Rgba([10, 20, 30, 255]))
            .write_to(&mut std::io::Cursor::new(&mut png), image::ImageFormat::Png)
            .unwrap();
        let svg = r##"<svg xmlns="http://www.w3.org/2000/svg" width="3" height="2"><rect width="3" height="2" fill="#0a141e"/></svg>"##;
        for (uri, bytes, expected) in [("bytes://a.png", png, (3, 2)), ("bytes://b.svg", svg.into(), (6, 4))] {
            let bytes: Arc<[u8]> = bytes.into();
            let load = || image_pixels(&ctx, uri, Some(&bytes));
            // Bitmaps decode on another thread.
            let pixels = (0..200).find_map(|_| {
                load().or_else(|| {
                    std::thread::sleep(std::time::Duration::from_millis(10));
                    None
                })
            });
            let (width, height, rgba) = pixels.expect("the image loads");
            assert_eq!((width, height), expected, "{uri}");
            assert_eq!(rgba.len(), width * height * 4);
            assert_eq!(rgba[..4], [10, 20, 30, 255], "{uri}");
        }
    }

    #[test]
    fn resolve_image_uri_handles_schemes_and_paths() {
        assert_eq!(
            resolve_image_uri("https://example.com/a.png", Some("/repo")),
            "https://example.com/a.png"
        );
        assert_eq!(
            resolve_image_uri("http://localhost:8080/x.jpg", None),
            "http://localhost:8080/x.jpg"
        );
        assert_eq!(
            resolve_image_uri("file:///tmp/a.png", Some("/repo")),
            "file:///tmp/a.png"
        );
        assert_eq!(
            resolve_image_uri("bytes://img-1.svg", None),
            "bytes://img-1.svg"
        );
        assert_eq!(
            resolve_image_uri("data:image/png;base64,AAA", None),
            "data:image/png;base64,AAA"
        );
        assert_eq!(
            resolve_image_uri("/foo/bar.png", Some("/repo")),
            "file:///foo/bar.png"
        );
        assert_eq!(
            resolve_image_uri("assets/shot.png", Some("/home/user/repo")),
            "file:///home/user/repo/assets/shot.png"
        );
        assert_eq!(
            resolve_image_uri("./img/../pic.webp", Some("/home/user/repo")),
            "file:///home/user/repo/pic.webp"
        );
    }

    #[test]
    fn images_shrink_to_fit_and_never_grow() {
        let bounds = vec2(400.0, 300.0);
        assert_eq!(fit_within(vec2(800.0, 300.0), bounds), vec2(400.0, 150.0));
        assert_eq!(fit_within(vec2(100.0, 600.0), bounds), vec2(50.0, 300.0));
        assert_eq!(fit_within(vec2(40.0, 20.0), bounds), vec2(40.0, 20.0));
    }

    #[test]
    fn parse_html_strips_script_style_head_and_parses_blocks() {
        let html = r#"
            <!DOCTYPE html>
            <html>
            <head><title>Ignored</title><style>body { color: red; }</style></head>
            <body>
                <h1>Hello &amp; Welcome</h1>
                <script>alert("no")</script>
                <p>Some <strong>bold</strong>, <em>italic</em>, and <code>code</code> with <a href="https://example.com">link</a>.</p>
                <ul><li>First</li><li>Second</li></ul>
                <blockquote>Quote text</blockquote>
                <hr/>
                <img src="pic.png" alt="Demo"/>
                <table><tr><th>A</th><th>B</th></tr><tr><td>1</td><td>2</td></tr></table>
            </body>
            </html>
        "#;
        let doc = parse_html(html);
        assert!(matches!(&doc[0], HtmlBlock::Heading { level: 1, .. }));
        assert!(doc.iter().any(|b| matches!(b, HtmlBlock::Paragraph(_))));
        assert!(doc.iter().any(|b| matches!(b, HtmlBlock::ListItem { .. })));
        assert!(doc.iter().any(|b| matches!(b, HtmlBlock::Blockquote(_))));
        assert!(doc.iter().any(|b| matches!(b, HtmlBlock::Rule)));
        assert!(doc.iter().any(|b| matches!(b, HtmlBlock::Image { src, alt } if src == "pic.png" && alt == "Demo")));
        assert!(doc.iter().any(|b| matches!(b, HtmlBlock::Table(rows) if rows.len() == 2)));
    }
}

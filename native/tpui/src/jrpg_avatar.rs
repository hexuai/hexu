//! Deterministic 16x16 JRPG-style pixel portrait generator, custom owner avatar encoder,
//! and bounded GPU texture cache for Workspace Board members.

use crate::theme::Palette;
use base64::Engine as _;
use egui::{Color32, ColorImage, CornerRadius, Rect, Stroke, StrokeKind, TextureHandle, TextureOptions, Ui};
use sha2::{Digest, Sha256};
use std::collections::{HashMap, VecDeque};
use std::io::Cursor;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Mutex, OnceLock};

pub const SPRITE_SIZE: usize = 16;
const CUSTOM_AVATAR_PX: u32 = 96;
const MAX_CUSTOM_AVATAR_BYTES: usize = 8 * 1024 * 1024;
const MAX_AVATAR_TEXTURES: usize = 256;

#[derive(Clone, Debug, PartialEq, Eq, Hash)]
struct AvatarCacheKey {
    key: String,
    dark: bool,
    revision: u64,
}

struct AvatarCache {
    entries: HashMap<AvatarCacheKey, TextureHandle>,
    order: VecDeque<AvatarCacheKey>,
}

impl AvatarCache {
    fn new() -> Self {
        Self {
            entries: HashMap::new(),
            order: VecDeque::new(),
        }
    }

    fn get(&self, key: &AvatarCacheKey) -> Option<TextureHandle> {
        self.entries.get(key).cloned()
    }

    fn insert(&mut self, key: AvatarCacheKey, handle: TextureHandle) {
        if self.entries.contains_key(&key) {
            self.entries.insert(key, handle);
            return;
        }
        while self.entries.len() >= MAX_AVATAR_TEXTURES {
            if let Some(oldest) = self.order.pop_front() {
                self.entries.remove(&oldest);
            } else {
                break;
            }
        }
        self.order.push_back(key.clone());
        self.entries.insert(key, handle);
    }

    #[cfg(test)]
    fn len(&self) -> usize {
        self.entries.len()
    }

    #[cfg(test)]
    fn clear(&mut self) {
        self.entries.clear();
        self.order.clear();
    }
}

fn cache() -> &'static Mutex<AvatarCache> {
    static CACHE: OnceLock<Mutex<AvatarCache>> = OnceLock::new();
    CACHE.get_or_init(|| Mutex::new(AvatarCache::new()))
}

static CACHE_HITS: AtomicU64 = AtomicU64::new(0);
static CACHE_MISSES: AtomicU64 = AtomicU64::new(0);

#[cfg(test)]
pub fn cache_stats() -> (u64, u64) {
    (
        CACHE_HITS.load(Ordering::Relaxed),
        CACHE_MISSES.load(Ordering::Relaxed),
    )
}

#[cfg(test)]
pub fn reset_cache_for_test() {
    if let Ok(mut guard) = cache().lock() {
        guard.clear();
    }
    CACHE_HITS.store(0, Ordering::Relaxed);
    CACHE_MISSES.store(0, Ordering::Relaxed);
}

#[cfg(test)]
pub fn cache_len_for_test() -> usize {
    cache().lock().map(|g| g.len()).unwrap_or(0)
}

/// Decodes raw PNG/JPEG/WebP/GIF image bytes, center-crops to square, downscales to 96x96 RGBA,
/// and returns a compact base64-encoded PNG suitable for private config persistence.
pub fn encode_custom_avatar_png(bytes: &[u8]) -> Result<String, String> {
    if bytes.is_empty() {
        return Err("Selected image file is empty.".into());
    }
    if bytes.len() > MAX_CUSTOM_AVATAR_BYTES {
        return Err("Avatar image must be 8 MB or smaller.".into());
    }
    let decoded = image::load_from_memory(bytes)
        .map_err(|err| format!("Unsupported or unreadable image: {err}"))?;
    let (w, h) = (decoded.width(), decoded.height());
    if w == 0 || h == 0 {
        return Err("Image has zero dimensions.".into());
    }
    let side = w.min(h);
    let x = (w - side) / 2;
    let y = (h - side) / 2;
    let cropped = decoded.crop_imm(x, y, side, side);
    let resized = if side != CUSTOM_AVATAR_PX {
        cropped.resize_exact(
            CUSTOM_AVATAR_PX,
            CUSTOM_AVATAR_PX,
            image::imageops::FilterType::Triangle,
        )
    } else {
        cropped
    };
    let mut png_buf = Vec::new();
    resized
        .write_to(&mut Cursor::new(&mut png_buf), image::ImageFormat::Png)
        .map_err(|err| format!("Could not encode avatar PNG: {err}"))?;
    Ok(base64::engine::general_purpose::STANDARD.encode(png_buf))
}

fn decode_custom_avatar_image(png_base64: &str) -> Option<ColorImage> {
    let raw = base64::engine::general_purpose::STANDARD.decode(png_base64).ok()?;
    let decoded = image::load_from_memory(&raw).ok()?;
    let rgba = decoded.to_rgba8();
    let size = [rgba.width() as usize, rgba.height() as usize];
    Some(ColorImage::from_rgba_unmultiplied(size, rgba.as_raw()))
}

/// Returns a cached GPU texture handle for `avatar_key` (or decoded custom image when provided).
pub fn avatar_texture(
    ctx: &egui::Context,
    avatar_key: &str,
    custom_png_base64: Option<&str>,
    dark: bool,
    revision: u64,
) -> TextureHandle {
    let cache_key = AvatarCacheKey {
        key: avatar_key.to_owned(),
        dark,
        revision,
    };
    if let Ok(guard) = cache().lock()
        && let Some(handle) = guard.get(&cache_key)
    {
        CACHE_HITS.fetch_add(1, Ordering::Relaxed);
        return handle;
    }
    CACHE_MISSES.fetch_add(1, Ordering::Relaxed);

    let (image, options) = if let Some(encoded) = custom_png_base64
        && let Some(custom) = decode_custom_avatar_image(encoded)
    {
        (custom, TextureOptions::LINEAR)
    } else {
        let rgba = generate_jrpg_rgba(avatar_key, dark);
        (
            ColorImage::from_rgba_unmultiplied([SPRITE_SIZE, SPRITE_SIZE], &rgba),
            TextureOptions::NEAREST,
        )
    };

    let tex_name = format!("tpui_jrpg_avatar:{avatar_key}:{dark}:{revision}");
    let handle = ctx.load_texture(tex_name, image, options);
    if let Ok(mut guard) = cache().lock() {
        guard.insert(cache_key, handle.clone());
    }
    handle
}

/// Paints a deterministic JRPG portrait (or custom Owner avatar) into `rect` with a subtle frame.
pub fn paint_avatar(
    ui: &Ui,
    p: &Palette,
    rect: Rect,
    avatar_key: &str,
    custom_png_base64: Option<&str>,
    revision: u64,
    rounding: f32,
) {
    let handle = avatar_texture(ui.ctx(), avatar_key, custom_png_base64, p.dark, revision);
    let radius = CornerRadius::same(rounding.round().clamp(0.0, 255.0) as u8);
    let uv = Rect::from_min_max(egui::pos2(0.0, 0.0), egui::pos2(1.0, 1.0));
    let mesh = egui::epaint::RectShape::filled(rect, radius, Color32::WHITE)
        .with_texture(handle.id(), uv);
    ui.painter().add(egui::Shape::Rect(mesh));
    ui.painter().rect_stroke(
        rect,
        radius,
        Stroke::new(1.0, p.border),
        StrokeKind::Inside,
    );
}

// ---------------------------------------------------------------------------
// Deterministic 16x16 JRPG portrait pixel synthesizer
// ---------------------------------------------------------------------------

struct Rng {
    state: [u64; 4],
    cursor: usize,
}

impl Rng {
    fn from_key(key: &str) -> Self {
        let digest = Sha256::digest(key.as_bytes());
        let mut state = [0u64; 4];
        for (i, chunk) in digest.chunks_exact(8).enumerate() {
            state[i] = u64::from_le_bytes(chunk.try_into().unwrap());
        }
        Self { state, cursor: 0 }
    }

    fn next_u64(&mut self) -> u64 {
        let idx = self.cursor & 3;
        self.cursor += 1;
        let z = &mut self.state[idx];
        *z = z.wrapping_add(0x9e37_79b9_7f4a_7c15);
        let mut v = *z;
        v = (v ^ (v >> 30)).wrapping_mul(0xbf58_476d_1ce4_e5b9);
        v = (v ^ (v >> 27)).wrapping_mul(0x94d0_49bb_1331_11eb);
        v ^ (v >> 31)
    }

    fn pick<T: Copy>(&mut self, items: &[T]) -> T {
        items[(self.next_u64() as usize) % items.len()]
    }

    fn range(&mut self, bound: usize) -> usize {
        (self.next_u64() as usize) % bound
    }
}

type Rgb = [u8; 3];

#[derive(Clone, Copy)]
struct Ramp {
    shadow: Rgb,
    base: Rgb,
    light: Rgb,
}

struct Canvas {
    px: [[Rgb; SPRITE_SIZE]; SPRITE_SIZE],
}

impl Canvas {
    fn new(bg: Rgb) -> Self {
        Self {
            px: [[bg; SPRITE_SIZE]; SPRITE_SIZE],
        }
    }

    fn set(&mut self, x: i32, y: i32, c: Rgb) {
        if (0..SPRITE_SIZE as i32).contains(&x) && (0..SPRITE_SIZE as i32).contains(&y) {
            self.px[y as usize][x as usize] = c;
        }
    }

    fn fill_rect(&mut self, x0: i32, y0: i32, x1: i32, y1: i32, c: Rgb) {
        for y in y0..=y1 {
            for x in x0..=x1 {
                self.set(x, y, c);
            }
        }
    }

    fn to_rgba(&self) -> [u8; SPRITE_SIZE * SPRITE_SIZE * 4] {
        let mut out = [0u8; SPRITE_SIZE * SPRITE_SIZE * 4];
        for y in 0..SPRITE_SIZE {
            for x in 0..SPRITE_SIZE {
                let i = (y * SPRITE_SIZE + x) * 4;
                let [r, g, b] = self.px[y][x];
                out[i] = r;
                out[i + 1] = g;
                out[i + 2] = b;
                out[i + 3] = 255;
            }
        }
        out
    }
}

fn blend(a: Rgb, b: Rgb, num: u16, den: u16) -> Rgb {
    let inv = den - num;
    [
        ((u16::from(a[0]) * inv + u16::from(b[0]) * num) / den) as u8,
        ((u16::from(a[1]) * inv + u16::from(b[1]) * num) / den) as u8,
        ((u16::from(a[2]) * inv + u16::from(b[2]) * num) / den) as u8,
    ]
}

// Curated JRPG art palettes (allowed by AGENTS.md for art/avatars).
const BACKDROPS_DARK: &[(Rgb, Rgb)] = &[
    ([28, 35, 62], [46, 58, 98]),
    ([42, 26, 52], [72, 44, 88]),
    ([22, 46, 44], [38, 78, 72]),
    ([52, 26, 30], [88, 44, 48]),
    ([34, 42, 54], [58, 72, 92]),
    ([48, 38, 22], [82, 64, 38]),
    ([24, 40, 58], [44, 72, 102]),
    ([30, 48, 32], [52, 82, 54]),
    ([50, 32, 46], [84, 54, 78]),
    ([26, 30, 46], [48, 56, 84]),
    ([46, 32, 24], [76, 54, 42]),
    ([24, 44, 52], [42, 76, 88]),
];

const BACKDROPS_LIGHT: &[(Rgb, Rgb)] = &[
    ([206, 218, 244], [182, 198, 232]),
    ([232, 212, 240], [212, 186, 226]),
    ([198, 232, 222], [172, 214, 202]),
    ([242, 210, 212], [226, 186, 190]),
    ([214, 224, 236], [192, 206, 222]),
    ([242, 228, 198], [226, 208, 172]),
    ([200, 222, 244], [176, 204, 232]),
    ([208, 234, 206], [184, 216, 182]),
    ([240, 214, 230], [222, 190, 210]),
    ([212, 216, 238], [188, 194, 224]),
    ([236, 218, 204], [218, 194, 178]),
    ([198, 228, 236], [174, 210, 222]),
];

const SKINS: &[Ramp] = &[
    Ramp { shadow: [216, 166, 138], base: [248, 208, 178], light: [255, 228, 204] },
    Ramp { shadow: [204, 148, 118], base: [238, 190, 154], light: [252, 214, 182] },
    Ramp { shadow: [188, 134, 98], base: [222, 170, 130], light: [240, 194, 154] },
    Ramp { shadow: [164, 110, 78], base: [198, 142, 102], light: [218, 166, 126] },
    Ramp { shadow: [134, 86, 58], base: [168, 114, 80], light: [190, 138, 102] },
    Ramp { shadow: [104, 64, 44], base: [136, 88, 62], light: [160, 110, 82] },
    Ramp { shadow: [80, 48, 34], base: [108, 68, 50], light: [132, 88, 68] },
    Ramp { shadow: [214, 174, 166], base: [246, 216, 206], light: [255, 236, 228] },
    Ramp { shadow: [176, 188, 196], base: [212, 226, 232], light: [234, 244, 248] },
    Ramp { shadow: [152, 186, 144], base: [186, 218, 176], light: [212, 238, 202] },
];

const HAIRS: &[Ramp] = &[
    Ramp { shadow: [26, 26, 38], base: [46, 48, 68], light: [78, 84, 116] },     // midnight
    Ramp { shadow: [112, 24, 34], base: [176, 42, 54], light: [224, 86, 94] },   // crimson
    Ramp { shadow: [22, 86, 62], base: [40, 138, 96], light: [86, 194, 142] },   // emerald
    Ramp { shadow: [148, 156, 174], base: [204, 212, 228], light: [242, 246, 255] }, // silver
    Ramp { shadow: [172, 122, 28], base: [230, 182, 56], light: [255, 226, 120] }, // golden
    Ramp { shadow: [78, 44, 26], base: [122, 72, 42], light: [164, 108, 70] },   // chestnut
    Ramp { shadow: [128, 52, 22], base: [188, 86, 38], light: [232, 134, 74] },  // auburn
    Ramp { shadow: [96, 64, 138], base: [148, 106, 204], light: [198, 164, 244] }, // lavender
    Ramp { shadow: [24, 96, 118], base: [46, 152, 178], light: [104, 208, 228] }, // teal
    Ramp { shadow: [152, 62, 106], base: [214, 104, 154], light: [248, 162, 202] }, // rose
    Ramp { shadow: [18, 16, 24], base: [34, 32, 44], light: [64, 62, 82] },      // raven
    Ramp { shadow: [134, 72, 40], base: [192, 114, 68], light: [234, 162, 112] }, // copper
    Ramp { shadow: [142, 126, 92], base: [194, 176, 136], light: [232, 218, 184] }, // ash
    Ramp { shadow: [34, 48, 122], base: [62, 88, 186], light: [112, 144, 236] }, // cobalt
    Ramp { shadow: [56, 124, 110], base: [102, 186, 166], light: [164, 230, 212] }, // mint
    Ramp { shadow: [108, 74, 44], base: [156, 112, 68], light: [204, 158, 108] }, // bronze
];

const OUTFITS: &[(Ramp, Rgb)] = &[
    (Ramp { shadow: [34, 58, 112], base: [56, 96, 176], light: [102, 146, 224] }, [238, 198, 78]),  // paladin blue + gold
    (Ramp { shadow: [116, 28, 38], base: [176, 46, 60], light: [222, 88, 102] }, [242, 214, 112]),  // crimson + gold
    (Ramp { shadow: [30, 84, 52], base: [50, 134, 82], light: [92, 182, 122] }, [214, 174, 92]),    // ranger green + leather
    (Ramp { shadow: [76, 38, 114], base: [122, 66, 176], light: [172, 118, 224] }, [112, 226, 240]), // mage purple + cyan
    (Ramp { shadow: [66, 74, 88], base: [108, 120, 140], light: [168, 182, 204] }, [228, 188, 72]), // knight steel + gold
    (Ramp { shadow: [124, 72, 28], base: [186, 114, 44], light: [232, 162, 84] }, [242, 236, 214]), // amber tunic + ivory
    (Ramp { shadow: [26, 94, 104], base: [44, 148, 160], light: [94, 198, 210] }, [244, 202, 88]),  // teal + gold
    (Ramp { shadow: [34, 34, 46], base: [58, 60, 78], light: [94, 98, 124] }, [216, 76, 92]),       // rogue obsidian + ruby
    (Ramp { shadow: [134, 126, 112], base: [194, 186, 168], light: [236, 230, 216] }, [74, 132, 198]), // scholar ivory + sapphire
    (Ramp { shadow: [112, 46, 86], base: [168, 74, 128], light: [216, 124, 178] }, [246, 216, 124]), // bard plum + gold
    (Ramp { shadow: [86, 56, 36], base: [136, 90, 58], light: [182, 134, 96] }, [102, 192, 126]),   // alchemist brown + emerald
    (Ramp { shadow: [40, 76, 94], base: [68, 120, 146], light: [114, 170, 196] }, [238, 126, 92]),  // skyguard slate + coral
    (Ramp { shadow: [92, 32, 42], base: [142, 52, 66], light: [188, 92, 106] }, [214, 222, 234]),   // ronin wine + silver
    (Ramp { shadow: [52, 84, 40], base: [86, 134, 62], light: [136, 184, 106] }, [244, 222, 118]),  // druid moss + sun
];

const IRIS_COLORS: &[Rgb] = &[
    [36, 104, 214],  // sapphire
    [36, 152, 92],   // emerald
    [194, 52, 66],   // ruby
    [142, 74, 206],  // amethyst
    [206, 138, 34],  // amber
    [36, 158, 176],  // aqua
    [62, 48, 42],    // espresso
    [196, 82, 142],  // magenta
    [88, 106, 134],  // steel
    [42, 42, 58],    // onyx
];

const OUTLINE: Rgb = [26, 22, 34];

/// Generates a deterministic 16x16 RGBA JRPG character portrait for `seed_key`.
pub fn generate_jrpg_rgba(seed_key: &str, dark: bool) -> [u8; SPRITE_SIZE * SPRITE_SIZE * 4] {
    let mut rng = Rng::from_key(seed_key);
    let (bg_a, bg_b) = rng.pick(if dark { BACKDROPS_DARK } else { BACKDROPS_LIGHT });
    let bg_motif = rng.range(8);
    let skin = rng.pick(SKINS);
    let hair = rng.pick(HAIRS);
    let (outfit, trim) = rng.pick(OUTFITS);
    let iris = rng.pick(IRIS_COLORS);
    let face_shape = rng.range(4);
    let hair_style = rng.range(14);
    let eye_style = rng.range(8);
    let mouth_style = rng.range(6);
    let outfit_style = rng.range(10);
    let accessory = rng.range(14);
    let blush = rng.range(3) == 0;

    let mut c = Canvas::new(bg_a);

    // 1. Background gradient + JRPG motif
    for y in 0..16 {
        let row_col = blend(bg_a, bg_b, y as u16, 15);
        for x in 0..16 {
            c.set(x, y, row_col);
        }
    }
    let sparkle = if dark {
        blend(bg_b, [255, 255, 255], 3, 8)
    } else {
        blend(bg_a, [255, 255, 255], 5, 8)
    };
    let shade = blend(bg_a, OUTLINE, 2, 10);
    match bg_motif {
        0 => {
            // Starry night / guild sparks
            c.set(2, 2, sparkle);
            c.set(13, 3, sparkle);
            c.set(1, 9, sparkle);
            c.set(14, 10, sparkle);
        }
        1 => {
            // Castle stone arch frame
            for x in 0..16 {
                c.set(x, 0, shade);
            }
            for y in 0..16 {
                c.set(0, y, shade);
                c.set(15, y, shade);
            }
            c.set(1, 1, shade);
            c.set(14, 1, shade);
        }
        2 => {
            // Diagonal guild sash
            for i in 0..16 {
                c.set(i, i, sparkle);
                c.set(i, (i + 1) % 16, blend(bg_a, sparkle, 1, 2));
            }
        }
        3 => {
            // Arcane diamond halo behind head
            for &(x, y) in &[(7, 1), (8, 1), (2, 6), (13, 6), (3, 3), (12, 3)] {
                c.set(x, y, sparkle);
            }
        }
        4 => {
            // Checkered subtle pixel dither at corners
            for y in 0..4 {
                for x in 0..16 {
                    if (x + y) % 2 == 0 {
                        c.set(x, y, blend(bg_a, bg_b, 1, 2));
                    }
                }
            }
        }
        5 => {
            // Sunlit horizon band
            for x in 0..16 {
                c.set(x, 11, sparkle);
                c.set(x, 12, blend(bg_b, sparkle, 1, 2));
            }
        }
        6 => {
            // Forest / twin pillars
            for y in 1..15 {
                c.set(1, y, shade);
                c.set(14, y, shade);
            }
        }
        _ => {
            // Soft vignette corners
            for &(x, y) in &[(0, 0), (1, 0), (0, 1), (15, 0), (14, 0), (15, 1)] {
                c.set(x, y, shade);
            }
        }
    }

    // 2. Back hair layer (behind head & shoulders for longer styles)
    match hair_style {
        3 | 5 | 7 | 13 => {
            // Long straight / twin tails / braids / elf-swept
            c.fill_rect(3, 5, 12, 13, hair.shadow);
            c.fill_rect(4, 6, 11, 12, hair.base);
            if hair_style == 5 {
                // Twin tails flaring out
                c.fill_rect(2, 7, 3, 13, hair.base);
                c.fill_rect(12, 7, 13, 13, hair.base);
                c.set(2, 8, hair.light);
                c.set(13, 8, hair.light);
            } else if hair_style == 7 {
                // Braids with trim ties
                c.fill_rect(3, 10, 4, 14, hair.base);
                c.fill_rect(11, 10, 12, 14, hair.base);
                c.set(3, 13, trim);
                c.set(12, 13, trim);
            }
        }
        6 => {
            // High ponytail crest
            c.fill_rect(11, 3, 13, 10, hair.shadow);
            c.fill_rect(12, 4, 13, 9, hair.base);
            c.set(12, 5, hair.light);
        }
        2 | 4 => {
            // Bob / fluffy curly silhouette
            c.fill_rect(3, 4, 12, 11, hair.shadow);
            c.fill_rect(4, 5, 11, 10, hair.base);
        }
        _ => {}
    }

    // 3. Class outfit / shoulders / collar (y = 11..15)
    c.fill_rect(3, 12, 12, 15, outfit.base);
    c.fill_rect(2, 13, 13, 15, outfit.base);
    // Shoulder shading & outline
    for x in 3..=12 {
        c.set(x, 12, outfit.shadow);
    }
    c.fill_rect(4, 13, 11, 15, outfit.base);
    c.set(2, 13, OUTLINE);
    c.set(13, 13, OUTLINE);
    c.set(2, 14, outfit.shadow);
    c.set(13, 14, outfit.shadow);
    c.set(2, 15, outfit.shadow);
    c.set(13, 15, outfit.shadow);
    // Neck
    c.fill_rect(7, 11, 8, 12, skin.shadow);

    match outfit_style {
        0 => {
            // Paladin plate pauldrons + chest emblem
            c.fill_rect(2, 12, 4, 14, outfit.light);
            c.fill_rect(11, 12, 13, 14, outfit.light);
            c.set(3, 12, trim);
            c.set(12, 12, trim);
            c.set(7, 14, trim);
            c.set(8, 14, trim);
        }
        1 => {
            // Mage high collar + arcane brooch
            c.fill_rect(5, 11, 6, 13, outfit.light);
            c.fill_rect(9, 11, 10, 13, outfit.light);
            c.set(7, 13, trim);
            c.set(8, 13, trim);
            c.set(7, 14, iris);
            c.set(8, 14, iris);
        }
        2 => {
            // Rogue cloak collar + trim clasp
            c.fill_rect(4, 11, 11, 13, outfit.shadow);
            c.fill_rect(5, 12, 10, 13, outfit.base);
            c.set(7, 13, trim);
        }
        3 => {
            // Ranger tunic + diagonal leather strap
            c.set(5, 12, trim);
            c.set(6, 13, trim);
            c.set(7, 14, trim);
            c.set(8, 15, trim);
            c.set(4, 13, outfit.light);
        }
        4 => {
            // Alchemist coat + scarf
            c.fill_rect(5, 12, 10, 13, trim);
            c.fill_rect(9, 13, 10, 15, trim);
            c.set(6, 12, outfit.light);
        }
        5 => {
            // Bard ruffled collar
            for x in 5..=10 {
                c.set(x, 12, if x % 2 == 0 { [244, 240, 232] } else { trim });
            }
            c.set(7, 13, trim);
            c.set(8, 13, trim);
        }
        6 => {
            // Ronin crossed haori lapel
            c.set(6, 12, [242, 238, 228]);
            c.set(7, 13, [242, 238, 228]);
            c.set(9, 12, trim);
            c.set(8, 13, trim);
            c.set(7, 14, trim);
        }
        7 => {
            // Scholar white collar + tie
            c.set(6, 12, [244, 244, 248]);
            c.set(9, 12, [244, 244, 248]);
            c.fill_rect(7, 13, 8, 15, trim);
        }
        8 => {
            // Knight cape drape + twin shoulder clasps
            c.set(5, 12, trim);
            c.set(10, 12, trim);
            c.fill_rect(6, 13, 9, 15, outfit.light);
        }
        _ => {
            // Tinkerer vest + belt buckles
            c.fill_rect(6, 13, 9, 15, outfit.shadow);
            c.set(6, 14, trim);
            c.set(9, 14, trim);
        }
    }

    // 4. Head & face silhouette (y = 4..11)
    // Outline around head
    c.fill_rect(5, 3, 10, 11, OUTLINE);
    c.fill_rect(4, 4, 11, 10, OUTLINE);
    // Skin fill
    c.fill_rect(5, 4, 10, 10, skin.base);
    match face_shape {
        0 => {
            // Classic oval
            c.fill_rect(6, 11, 9, 11, skin.shadow);
            c.set(5, 10, skin.shadow);
            c.set(10, 10, skin.shadow);
        }
        1 => {
            // Youthful round
            c.fill_rect(5, 10, 10, 10, skin.base);
            c.fill_rect(6, 11, 9, 11, skin.base);
            c.set(6, 11, skin.shadow);
            c.set(9, 11, skin.shadow);
        }
        2 => {
            // Angular hero jaw
            c.set(5, 10, OUTLINE);
            c.set(10, 10, OUTLINE);
            c.fill_rect(6, 10, 9, 10, skin.base);
            c.fill_rect(7, 11, 8, 11, skin.shadow);
        }
        _ => {
            // Elf / pointed ears
            c.fill_rect(6, 11, 9, 11, skin.shadow);
            c.set(3, 7, skin.base);
            c.set(4, 7, skin.base);
            c.set(3, 8, skin.shadow);
            c.set(12, 7, skin.base);
            c.set(11, 7, skin.base);
            c.set(12, 8, skin.shadow);
        }
    }
    // Forehead highlight & nose dot
    c.fill_rect(6, 5, 9, 5, skin.light);
    c.set(7, 8, skin.shadow);
    // Standard ears (unless elf ears already drawn)
    if face_shape != 3 {
        c.set(4, 7, skin.base);
        c.set(4, 8, skin.shadow);
        c.set(11, 7, skin.base);
        c.set(11, 8, skin.shadow);
    }

    // 5. Eyes & expression (y = 7..10)
    let eye_white: Rgb = [248, 250, 255];
    match eye_style {
        0 => {
            // Classic bright JRPG hero eyes with white specular
            c.set(6, 7, iris);
            c.set(6, 8, OUTLINE);
            c.set(5, 7, eye_white);
            c.set(9, 7, iris);
            c.set(9, 8, OUTLINE);
            c.set(10, 7, eye_white);
        }
        1 => {
            // Determined narrowed eyes
            c.set(5, 7, OUTLINE);
            c.set(6, 7, iris);
            c.set(9, 7, iris);
            c.set(10, 7, OUTLINE);
            c.set(5, 6, hair.shadow);
            c.set(6, 6, hair.shadow);
            c.set(9, 6, hair.shadow);
            c.set(10, 6, hair.shadow);
        }
        2 => {
            // Cheerful happy / curved eyes
            c.set(5, 7, OUTLINE);
            c.set(6, 7, OUTLINE);
            c.set(9, 7, OUTLINE);
            c.set(10, 7, OUTLINE);
            c.set(6, 8, iris);
            c.set(9, 8, iris);
        }
        3 => {
            // Wink
            c.set(5, 7, eye_white);
            c.set(6, 7, iris);
            c.set(6, 8, OUTLINE);
            c.set(9, 8, OUTLINE);
            c.set(10, 7, OUTLINE);
        }
        4 => {
            // Wide arcane eyes
            c.set(5, 7, iris);
            c.set(6, 7, eye_white);
            c.set(5, 8, OUTLINE);
            c.set(6, 8, iris);
            c.set(9, 7, eye_white);
            c.set(10, 7, iris);
            c.set(9, 8, iris);
            c.set(10, 8, OUTLINE);
        }
        5 => {
            // Stoic dark
            c.set(6, 7, OUTLINE);
            c.set(6, 8, iris);
            c.set(9, 7, OUTLINE);
            c.set(9, 8, iris);
        }
        6 => {
            // Half-lid calm
            c.set(5, 7, skin.shadow);
            c.set(6, 7, skin.shadow);
            c.set(9, 7, skin.shadow);
            c.set(10, 7, skin.shadow);
            c.set(6, 8, iris);
            c.set(9, 8, iris);
        }
        _ => {
            // Bright jewel eyes
            c.set(6, 7, eye_white);
            c.set(6, 8, iris);
            c.set(9, 7, eye_white);
            c.set(9, 8, iris);
        }
    }

    if blush {
        let rosy = blend(skin.base, [238, 112, 128], 1, 2);
        c.set(5, 9, rosy);
        c.set(10, 9, rosy);
    }

    let lip = blend(skin.shadow, [156, 72, 78], 1, 2);
    match mouth_style {
        0 => {
            // Gentle smile
            c.set(7, 10, lip);
            c.set(8, 10, lip);
        }
        1 => {
            // Confident smirk
            c.set(7, 10, lip);
            c.set(8, 10, lip);
            c.set(9, 9, lip);
        }
        2 => {
            // Cheerful grin
            c.set(7, 10, eye_white);
            c.set(8, 10, eye_white);
            c.set(6, 9, lip);
            c.set(9, 9, lip);
        }
        3 => {
            // Serious line
            c.set(7, 10, skin.shadow);
            c.set(8, 10, skin.shadow);
        }
        4 => {
            // Small surprised 'o'
            c.set(7, 10, OUTLINE);
        }
        _ => {
            // Warm smile
            c.set(7, 10, lip);
            c.set(8, 10, lip);
            c.set(6, 9, skin.shadow);
        }
    }

    // 6. Front hair crown & bangs (y = 1..6)
    // Crown base
    c.fill_rect(4, 3, 11, 5, hair.base);
    c.fill_rect(5, 2, 10, 4, hair.base);
    // Top specular shine
    c.fill_rect(6, 3, 9, 3, hair.light);
    // Sideburns / framing
    c.set(4, 5, hair.shadow);
    c.set(4, 6, hair.base);
    c.set(11, 5, hair.shadow);
    c.set(11, 6, hair.base);

    match hair_style {
        0 => {
            // Spiky JRPG protagonist
            c.set(4, 2, hair.base);
            c.set(6, 1, hair.light);
            c.set(8, 1, hair.base);
            c.set(10, 1, hair.light);
            c.set(12, 2, hair.base);
            c.set(5, 5, hair.base);
            c.set(7, 6, hair.base);
            c.set(9, 5, hair.shadow);
        }
        1 => {
            // Swept-side bangs
            c.fill_rect(5, 5, 8, 5, hair.base);
            c.set(5, 6, hair.shadow);
            c.set(6, 6, hair.base);
            c.set(7, 4, hair.light);
            c.set(8, 4, hair.light);
        }
        2 => {
            // Clean bob cut
            c.fill_rect(5, 5, 10, 5, hair.base);
            c.set(4, 7, hair.base);
            c.set(4, 8, hair.shadow);
            c.set(11, 7, hair.base);
            c.set(11, 8, hair.shadow);
        }
        3 => {
            // Long straight with parted bangs
            c.set(5, 5, hair.base);
            c.set(6, 5, hair.base);
            c.set(9, 5, hair.base);
            c.set(10, 5, hair.base);
            c.set(4, 7, hair.base);
            c.set(11, 7, hair.base);
        }
        4 => {
            // Fluffy curly
            for &(x, y) in &[(4, 2), (7, 1), (9, 1), (11, 2), (3, 4), (12, 4), (3, 6), (12, 6)] {
                c.set(x, y, hair.base);
            }
            c.set(5, 3, hair.light);
            c.set(10, 3, hair.light);
        }
        5 => {
            // Twin tails bangs
            c.fill_rect(5, 5, 10, 5, hair.base);
            c.set(7, 5, skin.light);
            c.set(3, 5, trim);
            c.set(12, 5, trim);
        }
        6 => {
            // High ponytail swept back
            c.fill_rect(5, 2, 10, 3, hair.light);
            c.set(11, 2, trim);
            c.set(5, 5, hair.base);
        }
        7 => {
            // Twin braids bangs
            c.fill_rect(5, 5, 10, 5, hair.base);
            c.set(8, 5, skin.light);
        }
        8 => {
            // Short neat crop
            c.fill_rect(5, 3, 10, 4, hair.base);
            c.fill_rect(6, 3, 8, 3, hair.light);
        }
        9 => {
            // Wild anime tufts
            c.set(3, 3, hair.base);
            c.set(5, 1, hair.light);
            c.set(7, 2, hair.light);
            c.set(10, 1, hair.base);
            c.set(12, 3, hair.base);
            c.set(6, 6, hair.base);
            c.set(9, 6, hair.base);
        }
        10 => {
            // Scholar side-part
            c.set(6, 4, hair.shadow);
            c.set(6, 5, hair.base);
            c.fill_rect(7, 4, 10, 5, hair.base);
            c.set(8, 3, hair.light);
        }
        11 => {
            // Pompadour / crest
            c.fill_rect(5, 1, 10, 3, hair.base);
            c.fill_rect(6, 1, 9, 2, hair.light);
        }
        12 => {
            // Undercut
            c.fill_rect(5, 2, 10, 4, hair.base);
            c.set(4, 5, hair.shadow);
            c.set(11, 5, hair.shadow);
            c.set(4, 6, skin.base);
            c.set(11, 6, skin.base);
        }
        _ => {
            // Elf-swept wisps
            c.set(5, 5, hair.base);
            c.set(6, 6, hair.light);
            c.set(10, 5, hair.base);
            c.set(9, 6, hair.light);
        }
    }

    // 7. Headwear & accessories
    match accessory {
        0 | 1 => {} // Clean portrait (2/14 chance of no extra headwear)
        2 => {
            // Hero headband
            for x in 4..=11 {
                c.set(x, 4, trim);
            }
            c.set(7, 4, outfit.light);
            c.set(8, 4, outfit.light);
        }
        3 => {
            // Round scholar glasses
            let frame = [234, 214, 146];
            for &(x, y) in &[(5, 6), (6, 6), (4, 7), (7, 7), (5, 8), (6, 8)] {
                c.set(x, y, frame);
            }
            for &(x, y) in &[(9, 6), (10, 6), (8, 7), (11, 7), (9, 8), (10, 8)] {
                c.set(x, y, frame);
            }
        }
        4 => {
            // Dark rectangular specs
            let frame = [44, 48, 64];
            c.set(4, 7, frame);
            c.set(7, 7, frame);
            c.set(8, 7, frame);
            c.set(11, 7, frame);
            c.set(5, 6, frame);
            c.set(6, 6, frame);
            c.set(9, 6, frame);
            c.set(10, 6, frame);
        }
        5 => {
            // Golden circlet / tiara with gem
            for x in 5..=10 {
                c.set(x, 4, [242, 206, 78]);
            }
            c.set(7, 3, [242, 206, 78]);
            c.set(8, 3, [242, 206, 78]);
            c.set(7, 4, iris);
            c.set(8, 4, iris);
        }
        6 => {
            // Royal JRPG crown
            let gold = [246, 208, 72];
            let gold_dark = [194, 146, 36];
            c.fill_rect(5, 2, 10, 3, gold);
            c.set(5, 1, gold);
            c.set(7, 1, gold);
            c.set(8, 1, gold);
            c.set(10, 1, gold);
            c.set(6, 2, gold_dark);
            c.set(9, 2, gold_dark);
            c.set(7, 3, [224, 58, 78]);
            c.set(8, 3, [224, 58, 78]);
        }
        7 => {
            // Wizard hat brim + pointed peak
            c.fill_rect(2, 4, 13, 4, outfit.shadow);
            c.fill_rect(4, 2, 11, 3, outfit.base);
            c.fill_rect(6, 1, 9, 1, outfit.base);
            c.fill_rect(5, 3, 10, 3, trim);
        }
        8 => {
            // Traveler hood framing head
            c.fill_rect(3, 2, 12, 3, outfit.base);
            c.fill_rect(3, 4, 4, 11, outfit.shadow);
            c.fill_rect(11, 4, 12, 11, outfit.shadow);
            c.fill_rect(4, 2, 11, 2, outfit.light);
        }
        9 => {
            // Adventurer scarf around neck
            c.fill_rect(4, 11, 11, 12, trim);
            c.set(5, 12, outfit.light);
            c.set(10, 13, trim);
            c.set(11, 14, trim);
        }
        10 => {
            // Hair ribbon / bow
            c.set(10, 2, trim);
            c.set(11, 2, trim);
            c.set(12, 2, trim);
            c.set(11, 1, trim);
            c.set(11, 3, trim);
        }
        11 => {
            // Winged / horned helm crest
            let metal = [208, 218, 232];
            c.fill_rect(4, 3, 11, 4, metal);
            c.set(3, 2, metal);
            c.set(2, 1, trim);
            c.set(12, 2, metal);
            c.set(13, 1, trim);
        }
        12 => {
            // Arcane monocle
            let gold = [242, 206, 78];
            c.set(9, 6, gold);
            c.set(10, 6, gold);
            c.set(8, 7, gold);
            c.set(11, 7, gold);
            c.set(9, 8, gold);
            c.set(10, 8, gold);
            c.set(11, 9, gold);
            c.set(11, 10, gold);
        }
        _ => {
            // Feather plume + ear gems
            c.set(11, 2, trim);
            c.set(12, 1, [246, 246, 250]);
            c.set(13, 1, trim);
            c.set(4, 9, trim);
            c.set(11, 9, trim);
        }
    }

    c.to_rgba()
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::collections::HashSet;

    #[test]
    fn jrpg_portrait_generation_is_deterministic_and_visually_diverse() {
        let a1 = generate_jrpg_rgba("agent-parser", true);
        let a2 = generate_jrpg_rgba("agent-parser", true);
        assert_eq!(a1, a2, "same key must always produce identical pixels");

        let light = generate_jrpg_rgba("agent-parser", false);
        assert_ne!(a1, light, "theme polarity must affect backdrop contrast");

        // 200 distinct member keys should produce 200 unique portraits with high pixel diversity.
        let mut unique = HashSet::new();
        for i in 0..200 {
            let key = format!("member-{i}");
            let px = generate_jrpg_rgba(&key, true);
            assert!(unique.insert(px), "unexpected portrait collision for {key}");
        }
        assert_eq!(unique.len(), 200);

        let owner = generate_jrpg_rgba("owner", true);
        let boss = generate_jrpg_rgba("boss", true);
        let diff_bytes = owner
            .iter()
            .zip(boss.iter())
            .filter(|(x, y)| x != y)
            .count();
        assert!(diff_bytes > 100, "distinct members should differ substantially: {diff_bytes}");
    }

    #[test]
    fn avatar_texture_cache_hits_evicts_and_respects_all_key_inputs() {
        reset_cache_for_test();
        let ctx = egui::Context::default();

        let t1 = avatar_texture(&ctx, "parser", None, true, 0);
        let t2 = avatar_texture(&ctx, "parser", None, true, 0);
        assert_eq!(t1.id(), t2.id());
        assert_eq!(cache_stats(), (1, 1));

        // Changing dark or revision must miss and build a fresh texture.
        let t_light = avatar_texture(&ctx, "parser", None, false, 0);
        let t_rev = avatar_texture(&ctx, "parser", None, true, 1);
        assert_ne!(t1.id(), t_light.id());
        assert_ne!(t1.id(), t_rev.id());
        assert_eq!(cache_stats(), (1, 3));

        // Cache stays bounded at MAX_AVATAR_TEXTURES.
        for i in 0..(MAX_AVATAR_TEXTURES + 24) {
            let _ = avatar_texture(&ctx, &format!("member-{i}"), None, true, 0);
        }
        assert_eq!(cache_len_for_test(), MAX_AVATAR_TEXTURES);
    }

    #[test]
    fn custom_avatar_encoder_crops_downscales_and_rejects_invalid_bytes() {
        let img = image::RgbaImage::from_fn(240, 120, |x, y| {
            image::Rgba([(x % 256) as u8, (y % 256) as u8, 180, 255])
        });
        let mut raw_png = Vec::new();
        image::DynamicImage::ImageRgba8(img)
            .write_to(&mut Cursor::new(&mut raw_png), image::ImageFormat::Png)
            .unwrap();

        let encoded = encode_custom_avatar_png(&raw_png).expect("valid png");
        let decoded = decode_custom_avatar_image(&encoded).expect("decodable avatar");
        assert_eq!(
            decoded.resolution(),
            [CUSTOM_AVATAR_PX as usize, CUSTOM_AVATAR_PX as usize]
        );

        assert!(encode_custom_avatar_png(&[]).is_err());
        assert!(encode_custom_avatar_png(b"not an image").is_err());
    }
}

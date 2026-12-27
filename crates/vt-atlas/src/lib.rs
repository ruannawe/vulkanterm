//! `vt-atlas` manages font discovery, shaping, ligatures, and glyph atlas packing
//! via `cosmic-text` (Phase 1, Step 2).

/// Atlas dimensions in texels.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct AtlasSize {
    pub width: u32,
    pub height: u32,
}

/// UV rectangle and bearing metrics for a rasterized glyph in the GPU atlas.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct GlyphRegion {
    pub x: u16,
    pub y: u16,
    pub width: u16,
    pub height: u16,
    pub bearing_x: i16,
    pub bearing_y: i16,
    pub is_color: bool,
}

use cosmic_text::{
    Attrs, Buffer, Family, FontSystem, Metrics, Shaping, SwashCache, SwashContent, Wrap,
};
use std::{
    collections::HashMap,
    sync::{
        atomic::{AtomicU64, Ordering},
        OnceLock,
    },
};

#[derive(Debug, thiserror::Error)]
pub enum AtlasError {
    #[error("glyph atlas is full")]
    Full,
    #[error("font size must be finite and within 1..=256 physical pixels")]
    InvalidSize,
}

/// Packed in the high half of the four atlas coordinates by the Vulkan backend.
/// Phase covers one entire animation in 0..=65535, independent of refresh rate.
#[derive(Debug, Default, Clone, Copy)]
pub struct GlyphMotion {
    pub mode: u8,
    pub piece: u8,
    pub phase: u16,
    pub cell: u16,
    pub pitch: u16,
}
#[derive(Debug, Clone, Copy)]
pub struct Glyph {
    pub motion: GlyphMotion,
    pub x: i32,
    pub y: i32,
    pub region: GlyphRegion,
    pub tint: Option<[u8; 3]>,
    pub solid: bool,
    pub material: bool,
    pub radius: u16,
    pub alpha: u8,
}

/// Text layout in physical pixels. Only occupied rows are stored.
pub struct TextBatch {
    revision: OnceLock<u64>,
    glyphs: Vec<Glyph>,
    pixels: Vec<u32>,
}

const WIDTH: u32 = 1024;
const HEIGHT: u32 = 1024;

#[derive(Default)]
struct Shelves {
    x: u32,
    y: u32,
    row_height: u32,
}

impl Shelves {
    fn insert(&mut self, width: u32, height: u32) -> Result<(u32, u32), AtlasError> {
        if width > WIDTH || height > HEIGHT {
            return Err(AtlasError::Full);
        }
        if self.x + width > WIDTH {
            self.y += self.row_height;
            self.x = 0;
            self.row_height = 0;
        }
        if self.y + height > HEIGHT {
            return Err(AtlasError::Full);
        }
        let origin = (self.x, self.y);
        self.x += width;
        self.row_height = self.row_height.max(height);
        Ok(origin)
    }
}

pub struct Cell<'a> {
    pub motion: GlyphMotion,
    pub text: &'a str,
    pub x: i32,
    pub y: i32,
    pub tint: Option<[u8; 3]>,
}

impl TextBatch {
    /// Identifies immutable content across frame slots without relying on addresses.
    pub fn revision(&self) -> u64 {
        static NEXT: AtomicU64 = AtomicU64::new(1);
        *self
            .revision
            .get_or_init(|| NEXT.fetch_add(1, Ordering::Relaxed))
    }

    /// Compose independently shaped UI text at a different point size.
    pub fn append_layer(&mut self, mut layer: Self) {
        let offset = self.size().height as u16;
        for glyph in &mut layer.glyphs {
            if !glyph.solid {
                glyph.region.y += offset;
            }
        }
        self.pixels.append(&mut layer.pixels);
        self.glyphs.append(&mut layer.glyphs);
        self.revision.take();
    }
    pub fn panel(
        &mut self,
        origin: (i32, i32),
        size: (u16, u16),
        radius: u16,
        color: [u8; 3],
        alpha: u8,
    ) {
        self.rectangle(origin.0, origin.1, size.0, size.1, Some(color));
        let g = self.glyphs.last_mut().unwrap();
        g.radius = radius;
        g.alpha = alpha;
    }

    pub fn material(&mut self, width: u16, height: u16, params: [u8; 3]) {
        self.rectangle(0, 0, width, height, Some(params));
        self.glyphs.last_mut().unwrap().material = true;
    }
    pub fn rectangle(&mut self, x: i32, y: i32, width: u16, height: u16, tint: Option<[u8; 3]>) {
        self.revision.take();
        self.glyphs.push(Glyph {
            motion: GlyphMotion::default(),
            x,
            y,
            tint,
            solid: true,
            material: false,
            radius: 0,
            alpha: 255,
            region: GlyphRegion {
                x: 0,
                y: 0,
                width,
                height,
                bearing_x: 0,
                bearing_y: 0,
                is_color: false,
            },
        });
    }

    /// Place cell backgrounds before the glyphs, preserving painter's order.
    pub fn backgrounds(&mut self, draw: impl FnOnce(&mut Self)) {
        let text = std::mem::take(&mut self.glyphs);
        draw(self);
        self.glyphs.extend(text);
        self.revision.take();
    }

    pub fn size(&self) -> AtlasSize {
        AtlasSize {
            width: WIDTH,
            height: self.pixels.len() as u32 / WIDTH,
        }
    }

    /// RGBA8 with red in the least significant byte. Masks use alpha only.
    pub fn pixels(&self) -> &[u32] {
        &self.pixels
    }
    pub fn glyphs(&self) -> &[Glyph] {
        &self.glyphs
    }
}

pub struct TextEngine {
    fonts: FontSystem,
    cache: SwashCache,
}

impl Default for TextEngine {
    fn default() -> Self {
        Self {
            fonts: FontSystem::new(),
            cache: SwashCache::new(),
        }
    }
}

impl TextEngine {
    /// Shape unwrapped lines. The framebuffer clips text at the window edges.
    pub fn layout(
        &mut self,
        text: &str,
        family: &str,
        size: f32,
        padding: i32,
    ) -> Result<TextBatch, AtlasError> {
        self.shape(text, family, size, padding, None)
    }

    /// Shape each distinct cell once, then place copies on the fixed terminal grid.
    pub fn layout_cells<'a>(
        &mut self,
        cells: impl IntoIterator<Item = Cell<'a>>,
        family: &str,
        size: f32,
    ) -> Result<TextBatch, AtlasError> {
        let mut ids = HashMap::new();
        let mut text = String::new();
        let mut placements: Vec<Vec<Cell<'a>>> = Vec::new();
        for cell in cells {
            if cell.text.is_empty() || cell.text == " " {
                continue;
            }
            let id = *ids.entry(cell.text).or_insert_with(|| {
                if !text.is_empty() {
                    text.push('\n');
                }
                text.push_str(cell.text);
                placements.push(Vec::new());
                placements.len() - 1
            });
            placements[id].push(cell);
        }
        self.shape(&text, family, size, 0, Some(&placements))
    }

    fn shape(
        &mut self,
        text: &str,
        family: &str,
        size: f32,
        padding: i32,
        placements: Option<&[Vec<Cell<'_>>]>,
    ) -> Result<TextBatch, AtlasError> {
        if !(1.0..=256.0).contains(&size) {
            return Err(AtlasError::InvalidSize);
        }
        let family = match family.trim() {
            "" | "monospace" => Family::Monospace,
            name => Family::Name(name),
        };
        let mut buffer = Buffer::new(&mut self.fonts, Metrics::new(size, (size * 1.4).ceil()));
        buffer.set_wrap(&mut self.fonts, Wrap::None);
        buffer.set_text(
            &mut self.fonts,
            text,
            &Attrs::new().family(family),
            Shaping::Advanced,
        );
        buffer.shape_until_scroll(&mut self.fonts, false);
        let mut shelves = Shelves::default();
        let mut regions = HashMap::new();
        let mut batch = TextBatch {
            revision: OnceLock::new(),
            glyphs: Vec::new(),
            pixels: Vec::new(),
        };
        for run in buffer.layout_runs() {
            for glyph in run.glyphs {
                let baseline = if placements.is_some() {
                    run.line_y - run.line_top
                } else {
                    run.line_y
                };
                let physical = glyph.physical((0.0, baseline), 1.0);
                let key = physical.cache_key;
                let region = if let Some(&region) = regions.get(&key) {
                    region
                } else {
                    // Reuse rasterized glyphs across PTY updates and mouse drags.
                    // Bound the cache for large fonts and diverse Unicode streams.
                    if self.cache.image_cache.len() >= 512 {
                        self.cache.image_cache.clear();
                    }
                    let Some(image) = self.cache.get_image(&mut self.fonts, key) else {
                        continue;
                    };
                    let p = image.placement;
                    if p.width == 0 || p.height == 0 {
                        continue;
                    }
                    let (x, y) = match shelves.insert(p.width, p.height) {
                        Ok(pos) => pos,
                        Err(_) if placements.is_some() => continue,
                        Err(err) => return Err(err),
                    };
                    let len = ((y + p.height) * WIDTH) as usize;
                    batch.pixels.resize(len.max(batch.pixels.len()), 0);
                    for row in 0..p.height {
                        let start = ((y + row) * WIDTH + x) as usize;
                        for col in 0..p.width {
                            let i = (row * p.width + col) as usize;
                            batch.pixels[start + col as usize] = match image.content {
                                SwashContent::Mask => (image.data[i] as u32) << 24,
                                SwashContent::Color => u32::from_le_bytes(
                                    image.data[i * 4..i * 4 + 4].try_into().unwrap(),
                                ),
                                SwashContent::SubpixelMask => {
                                    let rgb = &image.data[i * 4..i * 4 + 3];
                                    (rgb.iter().map(|&v| u32::from(v)).sum::<u32>() / 3) << 24
                                }
                            };
                        }
                    }
                    let region = GlyphRegion {
                        x: x as u16,
                        y: y as u16,
                        width: p.width as u16,
                        height: p.height as u16,
                        bearing_x: p.left as i16,
                        bearing_y: p.top as i16,
                        is_color: image.content == SwashContent::Color,
                    };
                    regions.insert(key, region);
                    region
                };
                let placed = Glyph {
                    motion: GlyphMotion::default(),
                    x: padding
                        .saturating_add(physical.x)
                        .saturating_add(region.bearing_x.into()),
                    y: padding
                        .saturating_add(physical.y)
                        .saturating_sub(region.bearing_y.into()),
                    region,
                    tint: None,
                    solid: false,
                    material: false,
                    radius: 0,
                    alpha: 255,
                };
                if let Some(lines) = placements {
                    if let Some(cells) = lines.get(run.line_i) {
                        batch.glyphs.extend(cells.iter().map(|cell| Glyph {
                            x: placed.x + cell.x,
                            y: placed.y + cell.y,
                            tint: cell.tint,
                            motion: cell.motion,
                            ..placed
                        }));
                    }
                } else {
                    batch.glyphs.push(placed);
                }
            }
        }
        Ok(batch)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn widgets_invalidate_cached_uploads() {
        let mut batch = TextBatch {
            revision: OnceLock::new(),
            glyphs: Vec::new(),
            pixels: Vec::new(),
        };
        let first = batch.revision();
        assert_eq!(first, batch.revision());
        batch.rectangle(0, 0, 2, 16, None);
        assert_ne!(batch.revision(), first);
        let second = batch.revision();
        batch.backgrounds(|b| b.rectangle(0, 0, 16, 16, Some([0, 0, 0])));
        assert_ne!(batch.revision(), second);
    }

    #[test]
    fn shelves_wrap_after_tallest_glyph() {
        let mut s = Shelves::default();
        assert_eq!(s.insert(10, 20).unwrap(), (0, 0));
        assert_eq!(s.insert(WIDTH - 10, 10).unwrap(), (10, 0));
        assert_eq!(s.insert(WIDTH, HEIGHT - 20).unwrap(), (0, 20));
        assert!(matches!(s.insert(1, 1), Err(AtlasError::Full)));
    }

    #[test]
    fn oversized_glyph_is_rejected() {
        let mut s = Shelves::default();
        assert!(s.insert(WIDTH + 1, 1).is_err());
        assert!(s.insert(1, HEIGHT + 1).is_err());
    }

    #[test]
    fn repeated_lines_share_pixels_and_scale() {
        let mut engine = TextEngine::default();
        if engine.fonts.db().faces().next().is_none() {
            return;
        }
        let batch = engine.layout("A\nA", "monospace", 16.0, 5).unwrap();
        assert_eq!(batch.glyphs().len(), 2);
        let [a, b] = [batch.glyphs()[0], batch.glyphs()[1]];
        assert_eq!(a.region, b.region);
        assert_eq!(a.x, b.x);
        assert!(b.y > a.y);
        assert!(batch.pixels().iter().any(|&p| p >> 24 != 0));
        let large = engine.layout("A", "monospace", 32.0, 5).unwrap();
        assert!(large.glyphs()[0].region.height > a.region.height);
    }
}

use std::collections::HashMap;
use std::fs;
use fontdue::{Font, FontSettings};
use crate::settings::AppSettings;
use crate::sim;
use crate::types::{
    pal, AgentKind, Building, BuildingKind, BuildingTier, Camera, Color, EclipsePhase, Pos, Rect,
    Selection, ShuttleKind, StormKind, StormPhase, Tool, VisualEffect, World, LINK_RADIUS,
};

struct RasterGlyph {
    width: usize,
    height: usize,
    xmin: i32,
    ymin: i32,
    advance: f32,
    bitmap: Vec<u8>,
}

pub struct Renderer {
    width: usize,
    height: usize,
    pixels: Vec<u32>,
    fonts: Vec<Font>,
    glyph_cache: HashMap<(char, u16), RasterGlyph>,
    color_lut: [u8; 256],
    use_color_lut: bool,
}

impl Renderer {
    pub fn new() -> Self {
        let fonts = load_system_fonts();
        let mut identity = [0u8; 256];
        for (i, slot) in identity.iter_mut().enumerate() {
            *slot = i as u8;
        }
        Self {
            width: 0,
            height: 0,
            pixels: Vec::new(),
            fonts,
            glyph_cache: HashMap::with_capacity(1024),
            color_lut: identity,
            use_color_lut: false,
        }
    }

    pub fn set_color_settings(&mut self, settings: &AppSettings) {
        self.use_color_lut = !settings.is_identity_color();
        self.color_lut = settings.build_color_lut();
    }

    pub fn width(&self) -> i32 {
        self.width as i32
    }

    pub fn height(&self) -> i32 {
        self.height as i32
    }

    pub fn begin_frame(&mut self, w: u32, h: u32) {
        let uw = w as usize;
        let uh = h as usize;
        if self.width != uw || self.height != uh {
            self.width = uw;
            self.height = uh;
            self.pixels.resize(uw * uh, pal::BG_VOID.to_u32());
        }
        self.pixels.fill(pal::BG_VOID.to_u32());
    }

    pub fn present_to(&self, dst: &mut [u32]) {
        let len = self.pixels.len().min(dst.len());
        if !self.use_color_lut {
            dst[..len].copy_from_slice(&self.pixels[..len]);
            return;
        }
        let lut = &self.color_lut;
        for (out, &px) in dst[..len].iter_mut().zip(self.pixels[..len].iter()) {
            let r = lut[((px >> 16) & 0xFF) as usize] as u32;
            let g = lut[((px >> 8) & 0xFF) as usize] as u32;
            let b = lut[(px & 0xFF) as usize] as u32;
            *out = (r << 16) | (g << 8) | b;
        }
    }

    #[inline]
    pub fn blend_pixel(&mut self, x: i32, y: i32, color: Color, alpha: u8) {
        if alpha == 0 {
            return;
        }
        if x < 0 || y < 0 || (x as usize) >= self.width || (y as usize) >= self.height {
            return;
        }
        let idx = (y as usize) * self.width + (x as usize);
        if alpha == 255 {
            self.pixels[idx] = color.to_u32();
            return;
        }
        let dst = self.pixels[idx];
        let a = (alpha as u32) + ((alpha as u32) >> 7); // 0..=256
        let inv = 256 - a;
        let r = ((color.r as u32) * a + ((dst >> 16) & 0xFF) * inv) >> 8;
        let g = ((color.g as u32) * a + ((dst >> 8) & 0xFF) * inv) >> 8;
        let b = ((color.b as u32) * a + (dst & 0xFF) * inv) >> 8;
        self.pixels[idx] = (r << 16) | (g << 8) | b;
    }

    pub fn fill_rect(&mut self, rect: Rect, color: Color) {
        let x0 = rect.x.max(0);
        let y0 = rect.y.max(0);
        let x1 = (rect.x + rect.w).min(self.width as i32);
        let y1 = (rect.y + rect.h).min(self.height as i32);
        if x0 >= x1 || y0 >= y1 {
            return;
        }
        let col = color.to_u32();
        for y in y0..y1 {
            let row = (y as usize) * self.width;
            self.pixels[row + (x0 as usize)..row + (x1 as usize)].fill(col);
        }
    }

    /// Fast row-slice alpha fill (no per-pixel bounds checks or division).
    pub fn fill_rect_alpha(&mut self, rect: Rect, color: Color, alpha: f32) {
        let a_u8 = (alpha.clamp(0.0, 1.0) * 255.0).round() as u8;
        if a_u8 == 0 {
            return;
        }
        if a_u8 == 255 {
            self.fill_rect(rect, color);
            return;
        }
        let x0 = rect.x.max(0) as usize;
        let y0 = rect.y.max(0) as usize;
        let x1 = (rect.x + rect.w).min(self.width as i32).max(0) as usize;
        let y1 = (rect.y + rect.h).min(self.height as i32).max(0) as usize;
        if x0 >= x1 || y0 >= y1 {
            return;
        }
        let a = (a_u8 as u32) + ((a_u8 as u32) >> 7); // 1..=256
        let inv = 256 - a;
        let sr = (color.r as u32) * a;
        let sg = (color.g as u32) * a;
        let sb = (color.b as u32) * a;
        let stride = self.width;
        for y in y0..y1 {
            let row_slice = &mut self.pixels[y * stride + x0..y * stride + x1];
            for px in row_slice.iter_mut() {
                let dst = *px;
                let r = (sr + ((dst >> 16) & 0xFF) * inv) >> 8;
                let g = (sg + ((dst >> 8) & 0xFF) * inv) >> 8;
                let b = (sb + (dst & 0xFF) * inv) >> 8;
                *px = (r << 16) | (g << 8) | b;
            }
        }
    }

    pub fn stroke_rect(&mut self, rect: Rect, color: Color) {
        if rect.w <= 0 || rect.h <= 0 {
            return;
        }
        self.fill_rect(Rect::new(rect.x, rect.y, rect.w, 1), color);
        self.fill_rect(Rect::new(rect.x, rect.y + rect.h - 1, rect.w, 1), color);
        self.fill_rect(Rect::new(rect.x, rect.y, 1, rect.h), color);
        self.fill_rect(Rect::new(rect.x + rect.w - 1, rect.y, 1, rect.h), color);
    }

    pub fn draw_hline(&mut self, x: i32, y: i32, w: i32, color: Color) {
        self.fill_rect(Rect::new(x, y, w, 1), color);
    }

    pub fn draw_line(
        &mut self,
        mut x0: i32,
        mut y0: i32,
        x1: i32,
        y1: i32,
        color: Color,
        alpha: u8,
    ) {
        let dx = (x1 - x0).abs();
        let sx = if x0 < x1 { 1 } else { -1 };
        let dy = -(y1 - y0).abs();
        let sy = if y0 < y1 { 1 } else { -1 };
        let mut err = dx + dy;
        let mut steps = 0;
        let max_steps = (dx - dy).max(1) + 4;
        loop {
            self.blend_pixel(x0, y0, color, alpha);
            if x0 == x1 && y0 == y1 {
                break;
            }
            steps += 1;
            if steps > max_steps {
                break;
            }
            let e2 = 2 * err;
            if e2 >= dy {
                err += dy;
                x0 += sx;
            }
            if e2 <= dx {
                err += dx;
                y0 += sy;
            }
        }
    }

    fn ensure_glyph(&mut self, ch: char, size: u16) {
        let key = (ch, size);
        if self.glyph_cache.contains_key(&key) {
            return;
        }
        if self.glyph_cache.len() > 8192 {
            self.glyph_cache.clear();
        }
        let font_idx = self
            .fonts
            .iter()
            .position(|f| f.lookup_glyph_index(ch) != 0)
            .or_else(|| if self.fonts.is_empty() { None } else { Some(0) });
        if let Some(idx) = font_idx {
            let (metrics, bitmap) = self.fonts[idx].rasterize(ch, size as f32);
            self.glyph_cache.insert(
                key,
                RasterGlyph {
                    width: metrics.width,
                    height: metrics.height,
                    xmin: metrics.xmin,
                    ymin: metrics.ymin,
                    advance: metrics.advance_width,
                    bitmap,
                },
            );
        }
    }

    fn ascent_for(&self, size: u16) -> i32 {
        if let Some(f) = self.fonts.first() {
            if let Some(m) = f.horizontal_line_metrics(size as f32) {
                return m.ascent.round() as i32;
            }
        }
        ((size as f32) * 0.8).round() as i32
    }

    pub fn measure_text(&mut self, text: &str, size: u16) -> i32 {
        if self.fonts.is_empty() {
            return (text.chars().count() as i32) * ((size as i32 * 6) / 10).max(5);
        }
        let mut total = 0.0f32;
        for ch in text.chars() {
            self.ensure_glyph(ch, size);
            if let Some(g) = self.glyph_cache.get(&(ch, size)) {
                total += g.advance;
            } else {
                total += (size as f32) * 0.6;
            }
        }
        total.ceil() as i32
    }

    pub fn draw_text(&mut self, x: i32, y: i32, text: &str, size: u16, color: Color) {
        self.draw_text_bounded(x, y, self.width as i32, text, size, color);
    }

    pub fn draw_text_clipped(
        &mut self,
        x: i32,
        y: i32,
        max_w: i32,
        text: &str,
        size: u16,
        color: Color,
    ) {
        if max_w <= 2 || text.is_empty() || self.fonts.is_empty() {
            return;
        }
        let full_w = self.measure_text(text, size);
        if full_w <= max_w {
            self.draw_text_bounded(x, y, x + max_w, text, size, color);
            return;
        }
        let ell_w = self.measure_text("…", size);
        let budget = (max_w - ell_w).max(0);
        let mut acc = String::new();
        let mut used = 0.0f32;
        for ch in text.chars() {
            self.ensure_glyph(ch, size);
            let adv = self
                .glyph_cache
                .get(&(ch, size))
                .map(|g| g.advance)
                .unwrap_or((size as f32) * 0.6);
            if (used + adv).ceil() as i32 > budget {
                break;
            }
            used += adv;
            acc.push(ch);
        }
        if ell_w <= max_w {
            acc.push('…');
        }
        self.draw_text_bounded(x, y, x + max_w, &acc, size, color);
    }

    /// Zero-allocation text rendering (borrows cached glyph bitmaps directly without cloning).
    fn draw_text_bounded(
        &mut self,
        x: i32,
        y: i32,
        clip_right: i32,
        text: &str,
        size: u16,
        color: Color,
    ) {
        if self.fonts.is_empty() {
            return;
        }
        let baseline = y + self.ascent_for(size);
        let mut pen_x = x as f32;
        let max_x = clip_right.min(self.width as i32);
        let fb_w = self.width;
        let fb_h = self.height;

        for ch in text.chars() {
            self.ensure_glyph(ch, size);
            if let Some(g) = self.glyph_cache.get(&(ch, size)) {
                let gx = pen_x.round() as i32 + g.xmin;
                if gx >= max_x {
                    break;
                }
                let gy = baseline - g.ymin - g.height as i32;
                if g.width > 0 && g.height > 0 {
                    blit_bitmap_into(
                        &mut self.pixels,
                        fb_w,
                        fb_h,
                        gx,
                        gy,
                        g.width,
                        g.height,
                        max_x,
                        &g.bitmap,
                        color,
                    );
                }
                pen_x += g.advance;
            } else {
                pen_x += (size as f32) * 0.6;
            }
        }
    }

    pub fn draw_text_centered(&mut self, rect: Rect, text: &str, size: u16, color: Color) {
        let max_w = (rect.w - 6).max(2);
        let tw = self.measure_text(text, size);
        let ty = rect.y + (rect.h - size as i32) / 2;
        if tw <= max_w {
            let tx = rect.x + (rect.w - tw) / 2;
            self.draw_text_bounded(tx, ty, rect.x + rect.w - 2, text, size, color);
        } else {
            self.draw_text_clipped(rect.x + 3, ty, max_w, text, size, color);
        }
    }

    /// Zero-allocation centered single-glyph rendering.
    pub fn draw_glyph_centered(&mut self, cx: i32, cy: i32, ch: char, size: u16, color: Color) {
        if ch == ' ' || self.fonts.is_empty() {
            return;
        }
        self.ensure_glyph(ch, size);
        let fb_w = self.width;
        let fb_h = self.height;
        if let Some(g) = self.glyph_cache.get(&(ch, size)) {
            if g.width == 0 || g.height == 0 {
                return;
            }
            let gx = cx - (g.width as i32) / 2;
            let gy = cy - (g.height as i32) / 2;
            blit_bitmap_into(
                &mut self.pixels,
                fb_w,
                fb_h,
                gx,
                gy,
                g.width,
                g.height,
                fb_w as i32,
                &g.bitmap,
                color,
            );
        }
    }

    pub fn render_world(
        &mut self,
        world: &World,
        camera: Camera,
        hover_tile: Option<Pos>,
        tool: Tool,
        selection: Selection,
    ) {
        if self.width == 0 || self.height == 0 {
            return;
        }
        let vw = self.width as i32;
        let vh = self.height as i32;
        let tile_px = camera.tile_px();
        let tile_i = tile_px as i32;
        let glyph_sz = (tile_px * 0.84).round().clamp(8.0, 48.0) as u16;
        let small_sz = (tile_px * 0.62).round().clamp(7.0, 32.0) as u16;

        let (wx0, wy0) = camera.screen_to_world(0.0, 0.0, vw, vh);
        let (wx1, wy1) = camera.screen_to_world(vw as f32, vh as f32, vw, vh);
        let min_x = wx0.floor() as i32 - 1;
        let min_y = wy0.floor() as i32 - 1;
        let max_x = wx1.ceil() as i32 + 1;
        let max_y = wy1.ceil() as i32 + 1;

        let light_mul = 0.42 + 0.58 * world.env.ambient_light();

        // 1) Base terrain pass
        for ty in min_y..=max_y {
            for tx in min_x..=max_x {
                let pos = Pos::new(tx, ty);
                if !world.in_bounds(pos) {
                    continue;
                }
                let tile = world.tile_at(pos);
                let (sx_f, sy_f) = camera.world_to_screen(tx as f32, ty as f32, vw, vh);
                let sx = sx_f.floor() as i32;
                let sy = sy_f.floor() as i32;
                let (fg_raw, bg_raw) = tile.terrain.colors();
                let fg = fg_raw.dim(light_mul);
                let bg = bg_raw.dim(light_mul);
                self.fill_rect(Rect::new(sx, sy, tile_i, tile_i), bg);
                if tile.building_id.is_none() {
                    let ch = tile.terrain.glyph(tx, ty);
                    if ch != ' ' {
                        self.draw_glyph_centered(sx + tile_i / 2, sy + tile_i / 2, ch, glyph_sz, fg);
                    }
                }
            }
        }

        // 2) Automatic utility link lines (Mode 1n only; 2n/2i/3n use Connector Cables)
        if !world.config.uses_manual_cables() {
            for &(a_id, b_id) in &world.links {
                let (Some(a), Some(b)) = (world.building(a_id), world.building(b_id)) else {
                    continue;
                };
                let (ax, ay) = a.center_f32();
                let (bx, by) = b.center_f32();
                let (sx0, sy0) = camera.world_to_screen(ax, ay, vw, vh);
                let (sx1, sy1) = camera.world_to_screen(bx, by, vw, vh);
                let col = if a.built && b.built {
                    if a.powered && b.powered {
                        Color::rgb(68, 178, 224)
                    } else {
                        Color::rgb(168, 92, 72)
                    }
                } else {
                    pal::BLUEPRINT
                };
                self.draw_line(
                    sx0.round() as i32,
                    sy0.round() as i32,
                    sx1.round() as i32,
                    sy1.round() as i32,
                    col,
                    95,
                );
            }
        }

        // 3) Buildings pass
        for b in &world.buildings {
            let (bw, bh) = b.size();
            if b.origin.x + bw - 1 < min_x
                || b.origin.x > max_x
                || b.origin.y + bh - 1 < min_y
                || b.origin.y > max_y
            {
                continue;
            }
            self.render_building(world, b, camera, vw, vh, tile_i, glyph_sz, small_sz);
        }

        // 4) Docked Visitor / Trader / Distress Shuttles on Landing Pads
        for s in &world.shuttles {
            let Some(pad) = world.building(s.pad_id) else {
                continue;
            };
            let (cx, cy) = pad.center_f32();
            let (sx_f, sy_f) = camera.world_to_screen(cx, cy, vw, vh);
            let sx = sx_f.round() as i32;
            let sy = sy_f.round() as i32;
            let scale = if s.large { 3 } else { 2 };
            let sw = (tile_i * scale).max(18);
            let sh = (tile_i * scale).max(18);
            let rect = Rect::new(sx - sw / 2, sy - sh / 2, sw, sh);
            let (col, glyph) = match s.kind {
                ShuttleKind::Trader => (Color::rgb(248, 212, 82), '¢'),
                ShuttleKind::DistressAid => (pal::GOOD, '+'),
                ShuttleKind::Tourist => (Color::rgb(162, 232, 216), '▲'),
                ShuttleKind::Colonist => (Color::rgb(214, 232, 248), '▲'),
            };
            self.fill_rect_alpha(rect, Color::rgb(28, 36, 48), 0.92);
            self.stroke_rect(rect, col);
            self.draw_glyph_centered(sx, sy, glyph, glyph_sz, col);
        }

        // 5) Interior Components pass
        for c in &world.components {
            if c.pos.x < min_x || c.pos.x > max_x || c.pos.y < min_y || c.pos.y > max_y {
                continue;
            }
            let (sx_f, sy_f) = camera.world_to_screen(c.pos.x as f32, c.pos.y as f32, vw, vh);
            let sx = sx_f.floor() as i32;
            let sy = sy_f.floor() as i32;
            if c.built {
                let dim = if c.priority == 0 { 0.4 } else { 1.0 };
                let bg = c.kind.color().dim(0.22 * dim);
                self.fill_rect(
                    Rect::new(sx + 1, sy + 1, (tile_i - 2).max(1), (tile_i - 2).max(1)),
                    bg,
                );
                self.draw_glyph_centered(
                    sx + tile_i / 2,
                    sy + tile_i / 2,
                    c.kind.glyph(),
                    glyph_sz,
                    c.kind.color().dim(dim),
                );
                if c.work_progress > 0.01 {
                    let frac = (c.work_progress / c.kind.work_time()).clamp(0.0, 1.0);
                    let bar_w = ((tile_i - 4).max(2) as f32 * frac).round() as i32;
                    self.fill_rect(Rect::new(sx + 2, sy + tile_i - 3, tile_i - 4, 2), pal::UI_BG);
                    self.fill_rect(Rect::new(sx + 2, sy + tile_i - 3, bar_w, 2), pal::GOOD);
                }
            } else {
                self.fill_rect_alpha(
                    Rect::new(sx + 1, sy + 1, (tile_i - 2).max(1), (tile_i - 2).max(1)),
                    pal::BLUEPRINT,
                    0.22,
                );
                self.draw_glyph_centered(
                    sx + tile_i / 2,
                    sy + tile_i / 2,
                    c.kind.glyph(),
                    glyph_sz,
                    pal::BLUEPRINT,
                );
                let frac = (c.build_progress / c.kind.build_work()).clamp(0.0, 1.0);
                if frac > 0.01 {
                    let bar_w = ((tile_i - 4).max(2) as f32 * frac).round() as i32;
                    self.fill_rect(Rect::new(sx + 2, sy + tile_i - 3, bar_w, 2), pal::UI_ACCENT);
                }
            }
        }

        // 6) Ground Items pass
        for item in &world.items {
            if item.carried_by.is_some() {
                continue;
            }
            if item.pos.x < min_x || item.pos.x > max_x || item.pos.y < min_y || item.pos.y > max_y
            {
                continue;
            }
            let (sx_f, sy_f) = camera.world_to_screen(item.pos.x as f32, item.pos.y as f32, vw, vh);
            let sx = sx_f.floor() as i32;
            let sy = sy_f.floor() as i32;
            let has_comp = world.tile_at(item.pos).component_id.is_some();
            let (cx, cy, sz) = if has_comp {
                (sx + tile_i * 3 / 4, sy + tile_i / 4, small_sz)
            } else {
                (sx + tile_i / 2, sy + tile_i / 2, glyph_sz)
            };
            let dur_frac = (item.durability / item.max_durability.max(1.0)).clamp(0.0, 1.0);
            let col = if dur_frac < 0.25 {
                item.kind.color().blend(pal::DANGER, 0.45)
            } else {
                item.kind.color()
            };
            self.draw_glyph_centered(cx, cy, item.kind.glyph(), sz, col);
            if !item.is_primary && dur_frac < 0.65 && !has_comp {
                let bw = ((tile_i - 4).max(2) as f32 * dur_frac).round() as i32;
                let bar_col = if dur_frac < 0.25 { pal::DANGER } else { pal::WARN };
                self.fill_rect(Rect::new(sx + 2, sy + tile_i - 2, bw.max(1), 2), bar_col);
            }
        }

        // 7) Colonists, Bots, Tourists, Distress Guests & Intruders pass
        for agent in &world.agents {
            if agent.inside_mine.is_some() {
                continue;
            }
            if agent.pos.x < min_x - 1
                || agent.pos.x > max_x + 1
                || agent.pos.y < min_y - 1
                || agent.pos.y > max_y + 1
            {
                continue;
            }
            let (sx_f, sy_f) = camera.world_to_screen(agent.render_x, agent.render_y, vw, vh);
            let sx = sx_f.floor() as i32;
            let sy = sy_f.floor() as i32;
            let pad = (tile_i / 8).max(1);
            let box_rect = Rect::new(
                sx + pad,
                sy + pad,
                (tile_i - pad * 2).max(4),
                (tile_i - pad * 2).max(4),
            );
            let is_revealed_hostile = agent.hostile && !agent.disguised;
            let looks_like_tourist = agent.is_tourist || (agent.hostile && agent.disguised);
            let bg_col = if agent.downed {
                Color::rgb(78, 18, 22)
            } else if is_revealed_hostile {
                Color::rgb(64, 14, 14)
            } else {
                Color::rgb(12, 16, 22)
            };
            self.fill_rect_alpha(box_rect, bg_col, 0.84);
            let glyph_col = if agent.downed {
                pal::DANGER
            } else if is_revealed_hostile {
                pal::DANGER
            } else if looks_like_tourist {
                Color::rgb(162, 232, 216)
            } else if agent.is_distress_guest {
                Color::rgb(246, 222, 132)
            } else {
                agent.kind.color()
            };
            let glyph = if agent.downed {
                if agent.carried_by_rescue {
                    '╪'
                } else {
                    '×'
                }
            } else if is_revealed_hostile {
                '☻'
            } else {
                agent.kind.glyph()
            };

            if agent.downed {
                let blink = ((world.sim_time * 6.0) as i32) % 2 == 0;
                self.stroke_rect(box_rect, if blink { pal::DANGER } else { pal::WARN });
            } else if is_revealed_hostile {
                self.stroke_rect(box_rect, pal::DANGER);
            } else if agent.in_suit {
                self.stroke_rect(box_rect, Color::rgb(220, 232, 245));
            } else if matches!(agent.kind, AgentKind::Bot(_)) {
                self.stroke_rect(box_rect, agent.kind.color().dim(0.65));
            } else if looks_like_tourist || agent.is_distress_guest {
                self.stroke_rect(box_rect, glyph_col.dim(0.65));
            }

            self.draw_glyph_centered(sx + tile_i / 2, sy + tile_i / 2, glyph, glyph_sz, glyph_col);

            if agent.airlock_timer > 0.01 {
                let frac = (1.0 - agent.airlock_timer / crate::types::AIRLOCK_CYCLE_SECS)
                    .clamp(0.0, 1.0);
                let bw = ((tile_i - 4).max(2) as f32 * frac).round() as i32;
                self.fill_rect(Rect::new(sx + 2, sy + tile_i - 3, bw.max(1), 2), pal::UI_ACCENT);
            }

            if agent.armed && !agent.disguised {
                self.draw_glyph_centered(
                    sx + pad + 3,
                    sy + tile_i - pad - 3,
                    '⌐',
                    small_sz.max(8),
                    if is_revealed_hostile {
                        pal::DANGER
                    } else {
                        pal::WARN
                    },
                );
            }

            if let Some(item_id) = agent.carrying {
                if let Some(item) = world.item(item_id) {
                    self.draw_glyph_centered(
                        sx + tile_i - pad - 2,
                        sy + pad + 3,
                        item.kind.glyph(),
                        small_sz.max(8),
                        item.kind.color(),
                    );
                }
            }

            if agent.infected && !agent.disguised {
                let pulse = ((world.sim_time * 5.0) as i32) % 2 == 0;
                let col = if pulse {
                    Color::rgb(138, 255, 86)
                } else {
                    Color::rgb(62, 168, 52)
                };
                self.fill_rect(Rect::new(sx + 1, sy - 2, 5, 5), col);
            }

            let distressed = if agent.kind.is_human() && !agent.hostile {
                agent.downed
                    || agent.oxygen < 45.0
                    || agent.health < 55.0
                    || agent.nutrition < 20.0
                    || agent.hydration < 20.0
            } else if agent.kind.is_bot() {
                agent.integrity < 30.0
            } else {
                false
            };
            if distressed {
                let blink = ((world.sim_time * 4.0) as i32) % 2 == 0;
                let col = if blink { pal::DANGER } else { pal::WARN };
                self.fill_rect(Rect::new(sx + tile_i / 2 - 2, sy - 3, 4, 4), col);
            }
        }

        // 8) Incoming detected Meteor target reticles
        for m in &world.meteors {
            if !m.detected {
                continue;
            }
            let (sx_f, sy_f) =
                camera.world_to_screen(m.target.x as f32 + 0.5, m.target.y as f32 + 0.5, vw, vh);
            let cx = sx_f.round() as i32;
            let cy = sy_f.round() as i32;
            let frac = (m.time_to_impact / m.max_time.max(0.1)).clamp(0.0, 1.0);
            let rad = ((tile_px * (0.7 + 1.8 * frac)).round() as i32).max(6);
            let col = if ((world.sim_time * 8.0) as i32) % 2 == 0 {
                pal::DANGER
            } else {
                pal::WARN
            };
            self.stroke_rect(Rect::new(cx - rad, cy - rad, rad * 2, rad * 2), col);
            self.draw_glyph_centered(cx, cy, '☄', glyph_sz, col);
        }

        // 9) Active Visual Effects
        for fx in &world.effects {
            match *fx {
                VisualEffect::LaserBeam { from, to, .. } => {
                    let (x0, y0) = camera.world_to_screen(from.0, from.1, vw, vh);
                    let (x1, y1) = camera.world_to_screen(to.0, to.1, vw, vh);
                    let col = Color::rgb(98, 244, 255);
                    self.draw_line(
                        x0.round() as i32,
                        y0.round() as i32,
                        x1.round() as i32,
                        y1.round() as i32,
                        col,
                        245,
                    );
                    self.draw_line(
                        x0.round() as i32 + 1,
                        y0.round() as i32,
                        x1.round() as i32 + 1,
                        y1.round() as i32,
                        Color::rgb(230, 252, 255),
                        190,
                    );
                }
                VisualEffect::LightningBolt {
                    target, captured, ..
                } => {
                    let (tx, ty) = camera.world_to_screen(target.0, target.1, vw, vh);
                    let ix = tx.round() as i32;
                    let iy = ty.round() as i32;
                    let col = if captured {
                        Color::rgb(112, 234, 255)
                    } else {
                        Color::rgb(255, 242, 132)
                    };
                    let mid_x = ix + (((world.sim_time * 100.0) as i32 % 19) - 9);
                    let mid_y = iy / 2;
                    self.draw_line(ix - 8, 0, mid_x, mid_y, col, 240);
                    self.draw_line(mid_x, mid_y, ix, iy, col, 255);
                    self.draw_line(mid_x + 1, mid_y, ix + 1, iy, Color::rgb(255, 255, 255), 210);
                    self.fill_rect_alpha(Rect::new(ix - 10, iy - 10, 20, 20), col, 0.38);
                }
                VisualEffect::MeteorImpact {
                    pos, intercepted, ..
                } => {
                    let (cx, cy) = camera.world_to_screen(pos.0, pos.1, vw, vh);
                    let rad = (tile_i * 2).max(16);
                    let col = if intercepted {
                        Color::rgb(112, 234, 255)
                    } else {
                        Color::rgb(255, 118, 62)
                    };
                    self.fill_rect_alpha(
                        Rect::new(cx as i32 - rad / 2, cy as i32 - rad / 2, rad, rad),
                        col,
                        0.45,
                    );
                    self.stroke_rect(
                        Rect::new(cx as i32 - rad / 2, cy as i32 - rad / 2, rad, rad),
                        col,
                    );
                }
                VisualEffect::GunShot { from, to, .. } => {
                    let (x0, y0) = camera.world_to_screen(from.0, from.1, vw, vh);
                    let (x1, y1) = camera.world_to_screen(to.0, to.1, vw, vh);
                    self.draw_line(
                        x0.round() as i32,
                        y0.round() as i32,
                        x1.round() as i32,
                        y1.round() as i32,
                        pal::WARN,
                        235,
                    );
                }
                VisualEffect::FieldHeal { pos, .. } => {
                    let (cx, cy) = camera.world_to_screen(pos.0, pos.1, vw, vh);
                    self.draw_glyph_centered(cx as i32, cy as i32 - 8, '+', glyph_sz, pal::GOOD);
                }
            }
        }

        // 10) Atmospheric Storm & Eclipse overlays
        if let StormPhase::Active {
            kind, intensity, ..
        } = world.env.storm_phase
        {
            let (tint, alpha) = match kind {
                StormKind::Dust => (Color::rgb(174, 108, 52), 0.14 + 0.16 * intensity),
                StormKind::Electric => (Color::rgb(52, 86, 138), 0.14 + 0.14 * intensity),
            };
            self.fill_rect_alpha(Rect::new(0, 0, vw, vh), tint, alpha);
            let streak_col = match kind {
                StormKind::Dust => Color::rgb(228, 172, 108),
                StormKind::Electric => Color::rgb(154, 206, 255),
            };
            let phase = (world.sim_time * 420.0) as i32;
            for i in 0..22 {
                let sx = ((i * 197 + phase) % (vw + 120)) - 60;
                let sy = ((i * 131 + (phase / 4)) % (vh + 60)) - 30;
                self.draw_line(sx, sy, sx + 38, sy + 9, streak_col, 95);
            }
        } else if matches!(world.env.eclipse_phase, EclipsePhase::Active { .. }) {
            self.fill_rect_alpha(Rect::new(0, 0, vw, vh), Color::rgb(14, 10, 32), 0.24);
        }

        // 11) Selection highlight (with defense radius preview for selected Laser or Bolt Rod)
        match selection {
            Selection::Building(id) => {
                if let Some(b) = world.building(id) {
                    let (bw, bh) = b.size();
                    let (sx_f, sy_f) =
                        camera.world_to_screen(b.origin.x as f32, b.origin.y as f32, vw, vh);
                    let r = Rect::new(
                        sx_f.floor() as i32 - 1,
                        sy_f.floor() as i32 - 1,
                        bw * tile_i + 2,
                        bh * tile_i + 2,
                    );
                    self.stroke_rect(r, pal::UI_ACCENT);
                    self.stroke_rect(
                        Rect::new(r.x - 1, r.y - 1, r.w + 2, r.h + 2),
                        pal::UI_ACCENT.dim(0.6),
                    );
                    if matches!(b.kind, BuildingKind::Laser | BuildingKind::LightningRod) {
                        let (cx, cy) = b.center_f32();
                        let (scx, scy) = camera.world_to_screen(cx, cy, vw, vh);
                        let rad_tiles = if b.kind == BuildingKind::Laser {
                            crate::types::LASER_DEFENSE_RADIUS
                        } else {
                            14.5
                        };
                        let rad_px = (rad_tiles * tile_px).round() as i32;
                        self.stroke_rect(
                            Rect::new(
                                scx.round() as i32 - rad_px,
                                scy.round() as i32 - rad_px,
                                rad_px * 2,
                                rad_px * 2,
                            ),
                            b.kind.accent_color().dim(0.55),
                        );
                    }
                }
            }
            Selection::Component(id) => {
                if let Some(c) = world.component(id) {
                    let (sx_f, sy_f) =
                        camera.world_to_screen(c.pos.x as f32, c.pos.y as f32, vw, vh);
                    let r = Rect::new(
                        sx_f.floor() as i32 - 1,
                        sy_f.floor() as i32 - 1,
                        tile_i + 2,
                        tile_i + 2,
                    );
                    self.stroke_rect(r, pal::UI_ACCENT);
                }
            }
            Selection::Agent(id) => {
                if let Some(a) = world.agent(id) {
                    if let Some(mid) = a.inside_mine {
                        if let Some(b) = world.building(mid) {
                            let (bw, bh) = b.size();
                            let (sx_f, sy_f) = camera.world_to_screen(
                                b.origin.x as f32,
                                b.origin.y as f32,
                                vw,
                                vh,
                            );
                            let r = Rect::new(
                                sx_f.floor() as i32 - 1,
                                sy_f.floor() as i32 - 1,
                                bw * tile_i + 2,
                                bh * tile_i + 2,
                            );
                            self.stroke_rect(r, pal::GOOD);
                        }
                    } else {
                        let (sx_f, sy_f) = camera.world_to_screen(a.render_x, a.render_y, vw, vh);
                        let r = Rect::new(
                            sx_f.floor() as i32 - 1,
                            sy_f.floor() as i32 - 1,
                            tile_i + 2,
                            tile_i + 2,
                        );
                        self.stroke_rect(r, pal::GOOD);
                    }
                }
            }
            Selection::None => {}
        }

        // 12) Placement / Hover preview
        if let Some(ht) = hover_tile {
            match tool {
                Tool::Select => {
                    let (sx_f, sy_f) = camera.world_to_screen(ht.x as f32, ht.y as f32, vw, vh);
                    self.stroke_rect(
                        Rect::new(sx_f.floor() as i32, sy_f.floor() as i32, tile_i, tile_i),
                        Color::rgb(200, 215, 235),
                    );
                }
                Tool::Demolish => {
                    let (sx_f, sy_f) = camera.world_to_screen(ht.x as f32, ht.y as f32, vw, vh);
                    let r = Rect::new(sx_f.floor() as i32, sy_f.floor() as i32, tile_i, tile_i);
                    self.fill_rect_alpha(r, pal::DANGER, 0.35);
                    self.stroke_rect(r, pal::DANGER);
                }
                Tool::PlaceBuilding(kind, tier) => {
                    let origin = sim::centered_origin(kind, tier, ht);
                    let (bw, bh) = kind.tiered_size(tier);
                    let ok = sim::can_place_building(world, kind, tier, origin).is_ok();
                    let col = if ok { pal::GOOD } else { pal::DANGER };
                    let (sx_f, sy_f) =
                        camera.world_to_screen(origin.x as f32, origin.y as f32, vw, vh);
                    let r = Rect::new(
                        sx_f.floor() as i32,
                        sy_f.floor() as i32,
                        bw * tile_i,
                        bh * tile_i,
                    );
                    self.fill_rect_alpha(r, col, 0.25);
                    self.stroke_rect(r, col);
                    self.draw_glyph_centered(
                        r.x + r.w / 2,
                        r.y + r.h / 2,
                        kind.icon_glyph(),
                        glyph_sz,
                        col,
                    );
                    if matches!(kind, BuildingKind::Laser | BuildingKind::LightningRod) {
                        let rad_tiles = if kind == BuildingKind::Laser {
                            crate::types::LASER_DEFENSE_RADIUS
                        } else {
                            14.5
                        };
                        let rad_px = (rad_tiles * tile_px).round() as i32;
                        let cx = r.x + r.w / 2;
                        let cy = r.y + r.h / 2;
                        self.stroke_rect(
                            Rect::new(cx - rad_px, cy - rad_px, rad_px * 2, rad_px * 2),
                            kind.accent_color().dim(0.6),
                        );
                    }
                    if ok && !world.config.uses_manual_cables() {
                        let cx = origin.x as f32 + bw as f32 * 0.5;
                        let cy = origin.y as f32 + bh as f32 * 0.5;
                        let (psx, psy) = camera.world_to_screen(cx, cy, vw, vh);
                        for other in &world.buildings {
                            let (ox, oy) = other.center_f32();
                            let d = ((cx - ox).powi(2) + (cy - oy).powi(2)).sqrt();
                            if d <= LINK_RADIUS {
                                let (osx, osy) = camera.world_to_screen(ox, oy, vw, vh);
                                self.draw_line(
                                    psx.round() as i32,
                                    psy.round() as i32,
                                    osx.round() as i32,
                                    osy.round() as i32,
                                    pal::GOOD,
                                    135,
                                );
                            }
                        }
                    }
                }
                Tool::PlaceComponent(kind) => {
                    let ok = sim::can_place_component(world, kind, ht).is_ok();
                    let col = if ok { pal::GOOD } else { pal::DANGER };
                    let (sx_f, sy_f) = camera.world_to_screen(ht.x as f32, ht.y as f32, vw, vh);
                    let r = Rect::new(sx_f.floor() as i32, sy_f.floor() as i32, tile_i, tile_i);
                    self.fill_rect_alpha(r, col, 0.28);
                    self.stroke_rect(r, col);
                    self.draw_glyph_centered(
                        r.x + tile_i / 2,
                        r.y + tile_i / 2,
                        kind.glyph(),
                        glyph_sz,
                        col,
                    );
                }
            }
        }
    }

    #[allow(clippy::too_many_arguments)]
    fn render_building(
        &mut self,
        world: &World,
        b: &Building,
        camera: Camera,
        vw: i32,
        vh: i32,
        tile_i: i32,
        glyph_sz: u16,
        small_sz: u16,
    ) {
        let (bw, bh) = b.size();
        let (bx_f, by_f) = camera.world_to_screen(b.origin.x as f32, b.origin.y as f32, vw, vh);
        let bx = bx_f.floor() as i32;
        let by = by_f.floor() as i32;

        if !b.built {
            let full = Rect::new(bx, by, bw * tile_i, bh * tile_i);
            self.fill_rect_alpha(full, Color::rgb(18, 42, 68), 0.72);
            self.stroke_rect(full, pal::BLUEPRINT);
            for dy in 0..bh {
                for dx in 0..bw {
                    let tx = bx + dx * tile_i;
                    let ty = by + dy * tile_i;
                    let ch = if dx == bw / 2 && dy == bh / 2 {
                        b.kind.icon_glyph()
                    } else if (dx == 0 || dx == bw - 1) && (dy == 0 || dy == bh - 1) {
                        '+'
                    } else {
                        '░'
                    };
                    self.draw_glyph_centered(
                        tx + tile_i / 2,
                        ty + tile_i / 2,
                        ch,
                        glyph_sz,
                        pal::BLUEPRINT,
                    );
                }
            }
            let frac = (b.build_progress / b.build_work()).clamp(0.0, 1.0);
            let bar_total = (bw * tile_i - 6).max(4);
            let bar_fill = (bar_total as f32 * frac).round() as i32;
            self.fill_rect(
                Rect::new(bx + 3, by + bh * tile_i - 5, bar_total, 3),
                pal::UI_BG,
            );
            if bar_fill > 0 {
                self.fill_rect(
                    Rect::new(bx + 3, by + bh * tile_i - 5, bar_fill, 3),
                    pal::UI_ACCENT,
                );
            }
            return;
        }

        let op = b.is_operational();
        let accent = if op {
            b.kind.accent_color()
        } else {
            b.kind.accent_color().dim(0.45)
        };

        match b.kind {
            BuildingKind::PowerCable => {
                let ch = cable_glyph(world, b.origin);
                let col = if b.powered {
                    Color::rgb(88, 212, 248)
                } else {
                    Color::rgb(162, 120, 92)
                };
                self.fill_rect_alpha(
                    Rect::new(bx + 2, by + 2, (tile_i - 4).max(2), (tile_i - 4).max(2)),
                    Color::rgb(22, 30, 42),
                    0.55,
                );
                self.draw_glyph_centered(bx + tile_i / 2, by + tile_i / 2, ch, glyph_sz, col);
                return;
            }
            BuildingKind::ColonyShip => {
                let pb1_lander = world.config.has_pb1_lander();
                let r = Rect::new(bx, by, bw * tile_i, bh * tile_i);
                self.fill_rect(r, Color::rgb(38, 44, 56));
                self.stroke_rect(r, if pb1_lander { pal::UI_MUTED } else { accent });
                for dy in 0..bh {
                    for dx in 0..bw {
                        let tx = bx + dx * tile_i;
                        let ty = by + dy * tile_i;
                        let ch = match (dx, dy) {
                            (1, 0) => '▲',
                            (1, 1) => if pb1_lander { '▓' } else { '╬' },
                            (1, 2) => if pb1_lander { '═' } else { '▒' },
                            (0, 0) => '╔',
                            (2, 0) => '╗',
                            (0, 2) => '╚',
                            (2, 2) => '╝',
                            _ => '║',
                        };
                        let col = if !pb1_lander && dx == 1 && dy >= 1 {
                            if op { pal::GOOD } else { pal::DANGER }
                        } else if pb1_lander {
                            Color::rgb(174, 186, 202)
                        } else {
                            accent
                        };
                        self.draw_glyph_centered(
                            tx + tile_i / 2,
                            ty + tile_i / 2,
                            ch,
                            glyph_sz,
                            col,
                        );
                    }
                }
                return;
            }
            BuildingKind::Corridor => {
                let bg = if b.pressurized {
                    pal::FLOOR_INT
                } else {
                    pal::FLOOR_UNPRESS
                };
                self.fill_rect(Rect::new(bx, by, tile_i, tile_i), bg);
                let ch = corridor_glyph(world, b.origin);
                let fg = if b.powered {
                    accent
                } else {
                    pal::WALL_UNPOWERED
                };
                self.draw_glyph_centered(bx + tile_i / 2, by + tile_i / 2, ch, glyph_sz, fg);
            }
            BuildingKind::Airlock => {
                let evac = world.active_evacuation();
                let bg = if !op {
                    Color::rgb(68, 22, 24)
                } else if evac {
                    Color::rgb(64, 48, 22)
                } else {
                    Color::rgb(46, 42, 30)
                };
                self.fill_rect(Rect::new(bx, by, tile_i, tile_i), bg);
                self.stroke_rect(
                    Rect::new(bx, by, tile_i, tile_i),
                    if op { accent } else { pal::DANGER },
                );
                self.draw_glyph_centered(
                    bx + tile_i / 2,
                    by + tile_i / 2,
                    if op { '╬' } else { '×' },
                    glyph_sz,
                    if op { accent } else { pal::DANGER },
                );
            }
            BuildingKind::SolarPanel => {
                let r = Rect::new(bx, by, bw * tile_i, bh * tile_i);
                let eff = world.env.effective_solar_factor(&world.config);
                let col = accent.dim(0.35 + 0.65 * eff.clamp(0.0, 1.3));
                self.fill_rect(r, Color::rgb(20, 30, 52));
                self.stroke_rect(r, col);
                for dy in 0..bh {
                    for dx in 0..bw {
                        let tx = bx + dx * tile_i;
                        let ty = by + dy * tile_i;
                        let ch = if dx == bw / 2 && dy == bh / 2 { '⊞' } else { '▒' };
                        self.draw_glyph_centered(
                            tx + tile_i / 2,
                            ty + tile_i / 2,
                            ch,
                            glyph_sz,
                            col,
                        );
                    }
                }
            }
            BuildingKind::WindTurbine => {
                let r = Rect::new(bx, by, bw * tile_i, bh * tile_i);
                self.fill_rect(r, pal::FLOOR_EXT);
                self.stroke_rect(r, accent);
                let wf = world.env.effective_wind_factor(&world.config);
                let spin_idx = if op && wf > 0.01 {
                    let spin_rate = 2.0 + 4.5 * wf;
                    ((world.sim_time * spin_rate) as usize) % 2
                } else {
                    0
                };
                let blade = if spin_idx == 0 { '☼' } else { '×' };
                self.draw_glyph_centered(r.x + r.w / 2, r.y + r.h / 2, blade, glyph_sz, accent);
            }
            BuildingKind::LightningRod => {
                let r = Rect::new(bx, by, bw * tile_i, bh * tile_i);
                self.fill_rect(r, Color::rgb(28, 36, 48));
                self.stroke_rect(r, accent);
                self.draw_glyph_centered(r.x + r.w / 2, r.y + r.h / 2, '⚡', glyph_sz, accent);
            }
            BuildingKind::Telescope => {
                let r = Rect::new(bx, by, bw * tile_i, bh * tile_i);
                self.fill_rect(r, Color::rgb(24, 34, 46));
                self.stroke_rect(r, accent);
                for dy in 0..bh {
                    for dx in 0..bw {
                        let tx = bx + dx * tile_i;
                        let ty = by + dy * tile_i;
                        let ch = box_frame_glyph(dx, dy, bw, bh, '◎', '·');
                        self.draw_glyph_centered(
                            tx + tile_i / 2,
                            ty + tile_i / 2,
                            ch,
                            glyph_sz,
                            accent,
                        );
                    }
                }
            }
            BuildingKind::Laser => {
                let r = Rect::new(bx, by, bw * tile_i, bh * tile_i);
                self.fill_rect(r, Color::rgb(34, 26, 46));
                self.stroke_rect(r, accent);
                for dy in 0..bh {
                    for dx in 0..bw {
                        let tx = bx + dx * tile_i;
                        let ty = by + dy * tile_i;
                        let ch = if dx == bw / 2 && dy == bh / 2 {
                            '✦'
                        } else if (dx == 0 || dx == bw - 1) && (dy == 0 || dy == bh - 1) {
                            '▓'
                        } else {
                            '╬'
                        };
                        self.draw_glyph_centered(
                            tx + tile_i / 2,
                            ty + tile_i / 2,
                            ch,
                            glyph_sz,
                            accent,
                        );
                    }
                }
            }
            BuildingKind::LandingPad | BuildingKind::LargeLandingPad => {
                let r = Rect::new(bx, by, bw * tile_i, bh * tile_i);
                let bg = if b.kind == BuildingKind::LargeLandingPad {
                    Color::rgb(36, 42, 52)
                } else {
                    Color::rgb(34, 38, 44)
                };
                self.fill_rect(r, bg);
                self.stroke_rect(r, accent);
                for dy in 0..bh {
                    for dx in 0..bw {
                        let tx = bx + dx * tile_i;
                        let ty = by + dy * tile_i;
                        let ch = if (dx == 0 || dx == bw - 1) && (dy == 0 || dy == bh - 1) {
                            '▪'
                        } else if dx == 0 || dx == bw - 1 || dy == 0 || dy == bh - 1 {
                            '·'
                        } else {
                            ' '
                        };
                        if ch != ' ' {
                            self.draw_glyph_centered(
                                tx + tile_i / 2,
                                ty + tile_i / 2,
                                ch,
                                glyph_sz,
                                accent.dim(0.75),
                            );
                        }
                    }
                }
                let pad_mark = if b.kind == BuildingKind::LargeLandingPad {
                    '★'
                } else {
                    'H'
                };
                self.draw_glyph_centered(
                    r.x + r.w / 2,
                    r.y + r.h / 2,
                    pad_mark,
                    glyph_sz,
                    accent.dim(0.7),
                );
            }
            BuildingKind::WaterExtractor => {
                let r = Rect::new(bx, by, bw * tile_i, bh * tile_i);
                self.fill_rect(r, Color::rgb(20, 40, 52));
                self.stroke_rect(r, accent);
                for dy in 0..bh {
                    for dx in 0..bw {
                        let tx = bx + dx * tile_i;
                        let ty = by + dy * tile_i;
                        let ch = box_frame_glyph(dx, dy, bw, bh, '≈', '~');
                        self.draw_glyph_centered(
                            tx + tile_i / 2,
                            ty + tile_i / 2,
                            ch,
                            glyph_sz,
                            accent,
                        );
                    }
                }
            }
            BuildingKind::WaterStorage => {
                let r = Rect::new(bx, by, bw * tile_i, bh * tile_i);
                self.fill_rect(r, Color::rgb(18, 30, 46));
                self.stroke_rect(r, accent);
                let fill_frac = if world.stats.water_cap > 0.0 {
                    (world.stats.water_stored / world.stats.water_cap).clamp(0.0, 1.0)
                } else {
                    0.0
                };
                let fill_h = ((r.h - 4) as f32 * fill_frac).round() as i32;
                if fill_h > 0 {
                    self.fill_rect_alpha(
                        Rect::new(r.x + 2, r.y + r.h - 2 - fill_h, r.w - 4, fill_h),
                        Color::rgb(64, 184, 248),
                        0.50,
                    );
                }
                self.draw_glyph_centered(r.x + r.w / 2, r.y + r.h / 2, '◉', glyph_sz, accent);
            }
            BuildingKind::PowerCollector => {
                let r = Rect::new(bx, by, bw * tile_i, bh * tile_i);
                self.fill_rect(r, Color::rgb(34, 34, 26));
                self.stroke_rect(r, accent);
                let charge_frac = if world.stats.power_cap > 0.0 {
                    (world.stats.power_stored / world.stats.power_cap).clamp(0.0, 1.0)
                } else {
                    0.0
                };
                let fill_h = ((r.h - 4) as f32 * charge_frac).round() as i32;
                if fill_h > 0 {
                    self.fill_rect_alpha(
                        Rect::new(r.x + 2, r.y + r.h - 2 - fill_h, r.w - 4, fill_h),
                        pal::WARN,
                        0.45,
                    );
                }
                self.draw_glyph_centered(r.x + r.w / 2, r.y + r.h / 2, '■', glyph_sz, accent);
            }
            BuildingKind::Mine => {
                let r = Rect::new(bx, by, bw * tile_i, bh * tile_i);
                self.fill_rect(r, Color::rgb(46, 34, 24));
                self.stroke_rect(r, accent);
                let inside_cnt = world.miners_inside(b.id);
                for dy in 0..bh {
                    for dx in 0..bw {
                        let tx = bx + dx * tile_i;
                        let ty = by + dy * tile_i;
                        let ch = if dx == bw / 2 && dy == bh / 2 {
                            '▲'
                        } else if dx == bw / 2 && dy == bh - 1 {
                            '∩'
                        } else if (dx == 0 || dx == bw - 1) && (dy == 0 || dy == bh - 1) {
                            '▓'
                        } else {
                            '♦'
                        };
                        let col = if dx == bw / 2 && dy == bh / 2 {
                            accent
                        } else if dx == bw / 2 && dy == bh - 1 {
                            if inside_cnt > 0 { pal::GOOD } else { pal::UI_MUTED }
                        } else {
                            accent.dim(0.65)
                        };
                        self.draw_glyph_centered(
                            tx + tile_i / 2,
                            ty + tile_i / 2,
                            ch,
                            glyph_sz,
                            col,
                        );
                    }
                }
                if inside_cnt > 0 {
                    let badge = char::from_digit((inside_cnt as u32).min(9), 10).unwrap_or('+');
                    self.fill_rect(
                        Rect::new(bx + 2, by + bh * tile_i - 13, 11, 11),
                        Color::rgb(18, 28, 20),
                    );
                    self.draw_glyph_centered(
                        bx + 7,
                        by + bh * tile_i - 7,
                        badge,
                        small_sz.max(9),
                        pal::GOOD,
                    );
                }
            }
            _ => {
                let floor_bg = if b.pressurized {
                    pal::FLOOR_INT.blend(accent, 0.08)
                } else {
                    pal::FLOOR_UNPRESS
                };
                let wall_col = if !b.enabled {
                    pal::WALL_UNPOWERED
                } else if b.powered {
                    pal::WALL_BUILT.blend(accent, 0.35)
                } else {
                    pal::WALL_UNPOWERED
                };
                for dy in 0..bh {
                    for dx in 0..bw {
                        let p = Pos::new(b.origin.x + dx, b.origin.y + dy);
                        let tx = bx + dx * tile_i;
                        let ty = by + dy * tile_i;
                        let tile = world.tile_at(p);
                        if b.is_wall_tile(p) {
                            self.fill_rect(Rect::new(tx, ty, tile_i, tile_i), floor_bg.dim(0.75));
                            let ch = if tile.is_door {
                                '▒'
                            } else if dx == 0 && dy == 0 {
                                '╔'
                            } else if dx == bw - 1 && dy == 0 {
                                '╗'
                            } else if dx == 0 && dy == bh - 1 {
                                '╚'
                            } else if dx == bw - 1 && dy == bh - 1 {
                                '╝'
                            } else if dy == 0 || dy == bh - 1 {
                                '═'
                            } else {
                                '║'
                            };
                            let fg = if tile.is_door { accent } else { wall_col };
                            self.draw_glyph_centered(
                                tx + tile_i / 2,
                                ty + tile_i / 2,
                                ch,
                                glyph_sz,
                                fg,
                            );
                        } else {
                            self.fill_rect(Rect::new(tx, ty, tile_i, tile_i), floor_bg);
                            if tile.component_id.is_none() {
                                if dx == bw / 2 && dy == bh / 2 {
                                    self.draw_glyph_centered(
                                        tx + tile_i / 2,
                                        ty + tile_i / 2,
                                        b.kind.icon_glyph(),
                                        glyph_sz,
                                        accent.dim(0.45),
                                    );
                                } else {
                                    self.draw_glyph_centered(
                                        tx + tile_i / 2,
                                        ty + tile_i / 2,
                                        '·',
                                        small_sz,
                                        floor_bg.blend(pal::UI_TEXT, 0.18),
                                    );
                                }
                            }
                        }
                    }
                }
            }
        }

        if b.tier != BuildingTier::Small && bw >= 2 {
            let badge = match b.tier {
                BuildingTier::Medium => 'M',
                BuildingTier::Large => 'L',
                BuildingTier::Huge => 'H',
                BuildingTier::Small => ' ',
            };
            self.fill_rect(Rect::new(bx + 1, by + 1, 11, 11), Color::rgb(16, 22, 32));
            self.draw_glyph_centered(bx + 6, by + 6, badge, small_sz.max(9), pal::WARN);
        }

        if !b.enabled {
            self.draw_glyph_centered(
                bx + bw * tile_i - 7,
                by + 7,
                '×',
                small_sz.max(9),
                pal::UI_MUTED,
            );
        } else if !op {
            let blink = ((world.sim_time * 3.0) as i32) % 2 == 0;
            let col = if blink { pal::DANGER } else { pal::WARN };
            self.draw_glyph_centered(bx + bw * tile_i - 7, by + 7, '!', small_sz.max(10), col);
        } else if b.condition < 65.0 {
            self.draw_glyph_centered(
                bx + bw * tile_i - 7,
                by + 7,
                '☼',
                small_sz.max(9),
                pal::WARN,
            );
        }
    }
}

#[allow(clippy::too_many_arguments)]
#[inline]
fn blit_bitmap_into(
    pixels: &mut [u32],
    fb_w: usize,
    fb_h: usize,
    gx: i32,
    gy: i32,
    w: usize,
    h: usize,
    clip_right: i32,
    bitmap: &[u8],
    color: Color,
) {
    let max_x = clip_right.min(fb_w as i32);
    let col_u32 = color.to_u32();
    let cr = color.r as u32;
    let cg = color.g as u32;
    let cb = color.b as u32;
    for row in 0..h {
        let py = gy + row as i32;
        if py < 0 || (py as usize) >= fb_h {
            continue;
        }
        let dst_row = (py as usize) * fb_w;
        let src_row = row * w;
        for col in 0..w {
            let px = gx + col as i32;
            if px < 0 {
                continue;
            }
            if px >= max_x {
                break;
            }
            let alpha = bitmap[src_row + col];
            if alpha <= 8 {
                continue;
            }
            let idx = dst_row + (px as usize);
            if alpha >= 248 {
                pixels[idx] = col_u32;
            } else {
                let dst = pixels[idx];
                let a = (alpha as u32) + ((alpha as u32) >> 7);
                let inv = 256 - a;
                let r = (cr * a + ((dst >> 16) & 0xFF) * inv) >> 8;
                let g = (cg * a + ((dst >> 8) & 0xFF) * inv) >> 8;
                let b = (cb * a + (dst & 0xFF) * inv) >> 8;
                pixels[idx] = (r << 16) | (g << 8) | b;
            }
        }
    }
}

fn box_frame_glyph(dx: i32, dy: i32, bw: i32, bh: i32, center_ch: char, fill_ch: char) -> char {
    if dx == bw / 2 && dy == bh / 2 {
        center_ch
    } else if dx == 0 && dy == 0 {
        '╔'
    } else if dx == bw - 1 && dy == 0 {
        '╗'
    } else if dx == 0 && dy == bh - 1 {
        '╚'
    } else if dx == bw - 1 && dy == bh - 1 {
        '╝'
    } else if dy == 0 || dy == bh - 1 {
        '═'
    } else if dx == 0 || dx == bw - 1 {
        '║'
    } else {
        fill_ch
    }
}

fn corridor_glyph(world: &World, p: Pos) -> char {
    let conn = |q: Pos| -> bool {
        world
            .tile_at(q)
            .building_id
            .and_then(|id| world.building(id))
            .map(|b| !b.kind.is_exterior())
            .unwrap_or(false)
    };
    let n = conn(Pos::new(p.x, p.y - 1));
    let s = conn(Pos::new(p.x, p.y + 1));
    let e = conn(Pos::new(p.x + 1, p.y));
    let w = conn(Pos::new(p.x - 1, p.y));
    match (n, s, e, w) {
        (true, true, true, true) => '╬',
        (true, true, true, false) => '╠',
        (true, true, false, true) => '╣',
        (true, false, true, true) => '╩',
        (false, true, true, true) => '╦',
        (true, false, true, false) => '╚',
        (true, false, false, true) => '╝',
        (false, true, true, false) => '╔',
        (false, true, false, true) => '╗',
        (true, true, false, false)
        | (true, false, false, false)
        | (false, true, false, false) => '║',
        _ => '═',
    }
}

fn cable_glyph(world: &World, p: Pos) -> char {
    let conn = |q: Pos| -> bool { world.tile_at(q).building_id.is_some() };
    let n = conn(Pos::new(p.x, p.y - 1));
    let s = conn(Pos::new(p.x, p.y + 1));
    let e = conn(Pos::new(p.x + 1, p.y));
    let w = conn(Pos::new(p.x - 1, p.y));
    match (n, s, e, w) {
        (true, true, true, true) => '┼',
        (true, true, true, false) => '├',
        (true, true, false, true) => '┤',
        (true, false, true, true) => '┴',
        (false, true, true, true) => '┬',
        (true, false, true, false) => '└',
        (true, false, false, true) => '┘',
        (false, true, true, false) => '┌',
        (false, true, false, true) => '┐',
        (true, true, false, false)
        | (true, false, false, false)
        | (false, true, false, false) => '│',
        _ => '─',
    }
}

fn load_system_fonts() -> Vec<Font> {
    let primary_candidates = [
        "/usr/share/fonts/truetype/dejavu/DejaVuSansMono.ttf",
        "/usr/share/fonts/truetype/liberation/LiberationMono-Regular.ttf",
        "/usr/share/fonts/truetype/ubuntu/UbuntuMono-R.ttf",
        "/usr/share/fonts/truetype/noto/NotoSansMono-Regular.ttf",
        "/usr/share/fonts/truetype/freefont/FreeMono.ttf",
        "C:\\Windows\\Fonts\\DejaVuSansMono.ttf",
        "C:\\Windows\\Fonts\\consola.ttf",
        "C:\\Windows\\Fonts\\lucon.ttf",
        "C:\\Windows\\Fonts\\cour.ttf",
    ];
    let fallback_candidates = [
        "/usr/share/fonts/truetype/dejavu/DejaVuSans.ttf",
        "/usr/share/fonts/truetype/freefont/FreeSans.ttf",
        "/usr/share/fonts/truetype/noto/NotoSansSymbols-Regular.ttf",
        "C:\\Windows\\Fonts\\seguisym.ttf",
        "C:\\Windows\\Fonts\\arial.ttf",
    ];
    let mut fonts = Vec::new();
    for path in primary_candidates {
        if let Ok(bytes) = fs::read(path) {
            if let Ok(font) = Font::from_bytes(bytes, FontSettings::default()) {
                fonts.push(font);
                break;
            }
        }
    }
    for path in fallback_candidates {
        if let Ok(bytes) = fs::read(path) {
            if let Ok(font) = Font::from_bytes(bytes, FontSettings::default()) {
                fonts.push(font);
                break;
            }
        }
    }
    fonts
}


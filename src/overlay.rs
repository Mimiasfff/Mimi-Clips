//! The in-game popup ("Clip saved") shown in the corner of the screen, above
//! fullscreen games.
//!
//! On Wayland an app can't put its own window above a fullscreen game, but
//! a wlr-layer-shell surface on the overlay layer can (KDE Plasma, Hyprland,
//! Sway, niri … not GNOME). The popup is painted with egui shapes and fonts,
//! tessellated by egui and rasterised in software into a shared-memory
//! buffer, so it looks like the rest of MimiClip without a GPU context. It
//! takes no input: clicks go straight through to the game.

use crate::theme::{self, BG1, DIM, LINE, R_LG, TEXT, font, font_bold};
use eframe::egui::{self, Color32, CornerRadius, Pos2, Rect, Stroke, Vec2, epaint};
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::time::{Duration, Instant};

/// Logical size of the popup.
const W: f32 = 360.0;
const H: f32 = 78.0;
/// Gap from the screen edges.
const MARGIN: i32 = 28;
/// How long it stays up, and the fade at the end.
const SHOW: Duration = Duration::from_millis(2600);
const FADE: Duration = Duration::from_millis(350);
/// Rendered at twice the logical size so it stays sharp on scaled screens.
const SCALE: i32 = 2;

/// Bumped by every new popup; an older one still showing goes away.
static GENERATION: AtomicU64 = AtomicU64::new(0);
/// The compositor has no layer shell (GNOME, X11): don't keep trying.
static UNSUPPORTED: AtomicBool = AtomicBool::new(false);

/// Can popups be shown on this desktop (as far as we know yet)?
pub fn supported() -> bool {
    crate::config::is_wayland() && !UNSUPPORTED.load(Ordering::Relaxed)
}

/// Show a popup with a title and a line of detail. Returns false right
/// away if this desktop can't show one (then send a notification instead).
pub fn show(title: &str, body: &str) -> bool {
    if !supported() {
        return false;
    }
    let generation = GENERATION.fetch_add(1, Ordering::Relaxed) + 1;
    let (title, body) = (title.to_string(), body.to_string());
    std::thread::spawn(move || {
        let pixels = render(&title, &body);
        if let Err(e) = wayland::run(pixels, generation) {
            if crate::recorder::debug() {
                eprintln!("[overlay] {e}");
            }
            if e.contains("layer shell") {
                UNSUPPORTED.store(true, Ordering::Relaxed);
            }
        }
    });
    true
}

/// An ARGB8888 picture (little-endian BGRA bytes, premultiplied alpha).
pub struct Pixels {
    pub w: usize,
    pub h: usize,
    pub data: Vec<u8>,
}

/// Paint the popup with egui and rasterise it.
pub fn render(title: &str, body: &str) -> Pixels {
    let ctx = egui::Context::default();
    theme::install(&ctx);
    let ppp = SCALE as f32;
    let screen = Rect::from_min_size(Pos2::ZERO, Vec2::new(W, H));
    let input = || {
        let mut i = egui::RawInput { screen_rect: Some(screen), ..Default::default() };
        i.viewports.entry(egui::ViewportId::ROOT).or_default().native_pixels_per_point = Some(ppp);
        i
    };
    let kitty = image::load_from_memory(crate::app::KITTY_PNG).ok().map(|i| {
        let i = i.resize(96, 96, image::imageops::FilterType::Lanczos3).to_rgba8();
        egui::ColorImage::from_rgba_unmultiplied([i.width() as usize, i.height() as usize], i.as_raw())
    });
    let mut textures: std::collections::HashMap<egui::TextureId, egui::ColorImage> = Default::default();
    let mut tex_handle = None;
    let mut out = None;
    // Fonts set with `set_fonts` take effect on the next pass.
    for _ in 0..2 {
        let full = ctx.run_ui(input(), |ui| {
            let ctx = ui.ctx().clone();
            ctx.set_pixels_per_point(ppp);
            if tex_handle.is_none()
                && let Some(k) = &kitty
            {
                tex_handle = Some(ctx.load_texture("kitty", k.clone(), egui::TextureOptions::LINEAR));
            }
            let p = ctx.layer_painter(egui::LayerId::background());
            paint(&p, screen, title, body, tex_handle.as_ref());
        });
        for (id, deltas) in &full.textures_delta.set {
            for delta in deltas {
                let egui::ImageData::Color(img) = &delta.image;
                match delta.pos {
                    None => {
                        textures.insert(*id, (**img).clone());
                    }
                    Some([x0, y0]) => {
                        if let Some(t) = textures.get_mut(id) {
                            let tw = t.width();
                            let iw = img.width();
                            let dst = t.pixels_mut();
                            for (y, row) in img.pixels().chunks_exact(iw).enumerate() {
                                dst[(y0 + y) * tw + x0..(y0 + y) * tw + x0 + iw].copy_from_slice(row);
                            }
                        }
                    }
                }
            }
        }
        out = Some(full);
    }
    let full = out.unwrap_or_default();
    let prims = ctx.tessellate(full.shapes, ppp);
    let (w, h) = ((W * ppp) as usize, (H * ppp) as usize);
    let mut px = vec![[0u8; 4]; w * h]; // premultiplied RGBA
    for p in &prims {
        let epaint::Primitive::Mesh(mesh) = &p.primitive else { continue };
        let Some(tex) = textures.get(&mesh.texture_id) else { continue };
        raster(&mut px, w, h, mesh, tex, p.clip_rect, ppp);
    }
    let data = px.iter().flat_map(|[r, g, b, a]| [*b, *g, *r, *a]).collect();
    Pixels { w, h, data }
}

fn paint(p: &egui::Painter, screen: Rect, title: &str, body: &str, kitty: Option<&egui::TextureHandle>) {
    let r = screen.shrink(3.0);
    p.add(epaint::RectShape::filled(
        r.translate(Vec2::new(0.0, 2.0)).expand(2.0),
        CornerRadius::same(R_LG + 2),
        Color32::from_black_alpha(60),
    ));
    p.rect_filled(r, CornerRadius::same(R_LG), BG1().gamma_multiply(0.97));
    p.rect_stroke(r, CornerRadius::same(R_LG), Stroke::new(1.0, LINE()), egui::StrokeKind::Inside);
    // A slim flag bar along the left edge.
    let band = Rect::from_min_size(Pos2::new(r.left() + 9.0, r.top() + 14.0), Vec2::new(5.0, r.height() - 28.0));
    theme::flag_bands(p, band, CornerRadius::same(3));
    let mut x = r.left() + 24.0;
    if let Some(k) = kitty {
        let s = r.height() - 22.0;
        let kr = Rect::from_min_size(Pos2::new(x, r.center().y - s / 2.0), Vec2::splat(s));
        p.add(
            epaint::RectShape::filled(kr, CornerRadius::same(255), Color32::WHITE)
                .with_texture(k.id(), Rect::from_min_max(Pos2::ZERO, Pos2::new(1.0, 1.0))),
        );
        x += s + 14.0;
    }
    let max_w = r.right() - 16.0 - x;
    let fit = |s: &str, f: egui::FontId, col: Color32| {
        let mut s = s.to_string();
        loop {
            let g = p.layout_no_wrap(s.clone(), f.clone(), col);
            if g.size().x <= max_w || s.chars().count() < 4 {
                return g;
            }
            s.pop();
            while s.ends_with('…') || s.ends_with(' ') {
                s.pop();
            }
            s.pop();
            s.push('…');
        }
    };
    let t = fit(title, font_bold(16.0), TEXT());
    let b = fit(body, font(13.0), DIM());
    let total = t.size().y + 4.0 + b.size().y;
    let y = r.center().y - total / 2.0;
    p.galley(Pos2::new(x, y), t.clone(), TEXT());
    p.galley(Pos2::new(x, y + t.size().y + 4.0), b, DIM());
}

/// Draw one egui mesh into a premultiplied-RGBA buffer.
fn raster(px: &mut [[u8; 4]], w: usize, h: usize, mesh: &epaint::Mesh, tex: &egui::ColorImage, clip: Rect, ppp: f32) {
    let (tw, th) = (tex.width(), tex.height());
    let texels = tex.pixels();
    let cx0 = (clip.min.x * ppp).floor().max(0.0) as usize;
    let cy0 = (clip.min.y * ppp).floor().max(0.0) as usize;
    let cx1 = ((clip.max.x * ppp).ceil() as usize).min(w);
    let cy1 = ((clip.max.y * ppp).ceil() as usize).min(h);
    for tri in mesh.indices.as_chunks::<3>().0 {
        let v = [&mesh.vertices[tri[0] as usize], &mesh.vertices[tri[1] as usize], &mesh.vertices[tri[2] as usize]];
        let p: [Pos2; 3] = [v[0].pos, v[1].pos, v[2].pos].map(|q| Pos2::new(q.x * ppp, q.y * ppp));
        let area = (p[1].x - p[0].x) * (p[2].y - p[0].y) - (p[2].x - p[0].x) * (p[1].y - p[0].y);
        if area.abs() < 1e-6 {
            continue;
        }
        let x0 = (p.iter().map(|q| q.x).fold(f32::MAX, f32::min).floor().max(0.0) as usize).max(cx0);
        let x1 = (p.iter().map(|q| q.x).fold(f32::MIN, f32::max).ceil().max(0.0) as usize).min(cx1);
        let y0 = (p.iter().map(|q| q.y).fold(f32::MAX, f32::min).floor().max(0.0) as usize).max(cy0);
        let y1 = (p.iter().map(|q| q.y).fold(f32::MIN, f32::max).ceil().max(0.0) as usize).min(cy1);
        for y in y0..y1 {
            for x in x0..x1 {
                let (fx, fy) = (x as f32 + 0.5, y as f32 + 0.5);
                let w0 = ((p[1].x - fx) * (p[2].y - fy) - (p[2].x - fx) * (p[1].y - fy)) / area;
                let w1 = ((p[2].x - fx) * (p[0].y - fy) - (p[0].x - fx) * (p[2].y - fy)) / area;
                let w2 = 1.0 - w0 - w1;
                if w0 < -1e-4 || w1 < -1e-4 || w2 < -1e-4 {
                    continue;
                }
                let lerp = |f: &dyn Fn(usize) -> f32| w0 * f(0) + w1 * f(1) + w2 * f(2);
                let u = lerp(&|i| v[i].uv.x);
                let vv = lerp(&|i| v[i].uv.y);
                let t = texels[((vv * th as f32) as usize).min(th - 1) * tw + ((u * tw as f32) as usize).min(tw - 1)];
                let c = [
                    lerp(&|i| v[i].color.r() as f32),
                    lerp(&|i| v[i].color.g() as f32),
                    lerp(&|i| v[i].color.b() as f32),
                    lerp(&|i| v[i].color.a() as f32),
                ];
                let src =
                    [c[0] * t.r() as f32 / 255.0, c[1] * t.g() as f32 / 255.0, c[2] * t.b() as f32 / 255.0, c[3] * t.a() as f32 / 255.0];
                let d = &mut px[y * w + x];
                let k = 1.0 - src[3] / 255.0;
                for ch in 0..4 {
                    d[ch] = (src[ch] + d[ch] as f32 * k).round().clamp(0.0, 255.0) as u8;
                }
            }
        }
    }
}

mod wayland {
    use super::*;
    use smithay_client_toolkit::{
        compositor::{CompositorHandler, CompositorState, Region},
        delegate_compositor, delegate_layer, delegate_output, delegate_registry, delegate_shm,
        output::{OutputHandler, OutputState},
        registry::{ProvidesRegistryState, RegistryState},
        registry_handlers,
        shell::{
            WaylandSurface,
            wlr_layer::{Anchor, KeyboardInteractivity, Layer, LayerShell, LayerShellHandler, LayerSurface, LayerSurfaceConfigure},
        },
        shm::{Shm, ShmHandler, slot::SlotPool},
    };
    use wayland_client::{
        Connection, QueueHandle,
        globals::registry_queue_init,
        protocol::{wl_output, wl_shm, wl_surface},
    };

    struct State {
        registry: RegistryState,
        outputs: OutputState,
        shm: Shm,
        pool: SlotPool,
        layer: LayerSurface,
        pixels: Pixels,
        configured: bool,
        closed: bool,
    }

    impl State {
        /// Attach the picture, faded to `alpha`.
        fn draw(&mut self, alpha: f32) {
            let (w, h) = (self.pixels.w as i32, self.pixels.h as i32);
            let Ok((buffer, canvas)) = self.pool.create_buffer(w, h, w * 4, wl_shm::Format::Argb8888) else { return };
            if alpha >= 0.999 {
                canvas.copy_from_slice(&self.pixels.data);
            } else {
                let a = (alpha.clamp(0.0, 1.0) * 256.0) as u32;
                for (d, s) in canvas.iter_mut().zip(&self.pixels.data) {
                    *d = ((*s as u32 * a) >> 8) as u8;
                }
            }
            let surface = self.layer.wl_surface();
            surface.damage_buffer(0, 0, w, h);
            if buffer.attach_to(surface).is_ok() {
                self.layer.commit();
            }
        }
    }

    pub fn run(pixels: Pixels, generation: u64) -> Result<(), String> {
        let conn = Connection::connect_to_env().map_err(|e| e.to_string())?;
        let (globals, mut queue) = registry_queue_init::<State>(&conn).map_err(|e| e.to_string())?;
        let qh = queue.handle();
        let compositor = CompositorState::bind(&globals, &qh).map_err(|_| "no wl_compositor")?;
        let layer_shell = LayerShell::bind(&globals, &qh).map_err(|_| "no layer shell on this desktop")?;
        let shm = Shm::bind(&globals, &qh).map_err(|_| "no wl_shm")?;
        let surface = compositor.create_surface(&qh);
        // Clicks and keys go straight through to the game.
        if let Ok(empty) = Region::new(&compositor) {
            surface.set_input_region(Some(empty.wl_region()));
        }
        surface.set_buffer_scale(SCALE);
        let layer = layer_shell.create_layer_surface(&qh, surface, Layer::Overlay, Some("mimiclip-popup"), None);
        layer.set_anchor(Anchor::TOP | Anchor::RIGHT);
        layer.set_margin(MARGIN, MARGIN, 0, 0);
        layer.set_keyboard_interactivity(KeyboardInteractivity::None);
        layer.set_exclusive_zone(-1);
        layer.set_size(W as u32, H as u32);
        layer.commit();
        let pool = SlotPool::new(pixels.data.len() * 2, &shm).map_err(|e| e.to_string())?;
        let mut st = State {
            registry: RegistryState::new(&globals),
            outputs: OutputState::new(&globals, &qh),
            shm,
            pool,
            layer,
            pixels,
            configured: false,
            closed: false,
        };
        let deadline = Instant::now() + Duration::from_secs(2);
        while !st.configured {
            queue.roundtrip(&mut st).map_err(|e| e.to_string())?;
            if Instant::now() > deadline || st.closed {
                return Err("the popup was never shown".into());
            }
        }
        st.draw(1.0);
        queue.flush().map_err(|e| e.to_string())?;
        let start = Instant::now();
        loop {
            let t = start.elapsed();
            if t >= SHOW || st.closed || GENERATION.load(Ordering::Relaxed) != generation {
                break;
            }
            let fade_at = SHOW - FADE;
            if t >= fade_at {
                st.draw(1.0 - (t - fade_at).as_secs_f32() / FADE.as_secs_f32());
                std::thread::sleep(Duration::from_millis(16));
            } else {
                std::thread::sleep((fade_at - t).min(Duration::from_millis(100)));
            }
            queue.dispatch_pending(&mut st).map_err(|e| e.to_string())?;
            queue.flush().map_err(|e| e.to_string())?;
        }
        st.layer.wl_surface().attach(None, 0, 0);
        st.layer.commit();
        let _ = queue.roundtrip(&mut st);
        Ok(())
    }

    impl CompositorHandler for State {
        fn scale_factor_changed(&mut self, _: &Connection, _: &QueueHandle<Self>, _: &wl_surface::WlSurface, _: i32) {}
        fn transform_changed(&mut self, _: &Connection, _: &QueueHandle<Self>, _: &wl_surface::WlSurface, _: wl_output::Transform) {}
        fn frame(&mut self, _: &Connection, _: &QueueHandle<Self>, _: &wl_surface::WlSurface, _: u32) {}
        fn surface_enter(&mut self, _: &Connection, _: &QueueHandle<Self>, _: &wl_surface::WlSurface, _: &wl_output::WlOutput) {}
        fn surface_leave(&mut self, _: &Connection, _: &QueueHandle<Self>, _: &wl_surface::WlSurface, _: &wl_output::WlOutput) {}
    }

    impl OutputHandler for State {
        fn output_state(&mut self) -> &mut OutputState {
            &mut self.outputs
        }
        fn new_output(&mut self, _: &Connection, _: &QueueHandle<Self>, _: wl_output::WlOutput) {}
        fn update_output(&mut self, _: &Connection, _: &QueueHandle<Self>, _: wl_output::WlOutput) {}
        fn output_destroyed(&mut self, _: &Connection, _: &QueueHandle<Self>, _: wl_output::WlOutput) {}
    }

    impl LayerShellHandler for State {
        fn closed(&mut self, _: &Connection, _: &QueueHandle<Self>, _: &LayerSurface) {
            self.closed = true;
        }
        fn configure(&mut self, _: &Connection, _: &QueueHandle<Self>, _: &LayerSurface, _: LayerSurfaceConfigure, _: u32) {
            self.configured = true;
        }
    }

    impl ShmHandler for State {
        fn shm_state(&mut self) -> &mut Shm {
            &mut self.shm
        }
    }

    impl ProvidesRegistryState for State {
        fn registry(&mut self) -> &mut RegistryState {
            &mut self.registry
        }
        registry_handlers![OutputState];
    }

    delegate_compositor!(State);
    delegate_output!(State);
    delegate_shm!(State);
    delegate_layer!(State);
    delegate_registry!(State);
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Renders the popup to a PNG (`MIMICLIP_POPUP_PNG`, else a temp file)
    /// and checks it has the card, the flag and some text on it.
    #[test]
    fn popup_renders() {
        let p = render("Clip saved", "Pengvin · last 60 s · 77.0 MB");
        assert_eq!((p.w, p.h), ((W * 2.0) as usize, (H * 2.0) as usize));
        let at = |x: usize, y: usize| {
            let i = (y * p.w + x) * 4;
            [p.data[i + 2], p.data[i + 1], p.data[i], p.data[i + 3]]
        };
        assert!(at(0, 0)[3] < 40, "corner is see-through");
        assert!(at(p.w / 2, p.h / 2)[3] > 240, "card is opaque");
        // Text: some pixels in the text area are much brighter than the card.
        let card = at(p.w - 30, p.h / 2);
        let bright = (0..p.w).filter(|x| at(*x, p.h / 2 - 14)[0] > card[0].saturating_add(80)).count();
        assert!(bright > 5, "no title text found");
        let out = std::env::var("MIMICLIP_POPUP_PNG").map_or_else(|_| std::env::temp_dir().join("mimiclip-popup.png"), Into::into);
        let rgba: Vec<u8> = p.data.as_chunks::<4>().0.iter().flat_map(|c| [c[2], c[1], c[0], c[3]]).collect();
        image::save_buffer(&out, &rgba, p.w as u32, p.h as u32, image::ColorType::Rgba8).unwrap();
    }
}

#[cfg(test)]
mod live {
    /// Shows the popup on the current Wayland desktop for 3 s. Run with
    /// `cargo test --release popup_on_screen -- --ignored`.
    #[test]
    #[ignore]
    fn popup_on_screen() {
        assert!(super::show("Clip saved", "Pengvin · last 60 s · 77.0 MB"));
        std::thread::sleep(std::time::Duration::from_millis(3200));
        assert!(super::supported(), "layer shell missing");
    }
}

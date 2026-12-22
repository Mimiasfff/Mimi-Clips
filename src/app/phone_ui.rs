//! The Send to phone window: a QR code for a link on this computer's network.
use super::*;
use crate::config::PhoneSend;
use crate::encoders::Codec;
use crate::export::{self, ExportSettings, Fps, Preset, Res};
use crate::phone::Share;
use std::net::Ipv4Addr;

pub(super) struct PhoneDialog {
    share: Share,
    addresses: Vec<Ipv4Addr>,
    address: usize,
    qr: Option<(String, qrcodegen::QrCode)>,
    /// Making the phone-friendly copy.
    prep: Option<export::Job>,
}

impl Drop for PhoneDialog {
    fn drop(&mut self) {
        if let Some(job) = &self.prep {
            job.cancel();
        }
        clear_copies();
    }
}

fn copies_dir() -> PathBuf {
    crate::config::cache_dir().join("phone")
}

/// Phone-friendly copies only last while they're shared.
pub(super) fn clear_copies() {
    if let Ok(files) = std::fs::read_dir(copies_dir()) {
        for f in files.flatten() {
            let _ = std::fs::remove_file(f.path());
        }
    }
}

/// A phone plays H.264 and HEVC with one audio track. Anything else gets a
/// copy that it does play.
fn phone_plays(p: &crate::media::Probe) -> bool {
    p.audio_streams <= 1 && matches!(p.vcodec.as_str(), "h264" | "hevc")
}

fn draw_qr(ui: &mut egui::Ui, qr: &qrcodegen::QrCode, max: f32) {
    const QUIET: i32 = 4;
    let total = qr.size() + QUIET * 2;
    let cell = (max / total as f32).floor().max(2.0);
    let side = cell * total as f32;
    let (rect, _) = ui.allocate_exact_size(Vec2::splat(side), Sense::hover());
    let p = ui.painter();
    p.rect_filled(rect, CornerRadius::same(10), Color32::WHITE);
    for y in 0..qr.size() {
        for x in 0..qr.size() {
            if qr.get_module(x, y) {
                let at = rect.min + Vec2::new((x + QUIET) as f32 * cell, (y + QUIET) as f32 * cell);
                p.rect_filled(Rect::from_min_size(at, Vec2::splat(cell)), CornerRadius::ZERO, Color32::BLACK);
            }
        }
    }
}

impl App {
    pub(super) fn send_to_phone(&mut self, clip: &Clip) {
        self.share_to_phone(clip, std::net::Ipv4Addr::UNSPECIFIED);
    }

    /// `listen` is where the link works: the whole network, or in debug
    /// screenshots just this computer.
    pub(super) fn share_to_phone(&mut self, clip: &Clip, listen: Ipv4Addr) {
        self.phone = None;
        clear_copies();
        let addresses = crate::phone::lan_addresses();
        if addresses.is_empty() {
            self.toast("This computer isn't on a network, so a phone can't reach it", RED());
            return;
        }
        let share = match Share::start(listen, &clip.title(), self.cfg.phone.port, self.cfg.phone.minutes) {
            Ok(s) => s,
            Err(e) => {
                self.toast(format!("Couldn't start sharing: {e}"), RED());
                return;
            }
        };
        // Phones show screenshots as they are.
        let copy = !clip.is_shot
            && match self.cfg.phone.send {
                PhoneSend::Original => false,
                PhoneSend::Friendly => true,
                PhoneSend::Auto => clip.meta.probe.as_ref().is_none_or(|p| !phone_plays(p)),
            };
        let prep = if copy { self.phone_copy(clip, &share) } else { None };
        if !copy {
            share.update(|s| s.file = Some(clip.path.clone()));
        } else if prep.is_none() {
            return;
        }
        self.phone = Some(PhoneDialog { share, addresses, address: 0, qr: None, prep });
    }

    /// Starts an H.264 copy with all audio mixed into one track, 1080p at most.
    fn phone_copy(&mut self, clip: &Clip, share: &Share) -> Option<export::Job> {
        let Some(probe) = clip.meta.probe.clone() else {
            self.toast("Still reading this clip – try again in a second", PINK());
            return None;
        };
        let s = ExportSettings {
            denoise: self.mic_denoise(clip),
            webcam: self.cam_layer(clip),
            preset: Preset::High,
            res: if probe.height > 1080 { Res::P1080 } else { Res::Source },
            crop: None,
            overlays: Vec::new(),
            fps: if probe.fps > 61.0 { Fps::F60 } else { Fps::Source },
            codec: Codec::H264,
            encoder_key: String::new(),
            audio_kbps: 160,
            name: clip.title(),
        };
        let segments = vec![(0.0, probe.duration, crate::media::Speed::Normal)];
        let volumes = vec![1.0; probe.audio_streams];
        let plan = export::plan(&s, &probe, clip.size, &segments, &volumes, s.codec.efficiency());
        let fallback = self.encoders.iter().find(|e| e.name == "libx264").cloned();
        let encoder = crate::encoders::best_for(&self.encoders, Codec::H264).cloned().or_else(|| fallback.clone());
        if encoder.is_none() {
            self.toast("No H.264 encoder found – see Settings › Encoders", RED());
            return None;
        }
        if !self.has_room_for(plan.est_bytes, "the copy for your phone") {
            return None;
        }
        let _ = std::fs::create_dir_all(copies_dir());
        let out = copies_dir().join(format!("{}.mp4", share.token));
        share.update(|s| s.preparing = Some(0.0));
        Some(export::start(export::JobInput { src: clip.path.clone(), out, plan, segments, volumes, encoder, fallback }, self.ctx.clone()))
    }

    pub(super) fn phone_dialog(&mut self, ctx: &egui::Context) {
        let Some(d) = &mut self.phone else { return };
        if let Some(job) = &d.prep {
            let st = job.status.lock().map(|s| (s.progress, s.done.clone())).unwrap_or((0.0, None));
            match st {
                (p, None) => d.share.update(|s| s.preparing = Some(p)),
                (_, Some(Ok((path, _)))) => {
                    d.share.update(|s| {
                        s.preparing = None;
                        s.file = Some(path);
                    });
                    d.prep = None;
                }
                (_, Some(Err(e))) => {
                    d.share.update(|s| s.failed = Some(e));
                    d.prep = None;
                }
            }
        }
        let url = d.share.url(d.addresses[d.address.min(d.addresses.len() - 1)]);
        if d.qr.as_ref().is_none_or(|(u, _)| *u != url) {
            d.qr = qrcodegen::QrCode::encode_text(&url, qrcodegen::QrCodeEcc::Medium).ok().map(|q| (url.clone(), q));
        }
        let state = d.share.state();
        let left = d.share.expires.saturating_duration_since(Instant::now());
        let mut close = false;
        let mut copy_link = false;
        egui::Modal::new(egui::Id::unique("send-to-phone")).show(ctx, |ui| {
            ui.set_width(400.0);
            ui.label(RichText::new("Send to phone").font(font_bold(18.0)));
            ui.add(egui::Label::new(RichText::new(&state.title).color(DIM())).truncate());
            ui.add_space(10.0);
            ui.vertical_centered(|ui| {
                if let Some((_, qr)) = &d.qr {
                    draw_qr(ui, qr, 260.0);
                }
                ui.add_space(6.0);
                ui.label(RichText::new(&url).font(mono(12.0)).color(FAINT()));
            });
            ui.add_space(10.0);
            let (text, color) = if d.share.stopped() {
                ("The link has ended. Close this and send the clip again.".to_string(), PINK())
            } else if let Some(e) = &state.failed {
                (format!("Couldn't get it ready: {e}"), RED())
            } else if let Some(p) = state.preparing {
                (format!("Getting it ready for your phone… {:.0}%", p * 100.0), BLUE())
            } else if state.sent > 0 || state.visits > 0 {
                (format!("Phone connected · {} sent", human_size(state.sent)), GREEN())
            } else {
                ("Scan the code with your phone's camera.".to_string(), WHITE())
            };
            ui.label(RichText::new(text).font(font_semi(13.5)).color(color));
            if d.addresses.len() > 1 {
                ui.add_space(4.0);
                ui.horizontal(|ui| {
                    ui.label(RichText::new("Phone can't connect? Try").color(DIM()));
                    egui::ComboBox::from_id_salt("phone-address").selected_text(d.addresses[d.address].to_string()).show_ui(ui, |ui| {
                        for (i, a) in d.addresses.iter().enumerate() {
                            ui.selectable_value(&mut d.address, i, a.to_string());
                        }
                    });
                });
            }
            ui.add_space(6.0);
            settings::hint(
                ui,
                &format!(
                    "Your phone needs to be on the same Wi-Fi as this computer.{} The link only works for this clip, and stops when you close this or in {} min.",
                    if cfg!(windows) { " If Windows asks, allow MimiClip on private networks." } else { "" },
                    left.as_secs().div_ceil(60)
                ),
            );
            ui.add_space(8.0);
            ui.horizontal(|ui| {
                if theme::primary_button(ui, "Done", BLUE(), true).clicked() || ui.input(|i| i.key_pressed(egui::Key::Escape)) {
                    close = true;
                }
                if theme::ghost_button(ui, "Copy link").clicked() {
                    copy_link = true;
                }
            });
        });
        if copy_link {
            ctx.copy_text(url);
            self.toast("Link copied", GREEN());
        }
        if close {
            self.phone = None;
        } else {
            ctx.request_repaint_after(Duration::from_millis(500));
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn phones_get_a_copy_only_when_they_need_one() {
        let p = |codec: &str, tracks: usize| crate::media::Probe {
            duration: 30.0,
            width: 1920,
            height: 1080,
            fps: 60.0,
            vcodec: codec.into(),
            bitrate: 0,
            audio_streams: tracks,
            audio_titles: vec![],
            rev: 1,
        };
        assert!(phone_plays(&p("h264", 1)));
        assert!(phone_plays(&p("hevc", 0)));
        assert!(!phone_plays(&p("h264", 4)), "separate audio tracks get mixed into one");
        assert!(!phone_plays(&p("av1", 1)));
    }

    #[test]
    fn link_makes_a_qr_code() {
        let qr =
            qrcodegen::QrCode::encode_text("http://192.168.100.200:65535/0123456789abcdef0123456789abcdef/", qrcodegen::QrCodeEcc::Medium)
                .unwrap();
        assert!(qr.size() <= 41, "small enough to scan from a screen");
    }
}

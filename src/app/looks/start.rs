use super::editor::Editor;
use super::glance::{self, Small};
use super::ready::READY;
use super::*;
use crate::themes::colour::alike;

struct Start {
    name: String,
    skin: Arc<Skin>,
}

fn same_colours(now: &Skin, start: &Skin) -> bool {
    let (a, b) = (&now.pal, &start.pal);
    [(a.bg0, b.bg0), (a.text, b.text), (a.accent, b.accent), (a.accent2, b.accent2), (a.music, b.music)]
        .into_iter()
        .all(|(a, b)| alike(a, b))
}

impl App {
    fn starts(&mut self, ctx: &egui::Context, but: &Which) -> Vec<(&'static str, Vec<Start>)> {
        let mut all = Vec::new();
        let saved = self.looks.presets().clone();
        let mine = saved.iter().map(|p| {
            let cfg = p.config(&self.cfg);
            Start { name: p.name.clone(), skin: self.preset_glance(ctx, p, &cfg).0 }
        });
        all.push(("My presets", mine.collect()));
        let own: Vec<Arc<Found>> = self.looks.themes().iter().filter(|f| *but != Which::File(f.id.clone())).cloned().collect();
        let own = own.iter().map(|f| Start { name: f.name(), skin: self.looks.glance_of(ctx, f, &self.cfg) });
        all.push(("My themes", own.collect()));
        for group in themes::GROUPS {
            let list = THEMES.iter().filter(|t| t.group == group);
            all.push((group, list.map(|t| Start { name: t.name.into(), skin: Arc::new(Skin::of(t)) }).collect()));
        }
        let ready = READY.iter().map(|r| {
            let skin = self.looks.glance(ctx, &Which::Ready(r.file), &r.sheet, &Home::Nowhere, &self.cfg);
            Start { name: r.sheet.about.name.clone(), skin }
        });
        all.push(("Ready-made", ready.collect()));
        all.retain(|(_, list): &(_, Vec<Start>)| !list.is_empty());
        all
    }

    pub(super) fn builder_presets(&mut self, ui: &mut egui::Ui, e: &mut Editor) {
        let words = "Click one to take over its colours, stripe and decorations. The rest of your theme stays.";
        ui.label(RichText::new(words).font(font(12.5)).color(DIM()));
        let now = themes::now();
        let mut picked = None;
        for (group, list) in self.starts(ui.ctx(), &e.which) {
            ui.add_space(6.0);
            theme::section_title(ui, group);
            glance::grid(ui, &list, Small::WIDTH, |ui, s, w| {
                if (Small { name: &s.name, skin: &s.skin, on: same_colours(&now, &s.skin) }).show(ui, w).clicked() {
                    picked = Some(s.skin.clone());
                }
            });
        }
        if let Some(skin) = picked {
            e.take(&skin);
        }
        ui.add_space(8.0);
    }
}

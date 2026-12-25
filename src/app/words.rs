use super::settings::{card, hint};
use super::*;
use crate::config::{Sure, TrackKind};
use crate::controller::Action;
use crate::words::{self, Said, Take};
use std::sync::Arc;

const ACTIONS: [Action; 5] = [Action::Save, Action::SaveShort, Action::Mark, Action::Screenshot, Action::Session];
const LONGEST_NAME: usize = 40;
const SHOWN_FOR: Duration = Duration::from_secs(4);

#[derive(Clone, Copy, PartialEq, Eq)]
enum Lesson {
    All,
    OneMore,
}

pub(super) struct WordState {
    ears: Arc<crate::loud::Ears>,
    known: Vec<Take>,
    lesson: Option<Lesson>,
    said: Option<(Instant, bool)>,
    trouble: Option<String>,
}

impl WordState {
    pub(super) fn new(ears: Arc<crate::loud::Ears>) -> WordState {
        let known = words::load(&crate::config::data_dir());
        ears.words.know(&known);
        WordState { ears, known, lesson: None, said: None, trouble: None }
    }

    pub(super) fn wants_sound(&self) -> bool {
        self.lesson.is_some() || !self.known.is_empty()
    }
}

fn dots(ui: &mut egui::Ui, full: usize, all: usize, talking: bool) {
    let (rect, _) = ui.allocate_exact_size(Vec2::new(all as f32 * 22.0, 20.0), Sense::hover());
    for i in 0..all {
        let at = Pos2::new(rect.left() + 9.0 + i as f32 * 22.0, rect.center().y);
        let fill = if i < full { GREEN() } else { BG3() };
        ui.painter().circle_filled(at, 7.0, fill);
        if i == full && talking {
            ui.painter().circle_stroke(at, 7.0, Stroke::new(2.0, BLUE()));
        }
    }
}

impl App {
    pub(super) fn poll_words(&mut self) {
        if self.words.lesson.is_some() && (self.view != View::Settings || self.settings_page != SettingsPage::Hotkeys) {
            self.end_lesson();
        }
        if self.words.lesson.is_some()
            && let Some(takes) = self.words.ears.words.learned()
        {
            self.keep_words(takes);
        }
        if self.words.ears.words.heard().is_none() || self.words.lesson.is_some() {
            return;
        }
        let acts = !self.cfg.words.in_games || self.in_game();
        self.words.said = Some((Instant::now(), acts));
        if acts {
            log::info("Words", "Heard the words");
            let _ = self.cmd_tx.send(self.cfg.words.act.command());
        }
    }

    fn keep_words(&mut self, takes: Vec<Take>) {
        self.words.trouble = words::store(&crate::config::data_dir(), &takes).err();
        if self.words.trouble.is_some() {
            log::warn("Words", "The words couldn't be kept");
        }
        self.words.known = takes;
        self.words.said = None;
        self.end_lesson();
    }

    fn end_lesson(&mut self) {
        self.words.lesson = None;
        self.words.ears.words.know(&self.words.known);
    }

    fn start_lesson(&mut self, lesson: Lesson) {
        let known = if lesson == Lesson::OneMore { self.words.known.clone() } else { vec![] };
        self.words.lesson = Some(lesson);
        self.words.ears.words.teach(Some(known));
    }

    fn my_words(&self) -> String {
        let words = self.cfg.words.words.trim();
        format!("\u{201c}{}\u{201d}", if words.is_empty() { "Clip that!" } else { words })
    }

    pub(super) fn words_card(&mut self, ui: &mut egui::Ui) {
        card(ui, "Clip by voice", |ui| {
            theme::switch(ui, &mut self.cfg.words.on, "Save a clip when I say my words");
            hint(
                ui,
                "Teach MimiClip a few words like \u{201c}Clip that!\u{201d}, and saying them works like a key. They can be in any language. MimiClip only remembers how those words sound, not a recording. All of it stays on this computer, and everything else you say is forgotten right away.",
            );
            if !self.cfg.words.on {
                return;
            }
            ui.add_space(6.0);
            if self.cannot_hear(ui, TrackKind::Mic) {
                return;
            }
            if !self.rec.is_running() {
                ui.label(RichText::new("The replay buffer is off, so MimiClip isn't listening. Start it in the sidebar.").color(PINK()));
            }
            match self.words.lesson {
                Some(lesson) => self.lesson(ui, lesson),
                None if self.words.known.is_empty() => self.words_to_teach(ui),
                None => self.known_words(ui),
            }
            if let Some(why) = &self.words.trouble {
                ui.label(RichText::new(format!("Your words couldn't be kept: {why}")).color(RED()));
            }
        });
    }

    fn words_to_teach(&mut self, ui: &mut egui::Ui) {
        ui.horizontal(|ui| {
            let label = ui.label("My words");
            let field = egui::TextEdit::singleline(&mut self.cfg.words.words).char_limit(LONGEST_NAME).desired_width(200.0);
            ui.add(field).labelled_by(label.id);
            if self.rec.is_running() && theme::mini_main(ui, "Teach them", PINK()).clicked() {
                self.start_lesson(Lesson::All);
            }
        });
        hint(ui, "Pick words that you don't say by accident. Three syllables or more work best.");
    }

    fn lesson(&mut self, ui: &mut egui::Ui, lesson: Lesson) {
        let Some(p) = self.words.ears.words.progress() else { return self.end_lesson() };
        let words = self.my_words();
        let ask = match lesson {
            Lesson::All => format!("Say {words}, then wait a moment. {} more to go.", p.wanted - p.good),
            Lesson::OneMore => format!("Say {words} the way you would in a game: louder, faster or excited."),
        };
        ui.label(RichText::new(ask).font(font_semi(14.0)));
        ui.horizontal(|ui| {
            dots(ui, p.good, p.wanted, p.talking);
            let (text, color) = match p.told {
                _ if p.talking => ("Listening…", BLUE()),
                Some(Said::Good) => ("Got it", GREEN()),
                Some(Said::Different) => ("That sounded different. Say it once more", PINK()),
                Some(Said::Short) => ("That was too short. Say all of it", PINK()),
                Some(Said::Long) => ("That was too long. Say only your words", PINK()),
                None => ("", DIM()),
            };
            ui.label(RichText::new(text).color(color));
        });
        if theme::mini_button(ui, "Cancel").clicked() {
            self.end_lesson();
        }
        ui.ctx().request_repaint_after(Duration::from_millis(80));
    }

    fn known_words(&mut self, ui: &mut egui::Ui) {
        let words = self.my_words();
        let how = &mut self.cfg.words;
        theme::rows(ui, "word-options", |ui| {
            ui.label(format!("When I say {words}"));
            egui::ComboBox::from_id_salt("word-act").width(230.0).selected_text(how.act.label()).show_ui(ui, |ui| {
                for a in ACTIONS {
                    ui.selectable_value(&mut how.act, a, a.label());
                }
            });
            ui.end_row();
            ui.label("It has to match");
            ui.horizontal(|ui| {
                for s in Sure::ALL {
                    ui.selectable_value(&mut how.sure, s, s.label());
                }
            });
            ui.end_row();
        });
        theme::switch(ui, &mut self.cfg.words.in_games, "Only while a game is open");
        if self.rec.is_running() {
            self.try_words(ui);
        }
        ui.add_space(4.0);
        ui.horizontal_wrapped(|ui| {
            let runs = self.rec.is_running();
            if runs && self.words.known.len() < words::MOST && theme::mini_button(ui, "Teach one more way to say it").clicked() {
                self.start_lesson(Lesson::OneMore);
            }
            if runs && theme::mini_button(ui, "Teach them again").clicked() {
                self.start_lesson(Lesson::All);
            }
            if theme::mini_button(ui, "Forget my words").clicked() {
                words::forget(&crate::config::data_dir());
                self.words.known.clear();
                self.words.said = None;
                self.end_lesson();
            }
        });
    }

    fn try_words(&mut self, ui: &mut egui::Ui) {
        let Some((like, line)) = self.words.ears.words.like() else { return };
        ui.add_space(4.0);
        loud::bar(ui, like, Some(line));
        let just_now = self.words.said.filter(|(at, _)| at.elapsed() < SHOWN_FOR);
        match just_now {
            Some((_, true)) => ui.label(RichText::new("Heard it!").font(font_semi(13.5)).color(GREEN())),
            Some((_, false)) => {
                ui.label(RichText::new("Heard it! Nothing was saved, because no game is open.").font(font_semi(13.5)).color(GREEN()))
            }
            None => ui.label(RichText::new("Say your words to try it. Past the white line counts.").color(DIM())),
        };
        ui.ctx().request_repaint_after(Duration::from_millis(80));
    }

    #[cfg(debug_assertions)]
    pub(super) fn dev_words(&mut self, ctx: &egui::Context, step: &str) {
        self.cfg.words.on = true;
        self.rec.pretend(true);
        self.words.ears.words.set(true, self.cfg.words.sure);
        let say = |which: u32, speed: f32| {
            let voice = words::made_up(which, speed, -20.0);
            let quiet = vec![0.0f32; 48000];
            let all = quiet.iter().chain(&voice).chain(&quiet).flat_map(|v| [*v, *v]).flat_map(f32::to_le_bytes);
            self.words.ears.listen(&all.collect::<Vec<u8>>(), &[TrackKind::Mic]);
        };
        if step != "new" {
            self.words.ears.words.teach(Some(vec![]));
            say(1, 1.0);
            say(1, 1.05);
        }
        match step {
            "new" => {}
            "teach" => {
                say(7, 1.0);
                self.words.lesson = Some(Lesson::All);
            }
            _ => {
                say(1, 0.95);
                say(1, 1.0);
                self.words.known = self.words.ears.words.learned().unwrap_or_default();
                self.words.ears.words.know(&self.words.known);
                self.words.said = (step == "heard").then(|| (Instant::now() + SHOWN_FOR * 4, true));
            }
        }
        self.open_setting(ctx, SettingsPage::Hotkeys, "Clip by voice");
    }
}

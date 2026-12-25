use super::fx::{Pick, span_controls};
use super::*;
use crate::captions::{self, Captions, Line};
use crate::config::{Behind, CaptionLook, CaptionSettings};
use crate::speech::{self, Work};

const WHOLE: f64 = 600.0;
const TYPED: f64 = 1.0;

#[derive(Default)]
pub(super) struct Talk {
    work: Option<Work<Vec<Line>>>,
    trouble: Option<String>,
    asked: bool,
    focus: Option<usize>,
    place: Option<Rect>,
    typed: f64,
    saved: Option<Captions>,
    pub dragging: bool,
}

pub fn caption_controls(ui: &mut egui::Ui, look: &mut CaptionLook, id: &str) {
    theme::rows(ui, id, |ui| {
        ui.label("Size");
        ui.add(egui::Slider::new(&mut look.size, 0.03..=0.14).custom_formatter(|v, _| format!("{:.0} %", v * 1000.0 / 0.6)));
        ui.end_row();
        ui.label("Colours");
        ui.horizontal(|ui| {
            for (name, colour) in [("My words", &mut look.mine), ("Friends' words", &mut look.friends)] {
                theme::colour_button_rgb(ui, colour, name).on_hover_text(name);
            }
        });
        ui.end_row();
        ui.label("Behind");
        theme::segments(ui, |ui| {
            for behind in Behind::ALL {
                ui.selectable_value(&mut look.behind, behind, behind.label());
            }
        });
        ui.end_row();
    });
    theme::switch(ui, &mut look.capitals, "Only capital letters");
}

impl Talk {
    pub fn new(saved: Option<Captions>) -> Talk {
        Talk { saved, ..Default::default() }
    }
}

fn small(text: impl Into<String>) -> RichText {
    RichText::new(text).font(font(12.0)).color(DIM())
}

impl Editor {
    pub fn lines(&self) -> &[Line] {
        self.settings.look.captions.as_ref().map_or(&[], |c| &c.lines)
    }

    pub(super) fn line_mut(&mut self, i: usize) -> Option<&mut Line> {
        self.settings.look.captions.as_mut()?.lines.get_mut(i)
    }

    pub(super) fn drop_line(&mut self, i: usize) {
        if let Some(c) = &mut self.settings.look.captions
            && i < c.lines.len()
        {
            c.lines.remove(i);
        }
    }

    fn put_lines(&mut self, lines: Vec<Line>, look: &CaptionLook) {
        let c = self.settings.look.captions.get_or_insert_with(|| Captions { look: look.clone(), ..Default::default() });
        if c.lines.is_empty() {
            c.look = look.clone();
        }
        (c.lines, c.show) = (lines, true);
        self.fx_state.drop_pick();
    }

    fn write_captions(&mut self, ctx: &egui::Context, how: &CaptionSettings) {
        self.talk.trouble = None;
        if speech::listens() == Some(false) {
            self.talk.trouble = Some(speech::NO_WHISPER.into());
            return;
        }
        self.talk.asked = !how.model.is_here();
        if self.talk.asked {
            return;
        }
        let span = match (self.segments.first(), self.segments.last()) {
            (Some(first), Some(last)) if self.dur() > WHOLE => (first.0, last.1),
            _ => (0.0, self.dur()),
        };
        let voices = speech::voices(&self.clip, self.probe.audio_streams);
        self.talk.work = Some(speech::listen(ctx, &self.clip.path, voices, span, how));
    }

    pub(super) fn poll_talk(&mut self, ctx: &egui::Context, how: &CaptionSettings) {
        if self.talk.asked && speech::getting().is_none() && how.model.is_here() {
            self.write_captions(ctx, how);
        }
        let Some(done) = self.talk.work.as_ref().and_then(Work::take) else { return };
        self.talk.work = None;
        match done {
            Ok(lines) => self.put_lines(lines, &how.look),
            Err(e) => self.talk.trouble = Some(e),
        }
    }

    fn busy_with_captions(&mut self, ui: &mut egui::Ui) -> bool {
        let (says, part) = if let Some(work) = &self.talk.work {
            (work.now().0, None)
        } else if let Some((_, part)) = speech::getting().filter(|_| self.talk.asked) {
            (format!("Getting the speech model… {:.0} %", part * 100.0), Some(part))
        } else {
            return false;
        };
        theme::card_title(ui, "Captions");
        ui.horizontal(|ui| {
            if part.is_none() {
                ui.spinner();
            }
            ui.label(small(says));
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                if theme::mini_button(ui, "Stop").clicked() {
                    self.talk.asked = false;
                    self.talk.work = None;
                    if part.is_some() {
                        speech::stop_getting();
                    }
                }
            });
        });
        if let Some(part) = part {
            progress_bar(ui, part);
        }
        ui.ctx().request_repaint_after(std::time::Duration::from_millis(200));
        true
    }

    fn ask_for_model(&mut self, ui: &mut egui::Ui, how: &CaptionSettings) {
        let size = human_size(how.model.bytes());
        ui.label(small(format!(
            "To understand speech, MimiClip needs a speech model once: {size} from {}. After that it works without internet, and your clips never leave this PC.",
            speech::FROM
        )));
        if let Some(trouble) = speech::trouble() {
            ui.label(RichText::new(format!("{}.", crate::hide::text(&trouble))).font(font(12.0)).color(RED()));
        }
        ui.horizontal(|ui| {
            if theme::mini_main(ui, &format!("Download ({size})"), BLUE()).clicked() {
                speech::get(how.model, ui.ctx());
            }
            if theme::mini_button(ui, "Not now").clicked() {
                self.talk.asked = false;
            }
        });
    }

    pub(super) fn captions_panel(&mut self, ui: &mut egui::Ui, how: &mut CaptionSettings) {
        theme::card(ui, |ui| {
            ui.set_width(ui.available_width());
            if self.busy_with_captions(ui) {
                return;
            }
            let written = !self.lines().is_empty();
            let about = "Writes what you and your friends say onto the video. It's worked out on this PC, your clip isn't sent anywhere.";
            let button = if written { "Add one here" } else { "Write captions" };
            let asks = self.talk.asked && !how.model.is_here();
            let head = fx::fx_head(ui, "Captions", (!written && !asks).then_some(about), button);
            if asks {
                self.ask_for_model(ui, how);
            }
            if let Some(trouble) = &self.talk.trouble {
                ui.label(RichText::new(trouble).font(font(12.0)).color(PINK()));
            }
            if head.clicked() && !written {
                self.write_captions(ui.ctx(), how);
            } else if head.clicked() {
                self.add_line();
            }
            if !written {
                if !asks && theme::mini_button(ui, "Type them myself").clicked() {
                    self.type_captions(&how.look);
                }
                return;
            }
            if let Some(c) = &mut self.settings.look.captions {
                theme::switch(ui, &mut c.show, "Show them on the video");
            }
            self.caption_list(ui);
            self.caption_look(ui, how);
            ui.horizontal(|ui| {
                if theme::mini_button(ui, "Write them again").on_hover_text("Listens again and replaces all of these").clicked() {
                    self.write_captions(ui.ctx(), how);
                }
                if theme::mini_button(ui, "Remove all").clicked() {
                    self.put_lines(vec![], &how.look);
                }
            });
        });
    }

    pub(super) fn type_captions(&mut self, look: &CaptionLook) {
        self.put_lines(vec![], look);
        self.add_line();
    }

    fn add_line(&mut self) {
        let (dur, start) = (self.dur(), self.playhead.min(self.dur() - 0.3).max(0.0));
        let next = self.lines().iter().map(|l| l.start).filter(|s| *s > start + 0.3).fold(dur, f64::min);
        let line = Line { start, end: (start + 2.0).min(next), ..Default::default() };
        let Some(c) = &mut self.settings.look.captions else { return };
        let at = c.lines.partition_point(|l| l.start <= start);
        c.lines.insert(at, line);
        c.show = true;
        self.player = None;
        self.select_picture(None);
        self.fx_state.pick = Some(Pick::Caption(at));
        self.talk.focus = Some(at);
    }

    fn caption_list(&mut self, ui: &mut egui::Ui) {
        let (dur, now, picked) = (self.dur(), self.playhead, self.valid_pick());
        let (mut chosen, mut gone) = (None, None);
        let focus = self.talk.focus.take();
        let Some(c) = &mut self.settings.look.captions else { return };
        egui::ScrollArea::vertical().id_salt("caption-list").max_height(280.0).min_scrolled_height(280.0).auto_shrink([false, true]).show(
            ui,
            |ui| {
                ui.spacing_mut().item_spacing.y = 4.0;
                for (i, line) in c.lines.iter_mut().enumerate() {
                    let on = picked == Some(Pick::Caption(i));
                    ui.horizontal(|ui| {
                        ui.spacing_mut().item_spacing.x = 6.0;
                        let bar = ui.allocate_exact_size(Vec2::new(4.0, 18.0), Sense::hover()).0;
                        ui.painter().rect_filled(bar, theme::corner(2), theme::track_color(Line::track(line.friend)));
                        let speaking = line.start <= now && now < line.end;
                        let time = RichText::new(media::clock(line.start)).font(mono(11.5)).color(if speaking { BLUE() } else { DIM() });
                        let time = ui.add(egui::Label::new(time).sense(Sense::click())).on_hover_cursor(egui::CursorIcon::PointingHand);
                        let field = egui::TextEdit::singleline(&mut line.text).id_salt(("caption", i)).hint_text("What was said");
                        let field = ui.add(field.desired_width(ui.available_width() - 44.0));
                        theme::named_field(&field, "Caption", &line.text);
                        if focus == Some(i) {
                            field.request_focus();
                            field.scroll_to_me(Some(Align::Center));
                        }
                        if !on && (field.gained_focus() || time.clicked()) {
                            chosen = Some(i);
                        }
                        if theme::quiet_button(ui, "×".into()).on_hover_text("Remove this one").clicked() {
                            gone = Some(i);
                        }
                    });
                    if on {
                        egui::Frame::new().inner_margin(egui::Margin { left: 10, right: 4, top: 0, bottom: 6 }).show(ui, |ui| {
                            span_controls(ui, &mut line.start, &mut line.end, now, dur);
                            theme::switch(ui, &mut line.friend, "A friend says this");
                        });
                    }
                }
            },
        );
        if let Some(i) = gone {
            self.drop_line(i);
            self.fx_state.pick = None;
        } else if let Some(i) = chosen {
            self.pick_fx(Pick::Caption(i), false);
        }
    }

    fn caption_look(&mut self, ui: &mut egui::Ui, how: &mut CaptionSettings) {
        let Some(c) = &mut self.settings.look.captions else { return };
        let title = RichText::new("How they look").font(font_semi(12.5)).color(TEXT());
        egui::CollapsingHeader::new(title).id_salt("caption-look").show(ui, |ui| {
            caption_controls(ui, &mut c.look, "clip-captions");
            ui.label(small("Drag them up or down in the preview."));
            if c.look != how.look && theme::mini_button(ui, "Use this look for new captions").clicked() {
                how.look = c.look.clone();
            }
        });
    }

    pub(super) fn paint_captions(&mut self, ui: &egui::Ui, frame: Rect) {
        self.talk.place = None;
        let Some(c) = self.settings.look.captions.as_ref().filter(|c| c.show) else { return };
        let painter = ui.painter().with_clip_rect(frame);
        self.talk.place = captions::paint(&painter, frame, &c.look, &c.at(self.playhead));
        if let Some(place) = self.talk.place.filter(|_| self.talk.dragging) {
            theme::stroke_rect(&painter, place, 0, Stroke::new(1.5, PINK()));
        }
    }

    pub(super) fn captions_rect(&self) -> Option<Rect> {
        self.talk.place
    }

    pub(super) fn drag_captions(&mut self, ui: &egui::Ui, resp: &egui::Response, frame: Rect) {
        let Some(c) = self.settings.look.captions.as_mut().filter(|_| self.talk.dragging) else {
            self.talk.dragging = false;
            return;
        };
        ui.ctx().set_cursor_icon(egui::CursorIcon::Grabbing);
        let down = if frame.height() > frame.width() { &mut c.look.down_tall } else { &mut c.look.down };
        *down = (*down + resp.drag_delta().y / frame.height()).clamp(0.05, 1.0);
        self.talk.dragging = resp.dragged() && !resp.drag_stopped();
    }

    pub fn unsaved_captions(&self) -> Option<Captions> {
        let now = &self.settings.look.captions;
        (*now != self.talk.saved).then(|| now.clone().unwrap_or_default())
    }

    fn typing(&mut self, ui: &egui::Ui) -> bool {
        if !ui.ctx().text_edit_focused() {
            return false;
        }
        let typed =
            |e: &egui::Event| matches!(e, egui::Event::Text(_) | egui::Event::Key { .. } | egui::Event::Paste(_) | egui::Event::Ime(_));
        let (now, just) = ui.input(|i| (i.time, i.events.iter().any(typed)));
        if just {
            self.talk.typed = now;
        }
        let left = self.talk.typed + TYPED - now;
        if left > 0.0 {
            ui.ctx().request_repaint_after(std::time::Duration::from_secs_f64(left));
        }
        left > 0.0
    }

    pub(super) fn keep_captions(&mut self, ui: &egui::Ui, at_once: bool, out: &mut EditorOut) {
        if (self.typing(ui) || ui.input(|i| i.pointer.any_down())) && !at_once {
            return;
        }
        if let Some(c) = &mut self.settings.look.captions
            && !c.lines.is_sorted_by(|a, b| a.start <= b.start)
        {
            let picked = match self.fx_state.pick {
                Some(Pick::Caption(i)) => c.lines.get(i).cloned(),
                _ => None,
            };
            c.lines.sort_by(|a, b| a.start.total_cmp(&b.start));
            if let Some(at) = picked.and_then(|line| c.lines.iter().position(|l| *l == line)) {
                self.fx_state.pick = Some(Pick::Caption(at));
            }
        }
        if let Some(captions) = self.unsaved_captions() {
            self.talk.saved.clone_from(&self.settings.look.captions);
            out.captions = Some(captions);
        }
    }
}

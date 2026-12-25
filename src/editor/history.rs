use super::*;
use crate::export::Look;

#[derive(Clone, PartialEq)]
pub(super) struct Edit {
    segments: Vec<(f64, f64, media::Speed)>,
    volumes: Vec<f32>,
    muted: Vec<bool>,
    look: Look,
    cam: Option<WebcamLayer>,
    buttons: Option<crate::config::PressLook>,
}

#[derive(Default)]
pub(super) struct History {
    first: Option<Edit>,
    now: Option<Edit>,
    past: Vec<Edit>,
    future: Vec<Edit>,
}

impl History {
    pub fn can_undo(&self) -> bool {
        !self.past.is_empty()
    }

    pub fn can_redo(&self) -> bool {
        !self.future.is_empty()
    }

    pub fn changed(&self) -> bool {
        self.now != self.first
    }

    fn note(&mut self, edit: Edit, limit: usize) {
        match &self.now {
            Some(now) if *now == edit => return,
            Some(now) => {
                self.past.push(now.clone());
                self.future.clear();
                let extra = self.past.len().saturating_sub(limit.max(1));
                self.past.drain(..extra);
            }
            None => self.first = Some(edit.clone()),
        }
        self.now = Some(edit);
    }

    fn step(&mut self, back: bool) -> Option<Edit> {
        let (from, to) = if back { (&mut self.past, &mut self.future) } else { (&mut self.future, &mut self.past) };
        let edit = from.pop()?;
        to.extend(self.now.replace(edit.clone()));
        Some(edit)
    }
}

impl Editor {
    fn snapshot(&self) -> Edit {
        Edit {
            segments: self.segments.clone(),
            volumes: self.volumes.clone(),
            muted: self.muted.clone(),
            look: self.settings.look.clone(),
            cam: self.cam.as_ref().map(|c| c.layer.clone()),
            buttons: self.buttons.saved.as_ref().map(|p| p.look.clone()),
        }
    }

    pub(super) fn note_edit(&mut self, ui: &egui::Ui, limit: u32, leaving: bool) {
        if leaving || !(ui.input(|i| i.pointer.any_down()) || ui.ctx().egui_wants_keyboard_input()) {
            let edit = self.snapshot();
            self.history.note(edit, limit as usize);
        }
    }

    pub fn resume(&mut self, edit: &export::Edit) {
        self.history.note(self.snapshot(), usize::MAX);
        self.segments.clone_from(&edit.segments);
        self.volumes.clone_from(&edit.volumes);
        self.settings.look.clone_from(&edit.settings.look);
    }

    pub(super) fn step_history(&mut self, back: bool, out: &mut EditorOut) {
        let edit = self.snapshot();
        self.history.note(edit, usize::MAX);
        let Some(edit) = self.history.step(back) else { return };
        let playing = self.is_playing();
        self.player = None;
        self.next_player = None;
        self.drag = None;
        self.segments = edit.segments;
        self.selected = self.selected.filter(|i| *i < self.segments.len());
        self.volumes = edit.volumes;
        self.muted = edit.muted;
        self.settings.look = edit.look;
        if self.overlay_sel.is_some_and(|i| i >= self.settings.look.overlays.len()) {
            self.select_picture(None);
        }
        self.fx_state.lane_drag = None;
        self.fx_state.pick = self.valid_pick();
        if let (Some(layer), Some(cam)) = (edit.cam, &mut self.cam)
            && cam.layer != layer
        {
            cam.layer = layer.clone();
            out.webcam = Some(layer);
        }
        if let (Some(look), Some(saved)) = (edit.buttons, &mut self.buttons.saved)
            && saved.look != look
        {
            saved.look = look.clone();
            out.presses = Some(look);
        }
        if playing {
            self.play_from(self.playhead);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn edit(volume: f32) -> Edit {
        Edit {
            segments: vec![(0.0, 1.0, media::Speed::Normal)],
            volumes: vec![volume],
            muted: vec![false],
            look: Look::default(),
            cam: None,
            buttons: None,
        }
    }

    #[test]
    fn steps_back_and_forth_and_forgets_the_oldest() {
        let mut h = History::default();
        for v in 0..6 {
            h.note(edit(v as f32), 3);
            h.note(edit(v as f32), 3);
        }
        let back = |h: &mut History| h.step(true).map(|e| e.volumes[0]);
        assert_eq!([back(&mut h), back(&mut h), back(&mut h), back(&mut h)], [Some(4.0), Some(3.0), Some(2.0), None]);
        assert_eq!(h.step(false).map(|e| e.volumes[0]), Some(3.0));
        h.note(edit(9.0), 3);
        assert!(!h.can_redo(), "a new change clears redo");
        assert_eq!(back(&mut h), Some(3.0));
        assert!(h.changed());
        h.note(edit(0.0), 3);
        assert!(!h.changed(), "back to how it started");
    }
}

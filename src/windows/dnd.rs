//! Hand file drags to Windows OLE on the eframe window thread.
use std::{
    path::{Path, PathBuf},
    sync::mpsc,
};
pub fn drag_icon(path: &Path) -> Option<image::RgbaImage> {
    Some(image::open(path).ok()?.thumbnail(192, 192).to_rgba8())
}
#[derive(PartialEq)]
pub enum DragEnd {
    Dropped,
    Cancelled,
}

pub struct DragOut {
    pending: Option<(Vec<PathBuf>, Vec<u8>)>,
    ended: Option<DragEnd>,
    release: bool,
}
impl DragOut {
    pub fn new(_: &eframe::Frame) -> Self {
        Self { pending: None, ended: None, release: false }
    }
    pub fn supported(&self) -> bool {
        true
    }
    pub fn why_not(&self) -> &str {
        ""
    }
    pub fn active(&self) -> bool {
        self.pending.is_some()
    }
    pub fn activate(&mut self, _: Option<String>) -> bool {
        false
    }
    pub fn take_ended(&mut self) -> Option<DragEnd> {
        self.ended.take()
    }
    pub fn take_release(&mut self) -> bool {
        std::mem::take(&mut self.release)
    }
    pub fn copy(&self, files: &[PathBuf]) -> Result<(), String> {
        if files.is_empty() || !files.iter().all(|p| p.is_absolute() && p.is_file()) {
            return Err("Cannot find clip".into());
        }
        let paths: Vec<_> = files.iter().map(|p| p.to_string_lossy()).collect();
        let _clipboard = clipboard_win::Clipboard::new_attempts(10).map_err(|e| e.to_string())?;
        clipboard_win::raw::set_file_list(&paths).map_err(|e| e.to_string())
    }
    pub fn start(&mut self, files: &[PathBuf], icon: Option<&image::RgbaImage>) -> Result<(), String> {
        if files.is_empty() || !files.iter().all(|p| p.is_absolute() && p.is_file()) {
            return Err("Cannot find clip".into());
        }
        let mut bytes = vec![];
        if let Some(image) = icon {
            let _ = image.write_to(&mut std::io::Cursor::new(&mut bytes), image::ImageFormat::Png);
        }
        self.pending = Some((files.to_vec(), bytes));
        Ok(())
    }
    pub fn pump(&mut self, ctx: &eframe::egui::Context, frame: &eframe::Frame) {
        let Some((files, bytes)) = self.pending.take() else { return };
        let (tx, rx) = mpsc::channel();
        let result = drag::start_drag(
            frame,
            drag::DragItem::Files(files),
            drag::Image::Raw(bytes),
            move |result, _| {
                let _ = tx.send(matches!(result, drag::DragResult::Dropped));
            },
            Default::default(),
        );
        self.ended = Some(if result.is_ok() && rx.try_recv() == Ok(true) { DragEnd::Dropped } else { DragEnd::Cancelled });
        self.release = true;
        ctx.request_repaint();
    }
}

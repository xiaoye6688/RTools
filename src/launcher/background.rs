//! 各窗口的图片与窗口透明度互相独立。图片解码、缩放和模糊不占用 UI 线程。
mod files;
mod opacity;
pub(super) mod sample;
mod view;

use super::{Launcher, Msg, Page, after};
use crate::task;
use files::Source;
use iced::{Task, widget::image::Handle, window};
use rtools_store::{Background, Surface};
use std::{collections::HashMap, path::PathBuf};

#[derive(Clone)]
pub(super) enum Event {
    Edit(Surface),
    Done,
    Choose(Surface),
    Import(Surface, PathBuf),
    Loaded(Surface, u64, Result<Option<Photo>, String>),
    Window(Surface, u8),
    Image(Surface, u8),
    Blur(Surface, u8),
    Filter(Surface, u64),
    Filtered(Surface, u64, Result<Handle, String>),
    Remove(Surface),
    Reset(Surface),
    Applied(window::Id, u8, bool),
}

#[derive(Clone)]
pub(super) struct Photo {
    path: PathBuf,
    source: Source,
    image: Handle,
    blur: u8,
}

#[derive(Default)]
struct Slot {
    version: u64,
    loading: bool,
    photo: Option<Photo>,
    error: Option<String>,
}

#[derive(Default)]
pub(super) struct Panel {
    pub(super) editing: Option<Surface>,
    slots: HashMap<Surface, Slot>,
    windows: opacity::Windows,
}

impl Launcher {
    pub(super) fn popup_surface(&self) -> Surface {
        match self.page {
            Page::Super => Surface::Panel,
            Page::Tool(_) => Surface::Tool,
            Page::Home | Page::Shelf(_) => Surface::Search,
        }
    }

    pub(super) fn restore_backgrounds(&mut self) -> Task<Msg> {
        // 串行解码大图，避免四个窗口同时申请完整原图的内存。
        let mut pending = Task::none();
        for target in Surface::ALL {
            if let Some(path) = self.state.settings.backgrounds[target].image.clone() {
                pending = pending.chain(self.load_background(target, Some(path)));
            }
        }
        pending
    }

    fn load_background(&mut self, target: Surface, path: Option<PathBuf>) -> Task<Msg> {
        let slot = self.background_ui.slots.entry(target).or_default();
        if slot.loading {
            return Task::none();
        }
        slot.version += 1;
        slot.loading = true;
        slot.error = None;
        let version = slot.version;
        let blur = self.state.settings.backgrounds[target].blur;
        task::blocking(
            move || {
                let path = match path {
                    Some(path) => path,
                    None => match files::choose()? {
                        Some(path) => path,
                        None => return Ok(None),
                    },
                };
                let source = files::load(&path)?;
                let image = files::render(&source, blur);
                Ok(Some(Photo {
                    path,
                    source,
                    image,
                    blur,
                }))
            },
            move |out| Msg::Background(Event::Loaded(target, version, out)),
        )
    }

    pub(super) fn background_event(&mut self, event: Event) -> Task<Msg> {
        use Event::*;
        match event {
            Edit(target) => {
                self.webdav.leave_settings();
                self.background_ui.editing = Some(target);
            }
            Done => {
                self.background_ui.editing = None;
                self.flush();
            }
            Choose(target) if self.smoke.is_none() => return self.load_background(target, None),
            Choose(_) => {}
            Import(target, path) => return self.load_background(target, Some(path)),
            Loaded(target, version, result) => {
                let slot = self.background_ui.slots.entry(target).or_default();
                if slot.version != version {
                    return Task::none();
                }
                slot.loading = false;
                let blur = self.state.settings.backgrounds[target].blur;
                let pending = slot.photo.as_ref().is_some_and(|photo| photo.blur != blur);
                match result {
                    Ok(None) => {}
                    Err(error) => slot.error = Some(error),
                    Ok(Some(photo)) => {
                        let prefs = &mut self.state.settings.backgrounds[target];
                        let changed = prefs.image.as_ref() != Some(&photo.path);
                        prefs.image = Some(photo.path.clone());
                        slot.photo = Some(photo);
                        if changed {
                            self.persist();
                        }
                        return Task::none();
                    }
                }
                // 选择器取消、换图失败时，补做被新请求打断的原图模糊。
                if pending {
                    return self.filter_background(target, version);
                }
            }
            Remove(target) | Reset(target) => {
                let slot = self.background_ui.slots.entry(target).or_default();
                *slot = Slot {
                    version: slot.version + 1,
                    ..Slot::default()
                };
                let prefs = &mut self.state.settings.backgrounds[target];
                let opacity = prefs.window_opacity;
                *prefs = Background::default();
                if matches!(event, Remove(_)) {
                    prefs.window_opacity = opacity;
                }
                self.persist();
            }
            Window(target, value) => {
                self.state.settings.backgrounds[target].window_opacity = value.clamp(30, 100);
                return self.save_background_later();
            }
            Image(target, value) => {
                self.state.settings.backgrounds[target].image_opacity = value.min(100);
                return self.save_background_later();
            }
            Blur(target, value) => {
                let slot = self.background_ui.slots.entry(target).or_default();
                if slot.loading || slot.photo.is_none() {
                    return Task::none();
                }
                self.state.settings.backgrounds[target].blur = value.min(100);
                slot.version += 1;
                let delay = after(180, Msg::Background(Filter(target, slot.version)));
                return Task::batch([delay, self.save_background_later()]);
            }
            Filter(target, version) => return self.filter_background(target, version),
            Filtered(target, version, result) => {
                let slot = self.background_ui.slots.entry(target).or_default();
                if slot.version == version
                    && let Some(photo) = slot.photo.as_mut()
                {
                    match result {
                        Ok(image) => {
                            photo.image = image;
                            photo.blur = self.state.settings.backgrounds[target].blur;
                        }
                        Err(error) => slot.error = Some(error),
                    }
                }
            }
            Applied(id, opacity, ok) => self.opacity_result(id, opacity, ok),
        }
        Task::none()
    }

    fn filter_background(&self, target: Surface, version: u64) -> Task<Msg> {
        let Some(slot) = self.background_ui.slots.get(&target) else {
            return Task::none();
        };
        if slot.version != version {
            return Task::none();
        }
        let Some(photo) = &slot.photo else {
            return Task::none();
        };
        let source = photo.source.clone();
        let blur = self.state.settings.backgrounds[target].blur;
        task::blocking(
            move || Ok(files::render(&source, blur)),
            move |result| Msg::Background(Event::Filtered(target, version, result)),
        )
    }

    fn save_background_later(&mut self) -> Task<Msg> {
        self.dirty = true;
        self.saving += 1;
        after(300, Msg::Save(self.saving))
    }
}

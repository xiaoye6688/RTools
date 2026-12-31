//! 只从冻结的 RGBA 原图裁切，不读取选框、蒙层或工具栏像素。
use super::{Command, Editor, Event, Handle, Launcher, Msg, ResultAction, TITLE};
use crate::{pictures, task::blocking, toolkit};
use iced::{Rectangle, Task, window};
use image::{ColorType, ImageEncoder, codecs::png::PngEncoder};
use rtools_i18n::{tr, trf};

pub(super) fn crop_pixels(frame: &Handle, region: Rectangle<u32>) -> Result<Vec<u8>, String> {
    let Handle::Rgba {
        width,
        height,
        pixels,
        ..
    } = frame
    else {
        return Err(tr("无法读取图片").into());
    };
    let invalid = tr("截图选区超出了屏幕");
    if region.width == 0
        || region.height == 0
        || region
            .x
            .checked_add(region.width)
            .is_none_or(|end| end > *width)
        || region
            .y
            .checked_add(region.height)
            .is_none_or(|end| end > *height)
        || u64::from(*width) * u64::from(*height) > 64 * 1024 * 1024
        || pixels.len() != *width as usize * *height as usize * 4
    {
        return Err(invalid.into());
    }
    let row = region.width as usize * 4;
    let mut cropped = Vec::with_capacity(row * region.height as usize);
    for y in region.y..region.y + region.height {
        let start = (y as usize * *width as usize + region.x as usize) * 4;
        cropped.extend_from_slice(&pixels[start..start + row]);
    }
    Ok(cropped)
}

pub(super) fn crop(frame: &Handle, region: Rectangle<u32>) -> Result<Vec<u8>, String> {
    let cropped = crop_pixels(frame, region)?;
    let mut bytes = vec![];
    PngEncoder::new(&mut bytes)
        .write_image(
            &cropped,
            region.width,
            region.height,
            ColorType::Rgba8.into(),
        )
        .map_err(|e| trf!("编码 PNG 失败：{}", e))?;
    Ok(bytes)
}

fn check_input(command: Command, region: Rectangle<u32>, bytes: usize) -> Result<(), String> {
    // 识别库的单边限制比图片转换更严格，尤其是横跨多台显示器的细长选区。
    let max_edge = match command {
        Command::Copy | Command::Save => return Ok(()),
        Command::Ocr => Some(rtools_ocr::MAX_EDGE),
        Command::Qr => Some(rtools_tools::QR_MAX_EDGE),
        Command::Convert => None,
    };
    pictures::validate_input_size(region.width, region.height, bytes)?;
    if max_edge.is_some_and(|limit| region.width.max(region.height) > limit) {
        return Err(tr("无法读取图片，请检查文件格式和尺寸").into());
    }
    Ok(())
}

fn execute(
    command: Command,
    frame: Handle,
    region: Rectangle<u32>,
) -> Result<ResultAction, String> {
    let target = match command {
        Command::Save => {
            let Some(path) = rtools_utilities::choose_screenshot_path()? else {
                return Ok(ResultAction::Retry);
            };
            toolkit::save_png_path(path, &crop(&frame, region)?)?;
            return Ok(ResultAction::Dismiss);
        }
        Command::Copy => {
            rtools_clipboard::copy_rgba(region.width, region.height, crop_pixels(&frame, region)?)?;
            return Ok(ResultAction::Dismiss);
        }
        Command::Qr => None,
        Command::Ocr => Some("ocr"),
        Command::Convert => Some("image"),
    };
    let png = crop(&frame, region)?;
    // 字节上限针对压缩后的 PNG，不能按原始 RGBA 长度误拒纯色大图。
    check_input(command, region, png.len())?;
    match target {
        Some(id) => Ok(ResultAction::Picture(id, png)),
        None => toolkit::Output::png(png, true).map(ResultAction::Reader),
    }
}

impl Editor {
    pub(super) fn export(&mut self, command: Command) -> Task<Msg> {
        let Some(region) = self.pixels() else {
            return Task::none();
        };
        if self.selection.dragging() || self.busy {
            return Task::none();
        }
        // 先用实际像素尺寸拦截过大选区，避免分配整张 8K 裁图或提前关闭窗口。
        if let Err(reason) = check_input(command, region, 0) {
            self.error = Some(reason);
            return Task::none();
        }
        self.busy = true;
        self.error = None;
        let frame = self.frame.clone();
        let id = self.id;
        let task = blocking(
            move || execute(command, frame, region),
            move |result| Msg::Screen(Event::Exported(id, result)),
        );
        if command == Command::Save {
            self.focused = false;
            return window::set_mode(id, window::Mode::Hidden).chain(task);
        }
        task
    }
}

impl Launcher {
    pub(super) fn exported(
        &mut self,
        id: window::Id,
        result: Result<ResultAction, String>,
    ) -> Task<Msg> {
        let Some(editor) = self.shot.editor.as_mut().filter(|e| e.id == id && e.busy) else {
            return Task::none();
        };
        match result {
            Ok(ResultAction::Retry) => {}
            Ok(done) => return self.end_screen(done),
            Err(reason) => editor.error = Some(reason),
        }
        editor.busy = false;
        if self.offscreen {
            return Task::none();
        }
        if let Err(reason) = rtools_desktop::show_capture(TITLE, editor.display) {
            return self.end_screen(ResultAction::Error(reason));
        }
        window::gain_focus(id)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn region(width: u32, height: u32) -> Rectangle<u32> {
        Rectangle {
            x: 0,
            y: 0,
            width,
            height,
        }
    }

    #[test]
    fn tool_limits_are_inclusive_and_do_not_restrict_copy_or_save() {
        let cap = 32 * 1024 * 1024;
        for command in [Command::Ocr, Command::Convert, Command::Qr] {
            assert!(check_input(command, region(8000, 4000), cap).is_ok());
            assert!(check_input(command, region(8000, 4001), 0).is_err());
            assert!(check_input(command, region(1, 1), cap + 1).is_err());
        }
        for command in [Command::Ocr, Command::Qr] {
            assert!(check_input(command, region(1, 16_384), cap).is_ok());
            assert!(check_input(command, region(16_385, 1), cap).is_err());
        }
        assert!(check_input(Command::Convert, region(32_768, 1), cap).is_ok());
        assert!(check_input(Command::Convert, region(1, 32_769), cap).is_err());
        for command in [Command::Copy, Command::Save] {
            assert!(check_input(command, region(7680, 4320), cap + 1).is_ok());
        }
    }

    #[test]
    fn small_selections_reach_the_requested_tool() {
        let frame = Handle::from_rgba(2, 2, vec![255u8; 16]);
        for (command, id) in [(Command::Ocr, "ocr"), (Command::Convert, "image")] {
            let result = execute(command, frame.clone(), region(2, 2)).unwrap();
            let ResultAction::Picture(target, png) = result else {
                panic!("小选区应当转入图片工具");
            };
            assert_eq!(target, id);
            let image = pictures::decode(&png).unwrap();
            assert_eq!((image.width(), image.height()), (2, 2));
        }
        assert!(matches!(
            execute(Command::Qr, frame, region(2, 2)),
            Ok(ResultAction::Reader(_))
        ));
    }
}

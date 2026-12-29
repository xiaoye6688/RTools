//! Windows 仅读取焦点控件的明确选区，不发送按键、不读取剪贴板或控件的完整值。

mod explorer;

use super::Selection;
use ::windows::Win32::{
    Foundation::HWND,
    System::Com::{
        CLSCTX_INPROC_SERVER, COINIT_MULTITHREADED, CoCreateInstance, CoInitializeEx,
        CoUninitialize,
    },
    UI::{
        Accessibility::{
            CUIAutomation8, IUIAutomation2, IUIAutomationElement, IUIAutomationTextPattern,
            TextPatternRangeEndpoint_End, TextPatternRangeEndpoint_Start, UIA_TextPatternId,
        },
        WindowsAndMessaging::{
            GUITHREADINFO, GetForegroundWindow, GetGUIThreadInfo, GetWindowThreadProcessId, IsChild,
        },
    },
};
use std::time::{Duration, Instant};

const MAX_BYTES: usize = 64 * 1024;
const MAX_RANGES: i32 = 32;
const READ_ERROR: &str = "无法读取当前选区，请手动输入文字";

struct Apartment;

impl Drop for Apartment {
    fn drop(&mut self) {
        // SAFETY: 仅在本工作线程成功初始化 COM 后创建，所有 COM 对象都先于它释放。
        unsafe { CoUninitialize() }
    }
}

#[derive(Clone, Copy, PartialEq, Eq)]
struct Foreground {
    window: HWND,
    focus: HWND,
    process: u32,
}

impl Foreground {
    fn capture() -> Option<Self> {
        let mut info = GUITHREADINFO {
            cbSize: size_of::<GUITHREADINFO>() as u32,
            ..Default::default()
        };
        let mut process = 0;
        // SAFETY: 只查询当前前台线程的 HWND 和进程号。输出参数均为本次调用持有的值。
        unsafe {
            let window = GetForegroundWindow();
            if window.0.is_null() || GetWindowThreadProcessId(window, Some(&mut process)) == 0 {
                return None;
            }
            GetGUIThreadInfo(0, &mut info).ok()?;
            (info.hwndActive == window
                && !info.hwndFocus.0.is_null()
                && process != std::process::id())
            .then_some(Self {
                window,
                focus: info.hwndFocus,
                process,
            })
        }
    }
}

struct Request {
    source: Foreground,
    deadline: Instant,
}

impl Request {
    // COM 提供程序可能阻塞。每次取内容前和交付前都排除过期请求和已切换的窗口。
    fn check(&self) -> Result<(), String> {
        if Instant::now() >= self.deadline {
            Err("读取选区超时，请重试".into())
        } else if Foreground::capture() != Some(self.source) {
            Err("焦点已变化，请重新选择内容".into())
        } else {
            Ok(())
        }
    }
}

pub(super) fn read() -> Result<Selection, String> {
    let Some(source) = Foreground::capture() else {
        return Ok(Selection::Empty);
    };
    let request = Request {
        source,
        deadline: Instant::now() + Duration::from_millis(1350),
    };
    // SAFETY: 在无窗口的专用工作线程初始化 MTA，所有接口只在当前线程调用。
    unsafe { CoInitializeEx(None, COINIT_MULTITHREADED) }
        .ok()
        .map_err(|_| "无法初始化 Windows 选区服务")?;
    let _com = Apartment;
    let selection = match text_selection(&request)? {
        Some(result) => result,
        None => explorer::selection(&request)?,
    };
    request.check()?;
    Ok(selection)
}

/// 虚拟控件没有自己的 HWND。只沿父链验证所属窗口，绝不向父控件请求文本。
fn belongs_to_window(
    automation: &IUIAutomation2,
    focused: &IUIAutomationElement,
    request: &Request,
) -> bool {
    // SAFETY: 接口均属于当前 COM 工作线程，父节点用强引用持有，句柄只用于比较。
    unsafe {
        let Ok(walker) = automation.RawViewWalker() else {
            return false;
        };
        let mut element = focused.clone();
        for _ in 0..32 {
            if request.check().is_err() {
                return false;
            }
            if let Ok(hwnd) = element.CurrentNativeWindowHandle()
                && !hwnd.0.is_null()
            {
                return hwnd == request.source.window
                    || IsChild(request.source.window, hwnd).as_bool();
            }
            let Ok(parent) = walker.GetParentElement(&element) else {
                break;
            };
            element = parent;
        }
        false
    }
}

/// 只有不支持文本选区的控件才继续尝试资源管理器的文件视图。
fn text_selection(request: &Request) -> Result<Option<Selection>, String> {
    request.check()?;
    // SAFETY: 在已初始化的 COM 线程内访问 UIA。未验证焦点或密码保护状态时不读取文本。
    unsafe {
        let automation: IUIAutomation2 =
            CoCreateInstance(&CUIAutomation8, None, CLSCTX_INPROC_SERVER)
                .map_err(|_| "Windows 辅助功能服务不可用")?;
        automation
            .SetConnectionTimeout(300)
            .map_err(|_| READ_ERROR)?;
        automation
            .SetTransactionTimeout(300)
            .map_err(|_| READ_ERROR)?;
        let focused = automation.GetFocusedElement().map_err(|_| READ_ERROR)?;
        if !focused.CurrentHasKeyboardFocus().is_ok_and(|v| v.as_bool())
            || !focused.CurrentIsPassword().is_ok_and(|v| !v.as_bool())
            || !belongs_to_window(&automation, &focused, request)
        {
            return Ok(Some(Selection::Empty));
        }
        let Ok(pattern) =
            focused.GetCurrentPatternAs::<IUIAutomationTextPattern>(UIA_TextPatternId)
        else {
            return Ok(None);
        };
        let result = selected_ranges(&pattern, request)?;
        if !focused.CurrentHasKeyboardFocus().is_ok_and(|v| v.as_bool())
            || !focused.CurrentIsPassword().is_ok_and(|v| !v.as_bool())
        {
            return Ok(Some(Selection::Empty));
        }
        Ok(Some(result))
    }
}

fn selected_ranges(
    pattern: &IUIAutomationTextPattern,
    request: &Request,
) -> Result<Selection, String> {
    let mut text = String::new();
    request.check()?;
    // SAFETY: 只访问 GetSelection 返回的有效范围，GetText 有明确长度上限。
    unsafe {
        let Ok(ranges) = pattern.GetSelection() else {
            return Ok(Selection::Empty);
        };
        let count = ranges.Length().map_err(|_| READ_ERROR)?;
        if count > MAX_RANGES {
            return Err("一次最多读取 32 段选中文字".into());
        }
        for i in 0..count {
            request.check()?;
            let range = ranges.GetElement(i).map_err(|_| READ_ERROR)?;
            // 单个插入光标也可能作为零宽选区返回。
            if range
                .CompareEndpoints(
                    TextPatternRangeEndpoint_Start,
                    &range,
                    TextPatternRangeEndpoint_End,
                )
                .map_err(|_| READ_ERROR)?
                >= 0
            {
                continue;
            }
            request.check()?;
            let value = range
                .GetText((MAX_BYTES + 1) as i32)
                .map_err(|_| READ_ERROR)?;
            append_range(&mut text, &value)?;
        }
    }
    Ok(if text.is_empty() {
        Selection::Empty
    } else {
        Selection::Text(text)
    })
}

fn append_range(text: &mut String, value: &[u16]) -> Result<(), String> {
    const TOO_LONG: &str = "选中的文字超过 64 KiB，请缩短选区";
    if value.is_empty() {
        return Ok(());
    }
    if value.len() > MAX_BYTES {
        return Err(TOO_LONG.into());
    }
    let part = String::from_utf16(value).map_err(|_| READ_ERROR)?;
    if text.len() + usize::from(!text.is_empty()) + part.len() > MAX_BYTES {
        return Err(TOO_LONG.into());
    }
    if !text.is_empty() {
        text.push('\n');
    }
    text.push_str(&part);
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn byte_limit_counts_separators_and_rejects_truncated_utf16() {
        let mut text = "a".repeat(MAX_BYTES - 4);
        append_range(&mut text, &[0x4e00]).unwrap();
        assert_eq!(text.len(), MAX_BYTES);
        assert!(append_range(&mut text, &[0x61]).is_err());
        assert_eq!(text.len(), MAX_BYTES);
        let mut text = String::new();
        assert!(append_range(&mut text, &vec![0x61; MAX_BYTES + 1]).is_err());
        assert!(text.is_empty());
    }

    #[test]
    fn disjoint_ranges_preserve_unicode_and_reject_partial_selections() {
        let mut text = String::new();
        append_range(&mut text, &[]).unwrap();
        append_range(&mut text, &"你好".encode_utf16().collect::<Vec<_>>()).unwrap();
        append_range(&mut text, &"😸".encode_utf16().collect::<Vec<_>>()).unwrap();
        assert_eq!(text, "你好\n😸");
        assert!(append_range(&mut text, &[0xd800]).is_err());
        assert!(append_range(&mut text, &vec![0x4e00; MAX_BYTES / 3]).is_err());
        assert_eq!(text, "你好\n😸");
    }
}

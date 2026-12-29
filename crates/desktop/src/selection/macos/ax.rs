//! 只封装查询类 AX 接口。每次调用只持有本次查询创建的对象，不修改进程全局超时。

use core_foundation::{
    array::{CFArray, CFArrayRef},
    base::{CFIndex, CFRange, CFType, CFTypeID, CFTypeRef, TCFType},
    boolean::CFBoolean,
    number::CFNumber,
    string::{CFString, CFStringGetCharacters, CFStringRef},
    url::{CFURL, CFURLCreateWithString},
};
use std::{
    path::PathBuf,
    ptr,
    time::{Duration, Instant},
};

const TIMEOUT: &str = "前台应用响应较慢，请重新选择后再试";
const PERMISSION: &str = "请在系统设置 → 隐私与安全性 → 辅助功能中允许 RTools 读取选区";
const INVALID: &str = "前台应用返回的选区不可用";
const MAX_TEXT: usize = 64 * 1024;

// AXUIElementRef 是 CF 对象指针。所有传入的对象先由 Element::new 验证类型。
#[link(name = "ApplicationServices", kind = "framework")]
unsafe extern "C" {
    fn AXIsProcessTrusted() -> u8;
    fn AXUIElementGetTypeID() -> CFTypeID;
    fn AXUIElementCreateApplication(pid: i32) -> CFTypeRef;
    fn AXUIElementSetMessagingTimeout(element: CFTypeRef, timeout: f32) -> i32;
    fn AXUIElementCopyAttributeValue(
        element: CFTypeRef,
        name: CFStringRef,
        value: *mut CFTypeRef,
    ) -> i32;
    fn AXUIElementCopyAttributeValues(
        element: CFTypeRef,
        name: CFStringRef,
        start: CFIndex,
        count: CFIndex,
        values: *mut CFArrayRef,
    ) -> i32;
}

fn available(code: i32) -> Result<bool, String> {
    match code {
        0 => Ok(true),
        // 不支持该属性、未实现或当前无值是正常的空选区。
        -25205 | -25208 | -25212 => Ok(false),
        -25211 => Err(PERMISSION.into()),
        -25204 => Err(TIMEOUT.into()),
        _ => Err(INVALID.into()),
    }
}

#[derive(Clone, PartialEq)]
pub(super) struct Element {
    value: CFType,
    deadline: Instant,
}

impl Element {
    pub(super) fn application(pid: i32) -> Result<Self, String> {
        // SAFETY: 无参数，仅查询权限，绝不请求弹窗。
        if unsafe { AXIsProcessTrusted() } == 0 {
            return Err(PERMISSION.into());
        }
        // SAFETY: PID 来自 NSWorkspace 的本次前台应用快照。Create 返回归调用方所有。
        let app = unsafe { AXUIElementCreateApplication(pid) };
        if app.is_null() {
            return Err(INVALID.into());
        }
        // SAFETY: 上面已经检查非空，CFType 接管 Create 引用，离开作用域时释放。
        let value = unsafe { CFType::wrap_under_create_rule(app) };
        Self::new(value, Instant::now() + Duration::from_millis(800))
    }

    fn new(value: CFType, deadline: Instant) -> Result<Self, String> {
        // SAFETY: AXUIElementGetTypeID 不接收参数。检查后才将 CFType 作为 AX 元素使用。
        if value.type_of() != unsafe { AXUIElementGetTypeID() } {
            return Err(INVALID.into());
        }
        // SAFETY: value 持有有效的非系统级 AX 元素，仅限制它自己的跨进程消息。
        if unsafe { AXUIElementSetMessagingTimeout(value.as_CFTypeRef(), 0.18) } != 0 {
            return Err(INVALID.into());
        }
        Ok(Self { value, deadline })
    }

    fn reference(&self) -> Result<CFTypeRef, String> {
        if Instant::now() >= self.deadline {
            return Err(TIMEOUT.into());
        }
        Ok(self.value.as_CFTypeRef())
    }

    fn attribute(&self, key: &str) -> Result<Option<CFType>, String> {
        let name = CFString::new(key);
        let mut value = ptr::null();
        // SAFETY: 两个对象均覆盖调用期，value 是有效的输出地址。
        let code = unsafe {
            AXUIElementCopyAttributeValue(self.reference()?, name.as_concrete_TypeRef(), &mut value)
        };
        if !available(code)? || value.is_null() {
            return Ok(None);
        }
        // SAFETY: Copy 成功且输出非空。以 Create 规则接管并由 CFType 释放。
        Ok(Some(unsafe { CFType::wrap_under_create_rule(value) }))
    }

    pub(super) fn element(&self, key: &str) -> Result<Option<Self>, String> {
        self.attribute(key)?
            .map(|value| Self::new(value, self.deadline))
            .transpose()
    }

    pub(super) fn flag(&self, key: &str) -> Result<bool, String> {
        match self.attribute(key)? {
            None => Ok(false),
            Some(value) => value
                .downcast::<CFBoolean>()
                .map(bool::from)
                .or_else(|| value.downcast_into::<CFNumber>()?.to_i32().map(|n| n != 0))
                .ok_or(INVALID.into()),
        }
    }

    pub(super) fn text(&self, key: &str) -> Result<Option<String>, String> {
        self.attribute(key)?
            .and_then(|v| v.downcast_into::<CFString>())
            .map(|s| bounded_string(&s))
            .transpose()
    }

    pub(super) fn local_path(&self) -> Result<Option<PathBuf>, String> {
        Ok(self.attribute("AXURL")?.and_then(local_path))
    }

    /// 最多请求 count 个项目，不从大型文件列表复制整个子树。
    pub(super) fn children(&self, key: &str, count: usize) -> Result<Vec<Self>, String> {
        let name = CFString::new(key);
        let mut values = ptr::null();
        // SAFETY: 只用于 AX 元素数组，索引从 0 开始，values 在本次调用期间可写。
        let code = unsafe {
            AXUIElementCopyAttributeValues(
                self.reference()?,
                name.as_concrete_TypeRef(),
                0,
                count as CFIndex,
                &mut values,
            )
        };
        // 有些控件的空数组从 0 读取时会返回 kAXErrorIllegalArgument。
        if code == -25201 || !available(code)? || values.is_null() {
            return Ok(Vec::new());
        }
        // SAFETY: 成功的 Copy 返回 CF 对象数组，持有它直到所有子元素已独立引用。
        let array = unsafe { CFArray::<CFType>::wrap_under_create_rule(values) };
        array
            .iter()
            .take(count)
            .map(|item| Self::new((*item).clone(), self.deadline))
            .collect()
    }
}

fn local_path(value: CFType) -> Option<PathBuf> {
    // 仅识别 AXURL。部分控件以字符串提供，绝不把名称或标签拼接为文件路径。
    let url = match value.downcast::<CFURL>() {
        Some(url) => url,
        None => {
            let string = value.downcast_into::<CFString>()?;
            if string.char_len() > 16 * 1024 {
                return None;
            }
            // SAFETY: string 覆盖整个调用，空分配器和基准 URL 表示使用默认值。
            let raw = unsafe {
                CFURLCreateWithString(ptr::null(), string.as_concrete_TypeRef(), ptr::null())
            };
            if raw.is_null() {
                return None;
            }
            // SAFETY: Create 返回的非空引用交给 CFURL，作用域结束自动释放。
            unsafe { CFURL::wrap_under_create_rule(raw) }
        }
    };
    let raw = bounded_string(&url.get_string()).ok()?;
    if !(raw.starts_with("file:///") || raw.starts_with("file://localhost/"))
        || raw.contains(['\0', '?', '#'])
        || raw.contains("%00")
    {
        return None;
    }
    url.to_path().filter(|p| p.is_absolute())
}

fn bounded_string(value: &CFString) -> Result<String, String> {
    let length = value.char_len();
    let too_long = "选中文字超过 64 KiB，请缩小选择范围";
    if length as usize > MAX_TEXT {
        return Err(too_long.into());
    }
    if length == 0 {
        return Ok(String::new());
    }
    let mut buf = vec![0; length as usize];
    // SAFETY: length 是该不可变字符串的 UTF-16 单元数，输出缓冲区恰好等长。
    unsafe {
        CFStringGetCharacters(
            value.as_concrete_TypeRef(),
            CFRange {
                location: 0,
                length,
            },
            buf.as_mut_ptr(),
        );
    }
    let text = String::from_utf16(&buf).map_err(|_| INVALID.to_owned())?;
    if text.len() > MAX_TEXT {
        return Err(too_long.into());
    }
    Ok(text)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn text_limit_is_utf8_bytes_and_never_truncates() {
        for text in [String::new(), "🙂中文\n".into(), "x".repeat(MAX_TEXT)] {
            assert_eq!(bounded_string(&CFString::new(&text)).unwrap(), text);
        }
        for text in ["x".repeat(MAX_TEXT + 1), "文".repeat(MAX_TEXT / 3 + 1)] {
            assert!(bounded_string(&CFString::new(&text)).is_err());
        }
    }

    #[test]
    fn missing_attributes_are_distinct_from_denied_access_or_timeout() {
        for missing in [-25205, -25208, -25212] {
            assert_eq!(available(missing), Ok(false));
        }
        assert_eq!(available(-25211).unwrap_err(), PERMISSION);
        assert_eq!(available(-25204).unwrap_err(), TIMEOUT);
        assert!(
            Element::new(
                CFString::new("not an AX element").into_CFType(),
                Instant::now()
            )
            .is_err()
        );
    }

    #[test]
    fn only_absolute_local_file_urls_are_decoded_without_opening_them() {
        let path = PathBuf::from("/tmp/RTools 测试%23.txt");
        let url = CFURL::from_path(&path, false).unwrap();
        let string = url.get_string().into_CFType();
        assert_eq!(local_path(url.into_CFType()), Some(path.clone()));
        assert_eq!(local_path(string), Some(path));
        for other in [
            "https://example.org/a",
            "file://example.org/a",
            "file:///tmp/a%00b",
            "tmp/a",
        ] {
            assert!(local_path(CFString::new(other).into_CFType()).is_none());
        }
    }
}

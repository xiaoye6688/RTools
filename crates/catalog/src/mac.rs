use crate::App;
use objc2::{AnyThread, rc::autoreleasepool};
use objc2_app_kit::{NSBitmapImageFileType, NSBitmapImageRep, NSWorkspace};
use objc2_foundation::{
    NSArray, NSDictionary, NSFileManager, NSPoint, NSRect, NSSize, NSString, NSURL,
};
use std::{
    collections::HashSet,
    fs,
    path::{Path, PathBuf},
};

fn scan_dir(root: &Path, recurse: bool, seen: &mut HashSet<PathBuf>, out: &mut Vec<App>) {
    let Ok(items) = fs::read_dir(root) else {
        return;
    };
    for item in items.flatten() {
        // Use only real app directories. A symlink must not hide or authorize the destination.
        if !item.file_type().is_ok_and(|t| t.is_dir())
            || item.file_name().as_encoded_bytes().starts_with(b".")
        {
            continue;
        }
        let path = item.path();
        if !path
            .extension()
            .is_some_and(|s| s.eq_ignore_ascii_case("app"))
        {
            if recurse {
                scan_dir(&path, false, seen, out);
            }
            continue;
        }
        let Ok(canonical) = path.canonicalize() else {
            continue;
        };
        if !seen.insert(canonical) {
            continue;
        }
        let Some(target) = path.to_str() else {
            continue;
        };
        let display = NSFileManager::defaultManager()
            .displayNameAtPath(&NSString::from_str(target))
            .to_string();
        let name = display.strip_suffix(".app").unwrap_or(&display);
        out.push(App::new(name, target));
    }
}

pub fn scan_apps() -> Vec<App> {
    autoreleasepool(|_| {
        let mut apps = Vec::new();
        let mut seen = HashSet::new();
        for path in [
            "/Applications",
            "/System/Applications",
            "/System/Cryptexes/App/System/Applications",
        ] {
            scan_dir(Path::new(path), true, &mut seen, &mut apps);
        }
        if let Some(home) = std::env::var_os("HOME") {
            scan_dir(
                &PathBuf::from(home).join("Applications"),
                true,
                &mut seen,
                &mut apps,
            );
        }
        apps
    })
}

pub fn system_apps() -> Vec<App> {
    [
        ("访达", "/System/Library/CoreServices/Finder.app"),
        ("系统设置", "/System/Applications/System Settings.app"),
        ("终端", "/System/Applications/Utilities/Terminal.app"),
        (
            "活动监视器",
            "/System/Applications/Utilities/Activity Monitor.app",
        ),
        (
            "磁盘工具",
            "/System/Applications/Utilities/Disk Utility.app",
        ),
        (
            "系统信息",
            "/System/Applications/Utilities/System Information.app",
        ),
        ("计算器", "/System/Applications/Calculator.app"),
        ("文本编辑", "/System/Applications/TextEdit.app"),
        ("截屏", "/System/Applications/Utilities/Screenshot.app"),
        ("控制台", "/System/Applications/Utilities/Console.app"),
        (
            "钥匙串访问",
            "/System/Applications/Utilities/Keychain Access.app",
        ),
    ]
    .into_iter()
    .filter(|(_, path)| Path::new(path).is_dir())
    .map(|(name, path)| App::new(name, path))
    .collect()
}

fn is_local(target: &str) -> bool {
    let path = Path::new(target);
    path.is_absolute() && path.exists()
}

pub fn icon_png(target: &str, size: u32) -> Option<Vec<u8>> {
    if !is_local(target) {
        return None;
    }
    autoreleasepool(|_| {
        let icon = NSWorkspace::sharedWorkspace().iconForFile(&NSString::from_str(target));
        let mut bounds = NSRect::new(NSPoint::new(0., 0.), NSSize::new(size.into(), size.into()));
        // SAFETY: the proposed bounds remain valid for the call. Request no custom drawing hints.
        let image = unsafe { icon.CGImageForProposedRect_context_hints(&mut bounds, None, None)? };
        let rep = NSBitmapImageRep::initWithCGImage(NSBitmapImageRep::alloc(), &image);
        // SAFETY: an empty property dictionary requests the default PNG encoder options.
        let data = unsafe {
            rep.representationUsingType_properties(
                NSBitmapImageFileType::PNG,
                &NSDictionary::new(),
            )?
        };
        Some(data.to_vec())
    })
}

pub fn open(target: &str) -> Result<(), String> {
    if !is_local(target) {
        return Err(rtools_i18n::tr("应用或文件已失效，请刷新列表").into());
    }
    autoreleasepool(|_| {
        let url = NSURL::fileURLWithPath(&NSString::from_str(target));
        NSWorkspace::sharedWorkspace()
            .openURL(&url)
            .then_some(())
            .ok_or_else(|| rtools_i18n::tr("macOS 无法打开该项目").into())
    })
}

pub fn reveal(target: &str) -> Result<(), String> {
    if !is_local(target) {
        return Err(rtools_i18n::tr("文件位置不可用").into());
    }
    autoreleasepool(|_| {
        let url = NSURL::fileURLWithPath(&NSString::from_str(target));
        NSWorkspace::sharedWorkspace()
            .activateFileViewerSelectingURLs(&NSArray::from_retained_slice(&[url]));
        Ok(())
    })
}

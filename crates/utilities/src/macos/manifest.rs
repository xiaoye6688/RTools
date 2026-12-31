//! 用主线程的 NSOpenPanel 选择本地文件。回调只传出路径，文件检查仍在工作线程。

use crate::{
    MAX_INPUT_FILES,
    selected_files::{is_background_image, matches_extension},
};
use block2::RcBlock;
use dispatch2::DispatchQueue;
use objc2::{
    DefinedClass, MainThreadMarker, MainThreadOnly, define_class, msg_send,
    rc::Retained,
    runtime::{AnyObject, ProtocolObject},
};
use objc2_app_kit::{
    NSApplication, NSModalResponse, NSModalResponseCancel, NSModalResponseOK, NSOpenPanel,
    NSOpenSavePanelDelegate,
};
use objc2_foundation::{NSObject, NSObjectProtocol, NSString, NSURL};
use rtools_i18n::{tr, trf};
use std::{path::PathBuf, sync::mpsc};

enum Filter {
    Manifest,
    Settings,
    Folder,
    Image,
    Files(Vec<String>),
}

impl Filter {
    fn enabled_url(&self, url: &NSURL) -> bool {
        if !url.isFileURL() {
            return false;
        }
        if url.hasDirectoryPath() {
            return true;
        }
        match self {
            Self::Folder => false,
            Self::Manifest => url
                .to_file_path()
                .is_some_and(|path| crate::is_plugin_source(&path)),
            Self::Settings => url
                .to_file_path()
                .is_some_and(|path| crate::selected_files::is_settings_file(&path)),
            Self::Image => url
                .to_file_path()
                .is_some_and(|path| is_background_image(&path)),
            Self::Files(extensions) => url
                .to_file_path()
                .is_some_and(|path| matches_extension(&path, extensions)),
        }
    }
}

define_class!(
    // SAFETY: NSObject 无额外子类约束，筛选规则归此主线程委托独立持有。
    #[unsafe(super(NSObject))]
    #[thread_kind = MainThreadOnly]
    #[ivars = Filter]
    struct RToolsFileFilter;

    // SAFETY: 继承 NSObject 的协议实现。
    unsafe impl NSObjectProtocol for RToolsFileFilter {}

    // SAFETY: 签名与面板委托一致。URL 仅在回调期间借用，不进行磁盘访问。
    unsafe impl NSOpenSavePanelDelegate for RToolsFileFilter {
        #[unsafe(method(panel:shouldEnableURL:))]
        fn should_enable(&self, _sender: &AnyObject, url: &NSURL) -> bool {
            self.ivars().enabled_url(url)
        }
    }
);

fn selection(panel: &NSOpenPanel, response: NSModalResponse) -> Result<Vec<PathBuf>, String> {
    if response == NSModalResponseCancel {
        return Ok(Vec::new());
    }
    if response != NSModalResponseOK {
        return Err(tr("系统未能显示文件选择窗口").into());
    }
    let urls = panel.URLs();
    let count = urls.count();
    if count == 0 {
        return Err(tr("没有可用的文件路径").into());
    }
    if count > MAX_INPUT_FILES {
        return Err(trf!("一次最多选择 {} 个文件", MAX_INPUT_FILES));
    }
    (0..count)
        .map(|index| {
            let url = urls.objectAtIndex(index);
            if !url.isFileURL() {
                return Err(tr("请选择本地文件").into());
            }
            url.to_file_path()
                .ok_or_else(|| tr("无法获取本地路径").into())
        })
        .collect()
}

pub(crate) fn choose_plugin_manifest() -> Result<Option<PathBuf>, String> {
    Ok(choose(Filter::Manifest)?.pop())
}

pub(crate) fn choose_search_folder() -> Result<Option<PathBuf>, String> {
    Ok(choose(Filter::Folder)?.pop())
}

pub(crate) fn choose_settings_file() -> Result<Option<PathBuf>, String> {
    Ok(choose(Filter::Settings)?.pop())
}

pub(crate) fn choose_background_image() -> Result<Option<PathBuf>, String> {
    Ok(choose(Filter::Image)?.pop())
}

pub(crate) fn choose_plugin_files(extensions: &[String]) -> Result<Vec<PathBuf>, String> {
    choose(Filter::Files(extensions.to_vec()))
}

fn choose(filter: Filter) -> Result<Vec<PathBuf>, String> {
    if MainThreadMarker::new().is_some() {
        return Err(tr(
            if matches!(filter, Filter::Image | Filter::Settings | Filter::Folder) {
                "系统未能显示文件选择窗口"
            } else {
                "请在后台线程调用插件选择器"
            },
        )
        .into());
    }
    let (reply, receive) = mpsc::sync_channel(1);
    DispatchQueue::main().exec_async(move || {
        let Some(mtm) = MainThreadMarker::new() else {
            let _ = reply.try_send(Err(tr("未能在主线程打开文件选择窗口").into()));
            return;
        };
        let parent = NSApplication::sharedApplication(mtm).keyWindow();
        let panel = NSOpenPanel::openPanel(mtm);
        let multiple = matches!(filter, Filter::Files(_));
        let message = match &filter {
            Filter::Folder => tr("选择文件夹"),
            Filter::Settings => tr("导入配置文件"),
            Filter::Image => tr("请选择 PNG 或 JPEG 图片"),
            Filter::Files(_) => tr("选择要交给插件的本地文件"),
            Filter::Manifest => tr("请选择 uTools 插件目录、plugin.json、.upx 或 .zip 文件。"),
        };
        panel.setMessage(Some(&NSString::from_str(message)));
        panel.setPrompt(Some(&NSString::from_str(tr("选择"))));
        panel.setCanChooseFiles(!matches!(filter, Filter::Folder));
        panel.setCanChooseDirectories(matches!(filter, Filter::Folder));
        panel.setCanCreateDirectories(false);
        panel.setCanDownloadUbiquitousContents(false);
        panel.setAllowsMultipleSelection(multiple);
        panel.setResolvesAliases(false);

        let allocated = RToolsFileFilter::alloc(mtm).set_ivars(filter);
        // SAFETY: 筛选条件已初始化，使用 NSObject 的 init，Retained 持有到面板关闭。
        let filter: Retained<RToolsFileFilter> = unsafe { msg_send![super(allocated), init] };
        // SAFETY: 面板弱引用委托，完成回调持有强引用直至解除关联。
        unsafe { panel.setDelegate(Some(ProtocolObject::from_ref(&*filter))) };
        let displayed = panel.clone();
        let handler = RcBlock::new(move |response: NSModalResponse| {
            let _keep_alive = &filter;
            // SAFETY: AppKit 在主线程完成选择，面板和委托在此回调结束前均有效。
            unsafe { displayed.setDelegate(None) };
            let _ = reply.try_send(selection(&displayed, response));
        });
        if let Some(parent) = parent {
            panel.beginSheetModalForWindow_completionHandler(&parent, &handler);
        } else {
            panel.beginWithCompletionHandler(&handler);
        }
    });
    receive.recv().map_err(|_| tr("文件选择窗口已关闭"))?
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn native_filter_allows_navigation_manifest_and_archives() {
        objc2::rc::autoreleasepool(|_| {
            let dir = std::env::temp_dir().join("本地插件");
            let folder = NSURL::from_directory_path(&dir).unwrap();
            let manifest = NSURL::from_file_path(dir.join("plugin.json")).unwrap();
            let script = NSURL::from_file_path(dir.join("preload.js")).unwrap();
            let filter = Filter::Manifest;
            assert!(filter.enabled_url(&folder));
            assert!(filter.enabled_url(&manifest));
            for file in ["sample.upx", "sample.ZIP"] {
                assert!(filter.enabled_url(&NSURL::from_file_path(dir.join(file)).unwrap()));
            }
            assert!(!filter.enabled_url(&script));
        });
    }

    #[test]
    fn file_filter_keeps_navigation_and_matches_extensions_case_insensitively() {
        objc2::rc::autoreleasepool(|_| {
            let dir = std::env::temp_dir().join("本地插件");
            let folder = NSURL::from_directory_path(&dir).unwrap();
            let image = NSURL::from_file_path(dir.join("测试.PNG")).unwrap();
            let other = NSURL::from_file_path(dir.join("测试.png.txt")).unwrap();
            let filter = Filter::Files(vec!["jpg".into(), "png".into()]);
            assert!(Filter::Image.enabled_url(&folder));
            assert!(Filter::Image.enabled_url(&image));
            assert!(!Filter::Image.enabled_url(&other));
            let json = NSURL::from_file_path(dir.join("配置.JSON")).unwrap();
            assert!(Filter::Settings.enabled_url(&folder));
            assert!(Filter::Settings.enabled_url(&json));
            assert!(!Filter::Settings.enabled_url(&other));
            assert!(filter.enabled_url(&folder));
            assert!(filter.enabled_url(&image));
            assert!(!filter.enabled_url(&other));
            assert!(Filter::Files(Vec::new()).enabled_url(&other));
        });
    }
}

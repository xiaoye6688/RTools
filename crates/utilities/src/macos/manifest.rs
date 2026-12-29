//! 使用主线程的 NSOpenPanel 选择单个清单。回调只传出路径，文件检查仍在工作线程。

use block2::RcBlock;
use dispatch2::DispatchQueue;
use objc2::{
    MainThreadMarker, MainThreadOnly, define_class, msg_send,
    rc::Retained,
    runtime::{AnyObject, ProtocolObject},
};
use objc2_app_kit::{
    NSApplication, NSModalResponse, NSModalResponseCancel, NSModalResponseOK, NSOpenPanel,
    NSOpenSavePanelDelegate,
};
use objc2_foundation::{NSObject, NSObjectProtocol, NSURL, ns_string};
use std::{path::PathBuf, sync::mpsc};

define_class!(
    // SAFETY: 无实例变量的 NSObject 子类，仅供主线程的面板使用。
    #[unsafe(super(NSObject))]
    #[thread_kind = MainThreadOnly]
    struct RToolsManifestFilter;

    // SAFETY: 继承 NSObject 的协议实现。
    unsafe impl NSObjectProtocol for RToolsManifestFilter {}

    // SAFETY: 签名与面板委托一致。URL 仅在回调期间借用，不进行磁盘访问。
    unsafe impl NSOpenSavePanelDelegate for RToolsManifestFilter {
        #[unsafe(method(panel:shouldEnableURL:))]
        fn should_enable(&self, _sender: &AnyObject, url: &NSURL) -> bool {
            enabled_url(url)
        }
    }
);

fn enabled_url(url: &NSURL) -> bool {
    url.isFileURL()
        && (url.hasDirectoryPath()
            || url.lastPathComponent().as_deref() == Some(ns_string!("plugin.json")))
}

fn selection(panel: &NSOpenPanel, response: NSModalResponse) -> Result<Option<PathBuf>, String> {
    if response == NSModalResponseCancel {
        return Ok(None);
    }
    if response != NSModalResponseOK {
        return Err("系统未能显示文件选择窗口".into());
    }
    panel
        .URL()
        .filter(|url| url.isFileURL())
        .and_then(|url| url.to_file_path())
        .map(Some)
        .ok_or_else(|| "无法获取插件清单的本地路径".into())
}

pub(crate) fn choose_plugin_manifest() -> Result<Option<PathBuf>, String> {
    if MainThreadMarker::new().is_some() {
        return Err("请在后台线程调用插件选择器".into());
    }
    let (reply, receive) = mpsc::sync_channel(1);
    DispatchQueue::main().exec_async(move || {
        let Some(mtm) = MainThreadMarker::new() else {
            let _ = reply.try_send(Err("未能在主线程打开文件选择窗口".into()));
            return;
        };
        let parent = NSApplication::sharedApplication(mtm).keyWindow();
        let panel = NSOpenPanel::openPanel(mtm);
        panel.setMessage(Some(ns_string!(
            "请选择 uTools 插件目录中的 plugin.json 文件"
        )));
        panel.setPrompt(Some(ns_string!("选择")));
        panel.setCanChooseFiles(true);
        panel.setCanChooseDirectories(false);
        panel.setCanCreateDirectories(false);
        panel.setCanDownloadUbiquitousContents(false);
        panel.setAllowsMultipleSelection(false);
        panel.setResolvesAliases(false);

        // SAFETY: 主线程初始化无自定义状态的 NSObject 子类，返回值由 Retained 管理。
        let filter: Retained<RToolsManifestFilter> =
            unsafe { msg_send![RToolsManifestFilter::alloc(mtm), init] };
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
    receive.recv().map_err(|_| "文件选择窗口已关闭")?
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn native_filter_allows_navigation_and_only_the_manifest_name() {
        objc2::rc::autoreleasepool(|_| {
            let dir = std::env::temp_dir().join("本地插件");
            let folder = NSURL::from_directory_path(&dir).unwrap();
            let manifest = NSURL::from_file_path(dir.join("plugin.json")).unwrap();
            let script = NSURL::from_file_path(dir.join("preload.js")).unwrap();
            assert!(enabled_url(&folder));
            assert!(enabled_url(&manifest));
            assert!(!enabled_url(&script));
        });
    }
}

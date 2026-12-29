//! 只处理默认接口已连接的 Wi-Fi。自动检测不主动申请权限，也不访问钥匙串。

use dispatch2::DispatchQueue;
use objc2::{
    DefinedClass, MainThreadMarker, MainThreadOnly, class, define_class, msg_send,
    rc::{Retained, autoreleasepool},
    runtime::{AnyClass, AnyObject},
};
use objc2_foundation::{NSData, NSObject, NSString};
use std::{
    cell::RefCell,
    ptr,
    sync::{Arc, Weak, mpsc},
    time::Duration,
};

const PERMISSION: &str = "请允许 RTools 使用定位服务以读取 Wi-Fi 名称，或手动填写";
const UNAVAILABLE: &str = "未获取到 Wi-Fi 名称，请检查网络和定位权限，或手动填写";
const CHANGED: &str = "当前 Wi-Fi 与填写的名称不一致，请重新读取或手动填写";
const NO_PASSWORD: &str = "未找到已保存的 Wi-Fi 密码，请手动填写";

#[link(name = "CoreWLAN", kind = "framework")]
unsafe extern "C" {
    fn CWKeychainFindWiFiPassword(
        domain: isize,
        ssid: *const NSData,
        password: *mut *const NSString,
    ) -> i32;
}

#[link(name = "CoreLocation", kind = "framework")]
unsafe extern "C" {
    #[link_name = "OBJC_CLASS_$_CLLocationManager"]
    static LOCATION_MANAGER: AnyClass;
}

pub(super) fn current_ssid() -> Result<String, String> {
    autoreleasepool(|_| {
        // SAFETY: 使用 CoreWLAN 公开的单例和默认接口，Retained 在池释放前持有返回对象。
        let data: Option<Retained<NSData>> = unsafe {
            let client: Retained<AnyObject> = msg_send![class!(CWWiFiClient), sharedWiFiClient];
            let interface: Option<Retained<AnyObject>> = msg_send![&client, interface];
            let interface = interface.ok_or(UNAVAILABLE)?;
            msg_send![&interface, ssidData]
        };
        // 二维码按 UTF-8 编码。禁止替换无效字节、去掉空格或更改网络名称。
        let data = data.filter(|value| !value.is_empty()).ok_or(UNAVAILABLE)?;
        String::from_utf8(data.to_vec()).map_err(|_| UNAVAILABLE.into())
    })
}

// macOS 要求调用方具备定位授权才能获取 SSID。只申请权限，不订阅或查询坐标。
type Reply = Weak<mpsc::SyncSender<i32>>;
const UNDECIDED: i32 = 0;
const AUTHORIZED: i32 = 3;

define_class!(
    // SAFETY: 委托仅在主线程创建和使用，回调签名遵循 CLLocationManagerDelegate。
    #[unsafe(super(NSObject))]
    #[thread_kind = MainThreadOnly]
    #[ivars = Reply]
    struct RToolsWiFiDelegate;

    impl RToolsWiFiDelegate {
        #[unsafe(method(locationManagerDidChangeAuthorization:))]
        fn changed(&self, manager: &AnyObject) {
            let status = authorization(manager);
            if status != UNDECIDED && let Some(reply) = self.ivars().upgrade() {
                let _ = reply.try_send(status);
            }
        }
    }
);

fn authorization(manager: &AnyObject) -> i32 {
    // SAFETY: 只传入 CLLocationManager，macOS 11 起实例属性的返回类型为 C int。
    unsafe { msg_send![manager, authorizationStatus] }
}

struct Prompt {
    _manager: Retained<AnyObject>,
    delegate: Retained<RToolsWiFiDelegate>,
}

thread_local! {
    // CLLocationManager 弱引用委托，两者在结果或超时到达前都由主线程持有。
    static PROMPT: RefCell<Option<Prompt>> = const { RefCell::new(None) };
}

fn ask(reply: Reply) {
    let (Some(mtm), Some(sender)) = (MainThreadMarker::new(), reply.upgrade()) else {
        return;
    };
    // SAFETY: 主线程初始化公开的 CLLocationManager，new 返回持有的实例。
    let manager: Retained<AnyObject> = unsafe { msg_send![&LOCATION_MANAGER, new] };
    let status = authorization(&manager);
    if status != UNDECIDED {
        let _ = sender.try_send(status);
        return;
    }
    let allocated = RToolsWiFiDelegate::alloc(mtm).set_ivars(reply);
    // SAFETY: 继承 NSObject 的 init，委托与 manager 同在主线程。
    let delegate: Retained<RToolsWiFiDelegate> = unsafe { msg_send![super(allocated), init] };
    // SAFETY: 委托实现授权回调，调用后由 PROMPT 持有。不会调用 startUpdatingLocation。
    unsafe {
        let _: () = msg_send![&manager, setDelegate: &*delegate];
        let _: () = msg_send![&manager, requestWhenInUseAuthorization];
    }
    PROMPT.set(Some(Prompt {
        _manager: manager,
        delegate,
    }));
}

/// 仅供点击读取名称的后台任务使用，不阻塞主线程的授权回调。
pub(super) fn request_ssid() -> Result<String, String> {
    if MainThreadMarker::new().is_some() {
        return Err(UNAVAILABLE.into());
    }
    if let Ok(name) = current_ssid() {
        return Ok(name);
    }
    let (sender, receiver) = mpsc::sync_channel(1);
    let sender = Arc::new(sender);
    let reply = Arc::downgrade(&sender);
    DispatchQueue::main().exec_async(move || ask(reply));
    let status = receiver.recv_timeout(Duration::from_secs(30));
    drop(sender);
    DispatchQueue::main().exec_async(|| {
        // 过期任务只释放自己的授权弹窗，不影响下一次读取。
        PROMPT.with_borrow_mut(|slot| {
            slot.take_if(|prompt| prompt.delegate.ivars().strong_count() == 0);
        });
    });
    match status {
        Ok(AUTHORIZED) => current_ssid(),
        Ok(_) => Err(PERMISSION.into()),
        Err(_) => Err("未完成定位授权，请重试或手动填写 Wi-Fi 名称".into()),
    }
}

pub(super) fn current_password(ssid: &str) -> Result<String, String> {
    checked_password(ssid, current_ssid, || {
        autoreleasepool(|_| {
            let network = NSData::with_bytes(ssid.as_bytes());
            read_password(|domain| {
                let mut value = ptr::null();
                // SAFETY: SSID 字节的生命周期覆盖同步查询。返回的 NSString 为借用，
                // 在本次自动释放池内复制；不释放由系统管理的返回对象。
                unsafe {
                    let status = CWKeychainFindWiFiPassword(domain, &*network, &mut value);
                    if status == 0 {
                        Ok(value.as_ref().map(ToString::to_string).unwrap_or_default())
                    } else {
                        Err(status)
                    }
                }
            })
        })
    })
}

fn checked_password(
    ssid: &str,
    connected: impl Fn() -> Result<String, String>,
    fetch: impl FnOnce() -> Result<String, String>,
) -> Result<String, String> {
    if ssid.is_empty() || connected()? != ssid {
        return Err(CHANGED.into());
    }
    let password = fetch()?;
    // 钥匙串授权可能需要一段时间。期间若网络变化，丢弃结果。
    if connected()? != ssid {
        return Err(CHANGED.into());
    }
    Ok(password)
}

fn read_password(mut find: impl FnMut(isize) -> Result<String, i32>) -> Result<String, String> {
    const USER: isize = 1;
    const SYSTEM: isize = 2;
    const NOT_FOUND: i32 = -25300;
    // 仅在用户钥匙串没有此项时查询同一 SSID 的系统钥匙串。取消、拒绝均不可重试。
    let result = match find(USER) {
        Err(NOT_FOUND) => find(SYSTEM),
        other => other,
    };
    match result {
        Ok(value) if !value.is_empty() => Ok(value),
        Ok(_) | Err(NOT_FOUND) => Err(NO_PASSWORD.into()),
        Err(-128) => Err("已取消钥匙串授权，可手动填写密码".into()),
        Err(_) => Err("无法从钥匙串读取 Wi-Fi 密码，请手动填写".into()),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::cell::Cell;

    #[test]
    fn network_must_match_before_and_after_authorization() {
        let never = || panic!("不能查询其他网络");
        assert!(checked_password("A", || Ok("A ".into()), never).is_err());
        let changed = Cell::new(false);
        let network = || Ok(if changed.replace(true) { "B" } else { "A" }.into());
        assert!(checked_password("A", network, || Ok("fixture".into())).is_err());
    }

    #[test]
    fn refusal_or_cancellation_never_prompts_a_second_time() {
        for status in [-128, -25293, -25308] {
            let mut calls = 0;
            let result = read_password(|_| {
                calls += 1;
                Err(status)
            });
            assert!(result.is_err());
            assert_eq!(calls, 1);
        }
    }

    #[test]
    fn only_missing_items_fall_back_to_the_system_domain() {
        let result = read_password(|domain| match domain {
            1 => Err(-25300),
            2 => Ok(" fixture ".into()),
            _ => unreachable!(),
        });
        assert_eq!(result.unwrap(), " fixture ");
    }
}

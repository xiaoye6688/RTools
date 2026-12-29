//! Windows 仅处理当前联网的无线连接。自动填名不查询 BSSID 或保存的网络列表。

use ::windows::{
    Networking::Connectivity::NetworkInformation,
    Win32::System::WinRT::{RO_INIT_MULTITHREADED, RoInitialize, RoUninitialize},
    core::{GUID, PWSTR},
};
use roxmltree::Node;
use std::{
    fmt::Write as _,
    ptr::{null, null_mut},
};
use windows_sys::{
    Win32::{
        Foundation::{ERROR_ACCESS_DENIED, HANDLE},
        NetworkManagement::WiFi::{
            DOT11_AUTH_ALGO_RSNA_PSK, DOT11_AUTH_ALGO_WPA_PSK, DOT11_AUTH_ALGO_WPA3_SAE,
            WLAN_API_VERSION_2_0, WLAN_CONNECTION_ATTRIBUTES, WLAN_PROFILE_GET_PLAINTEXT_KEY,
            WlanCloseHandle, WlanFreeMemory, WlanGetProfile, WlanOpenHandle, WlanQueryInterface,
            wlan_connection_mode_profile, wlan_interface_state_connected,
            wlan_intf_opcode_current_connection,
        },
    },
    core::GUID as WlanGuid,
};

const MANUAL: &str = "未能获取当前 Wi-Fi 名称，请手动输入";
const NO_KEY: &str = "Windows 未提供可用的 Wi-Fi 密码，请手动输入";
const CHANGED: &str = "当前连接与所选 Wi-Fi 不一致，请重新获取名称";

struct Apartment;

impl Drop for Apartment {
    fn drop(&mut self) {
        // SAFETY: 成功初始化后才创建，同一工作线程上所有 WinRT 对象均已释放。
        unsafe { RoUninitialize() };
    }
}

#[derive(PartialEq)]
struct Connection {
    adapter: GUID,
    ssid: String,
}

fn connected() -> Result<Connection, String> {
    // SAFETY: 在阻塞工作线程同步调用，成功返回时由守卫配对释放。
    unsafe { RoInitialize(RO_INIT_MULTITHREADED) }.map_err(|_| MANUAL)?;
    let _apartment = Apartment;
    let profile = NetworkInformation::GetInternetConnectionProfile().map_err(|_| MANUAL)?;
    if !profile.IsWlanConnectionProfile().map_err(|_| MANUAL)? {
        return Err(MANUAL.into());
    }
    let name = profile
        .WlanConnectionProfileDetails()
        .and_then(|details| details.GetConnectedSsid())
        .map_err(|_| MANUAL)?;
    let ssid = String::from_utf16(&name).map_err(|_| MANUAL)?;
    let adapter = profile
        .NetworkAdapter()
        .and_then(|adapter| adapter.NetworkAdapterId())
        .map_err(|_| MANUAL)?;
    Ok(Connection { adapter, ssid })
}

pub(super) fn current_ssid() -> Result<String, String> {
    connected().map(|current| current.ssid)
}

pub(super) fn current_password(ssid: &str) -> Result<String, String> {
    let current = connected()?;
    if current.ssid != ssid {
        return Err(CHANGED.into());
    }
    let client = Client::open()?;
    let adapter = WlanGuid::from_u128(current.adapter.to_u128());
    let profile = client.active_profile(&adapter, ssid)?;
    let password = client.password(&adapter, &profile, ssid)?;
    // 系统权限提示期间可能发生断网、切换网卡或切换同名网络的配置。
    if connected()? != current || client.active_profile(&adapter, ssid)? != profile {
        return Err(CHANGED.into());
    }
    Ok(password)
}

struct Client(HANDLE);

impl Drop for Client {
    fn drop(&mut self) {
        // SAFETY: 唯一持有 WlanOpenHandle 成功返回的客户端句柄。
        unsafe { WlanCloseHandle(self.0, null()) };
    }
}

impl Client {
    fn open() -> Result<Self, String> {
        let mut handle = null_mut();
        let mut version = 0;
        // SAFETY: 两个输出指针在同步调用期间有效，保留参数为 NULL。
        let code =
            unsafe { WlanOpenHandle(WLAN_API_VERSION_2_0, null(), &mut version, &mut handle) };
        if code != 0 || handle.is_null() {
            return Err(NO_KEY.into());
        }
        Ok(Self(handle))
    }

    fn active_profile(&self, adapter: &WlanGuid, ssid: &str) -> Result<Vec<u16>, String> {
        let mut size = 0;
        let mut data = null_mut();
        // SAFETY: 仅查询当前联网网卡。输出参数在调用期间有效，成功后释放系统分配的结果。
        let code = unsafe {
            WlanQueryInterface(
                self.0,
                adapter,
                wlan_intf_opcode_current_connection,
                null(),
                &mut size,
                &mut data,
                null_mut(),
            )
        };
        if code == ERROR_ACCESS_DENIED {
            return Err("系统未授权访问当前 Wi-Fi，请手动输入密码".into());
        }
        if code != 0 || data.is_null() {
            return Err(CHANGED.into());
        }
        // SAFETY: 此查询的返回类型固定，长度足够时在释放返回块之前复制结构。
        let info = unsafe {
            let info = (size as usize >= size_of::<WLAN_CONNECTION_ATTRIBUTES>())
                .then(|| data.cast::<WLAN_CONNECTION_ATTRIBUTES>().read());
            WlanFreeMemory(data);
            info.ok_or(CHANGED)?
        };
        profile_for(&info, ssid)
    }

    fn password(&self, adapter: &WlanGuid, profile: &[u16], ssid: &str) -> Result<String, String> {
        if profile.last() != Some(&0) {
            return Err(NO_KEY.into());
        }
        let mut ptr = null_mut();
        let mut flags = WLAN_PROFILE_GET_PLAINTEXT_KEY;
        // SAFETY: 只接受 active_profile 返回的 NUL 结尾的当前配置名，在同步调用期间有效。
        let code = unsafe {
            WlanGetProfile(
                self.0,
                adapter,
                profile.as_ptr(),
                null(),
                &mut ptr,
                &mut flags,
                null_mut(),
            )
        };
        if code != 0 || ptr.is_null() {
            return Err(NO_KEY.into());
        }
        // SAFETY: WlanGetProfile 成功后返回 NUL 结尾的 UTF-16 XML，复制后立即释放。
        let xml = unsafe {
            let xml = PWSTR(ptr).to_string();
            WlanFreeMemory(ptr.cast());
            xml.map_err(|_| NO_KEY)?
        };
        password_for(&xml, ssid).ok_or_else(|| NO_KEY.into())
    }
}

fn profile_for(info: &WLAN_CONNECTION_ATTRIBUTES, ssid: &str) -> Result<Vec<u16>, String> {
    let network = &info.wlanAssociationAttributes.dot11Ssid;
    if info.isState != wlan_interface_state_connected
        || network.ucSSID.get(..network.uSSIDLength as usize) != Some(ssid.as_bytes())
    {
        return Err(CHANGED.into());
    }
    let security = &info.wlanSecurityAttributes;
    if info.wlanConnectionMode != wlan_connection_mode_profile
        || security.bSecurityEnabled == 0
        || security.bOneXEnabled != 0
        || !matches!(
            security.dot11AuthAlgorithm,
            DOT11_AUTH_ALGO_RSNA_PSK | DOT11_AUTH_ALGO_WPA_PSK | DOT11_AUTH_ALGO_WPA3_SAE
        )
    {
        return Err(NO_KEY.into());
    }
    let end = info
        .strProfileName
        .iter()
        .position(|&c| c == 0)
        .filter(|&i| i > 0)
        .ok_or(NO_KEY)?;
    Ok(info.strProfileName[..=end].to_vec())
}

fn child<'a, 'input>(parent: Node<'a, 'input>, tag: &str) -> Option<Node<'a, 'input>> {
    parent.children().find(|n| n.has_tag_name(tag))
}

fn password_for(xml: &str, ssid: &str) -> Option<String> {
    let doc = roxmltree::Document::parse(xml).ok()?;
    let root = doc.root_element();
    let network = child(child(root, "SSIDConfig")?, "SSID")?;
    let matches = if let Some(hex) = child(network, "hex") {
        let mut encoded = String::with_capacity(ssid.len() * 2);
        for byte in ssid.bytes() {
            write!(encoded, "{byte:02X}").ok()?;
        }
        hex.text()?.eq_ignore_ascii_case(&encoded)
    } else {
        child(network, "name")?.text()? == ssid
    };
    if !matches {
        return None;
    }
    let security = child(child(root, "MSM")?, "security")?;
    let key = child(security, "sharedKey")?;
    // 无明文权限时 Windows 仍可能返回成功，但其中只有受保护的数据。
    if child(key, "protected")?.text()? != "false" || child(key, "keyType")?.text()? != "passPhrase"
    {
        return None;
    }
    let value = child(key, "keyMaterial")?.text()?;
    ((8..=63).contains(&value.len()) && !value.contains(['\0', '\r', '\n']))
        .then(|| value.to_owned())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_the_connected_personal_network_matches() {
        let mut connection = WLAN_CONNECTION_ATTRIBUTES {
            isState: wlan_interface_state_connected,
            wlanConnectionMode: wlan_connection_mode_profile,
            ..Default::default()
        };
        connection.strProfileName[0] = u16::from(b'T');
        connection.wlanSecurityAttributes.bSecurityEnabled = 1;
        connection.wlanSecurityAttributes.dot11AuthAlgorithm = DOT11_AUTH_ALGO_RSNA_PSK;
        let network = &mut connection.wlanAssociationAttributes.dot11Ssid;
        network.uSSIDLength = 4;
        network.ucSSID[..4].copy_from_slice(b"Lab ");
        assert_eq!(profile_for(&connection, "Lab ").unwrap(), [84, 0]);
        assert!(profile_for(&connection, "Lab").is_err());
        connection.wlanSecurityAttributes.bOneXEnabled = 1;
        assert!(profile_for(&connection, "Lab ").is_err());
        connection.wlanSecurityAttributes.bOneXEnabled = 0;
        connection.isState = 0;
        assert!(profile_for(&connection, "Lab ").is_err());
    }

    #[test]
    fn protected_or_unrelated_xml_never_becomes_a_password() {
        let xml = r#"<WLANProfile xmlns="http://www.microsoft.com/networking/WLAN/profile/v1">
            <SSIDConfig><SSID><hex>4c616220</hex><name>Lab </name></SSID></SSIDConfig>
            <MSM><security><sharedKey><keyType>passPhrase</keyType><protected>false</protected>
            <keyMaterial> test&amp;only </keyMaterial></sharedKey></security></MSM>
        </WLANProfile>"#;
        assert_eq!(password_for(xml, "Lab ").as_deref(), Some(" test&only "));
        assert!(password_for(xml, "Lab").is_none());
        assert!(password_for(&xml.replace("false", "true"), "Lab ").is_none());
        assert!(password_for(&xml.replace("passPhrase", "networkKey"), "Lab ").is_none());
        assert!(password_for(&xml.replace("4c616220", "0000"), "Lab ").is_none());
        assert!(password_for("broken", "Lab ").is_none());
    }
}

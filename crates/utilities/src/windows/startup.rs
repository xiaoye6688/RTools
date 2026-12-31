//! 仅操作当前用户的 Run 值。StartupApproved 由 Windows 管理，仅读取。
use super::{registry_text, wide};
use crate::AutoStartStatus;
use rtools_i18n::{tr, trf};
use std::{path::Path, ptr::null_mut};
use windows_sys::Win32::{
    Foundation::{ERROR_FILE_NOT_FOUND, ERROR_SUCCESS},
    System::Registry::{
        HKEY_CURRENT_USER, REG_SZ, RRF_RT_REG_BINARY, RegDeleteKeyValueW, RegGetValueW,
        RegSetKeyValueW,
    },
};

const NAME: &str = "RTools";
const ENTRY: Entry<'static> = Entry {
    run: r"Software\Microsoft\Windows\CurrentVersion\Run",
    approved: r"Software\Microsoft\Windows\CurrentVersion\Explorer\StartupApproved\Run",
};

struct Entry<'a> {
    run: &'a str,
    approved: &'a str,
}

fn startup_command(exe: &Path) -> Result<String, String> {
    let path = exe.to_str().ok_or(tr("无法读取程序路径"))?;
    if !exe.is_absolute() || path.contains('"') || path.contains(char::is_control) {
        return Err(tr("开机启动需要有效的绝对路径").into());
    }
    let cmd = format!("\"{path}\" --background");
    // Windows Run 项的命令行长度受限。拒绝截断，避免启动错误的程序。
    if cmd.encode_utf16().count() > 260 {
        return Err(tr("程序路径过长，无法写入 Windows 启动项").into());
    }
    Ok(cmd)
}

fn registered(current: Option<&str>, command: &str) -> Result<bool, String> {
    if current.is_some_and(|text| !text.eq_ignore_ascii_case(command)) {
        return Err(tr("同名启动项已指向其他程序，请先在系统设置中检查").into());
    }
    Ok(current.is_some())
}

fn approval(bytes: &[u8]) -> AutoStartStatus {
    // Explorer 的常见格式是小端状态码和 8 字节时间戳。未知格式不能推断已启用。
    match bytes {
        [0 | 2 | 6, 0, 0, 0, ..] if bytes.len() == 12 => AutoStartStatus::Enabled,
        [1 | 3 | 7, 0, 0, 0, ..] if bytes.len() == 12 => AutoStartStatus::RequiresApproval,
        _ => AutoStartStatus::Unconfirmed,
    }
}

impl Entry<'_> {
    fn status(&self, command: &str) -> Result<AutoStartStatus, String> {
        let current = registry_text(HKEY_CURRENT_USER, self.run, NAME)?;
        if !registered(current.as_deref(), command)? {
            return Ok(AutoStartStatus::Disabled);
        }
        let mut bytes = [0u8; 64];
        let mut len = bytes.len() as u32;
        // SAFETY: 两个 UTF-16 字符串在同步调用期间有效，len 限定可写缓冲区大小。
        let code = unsafe {
            RegGetValueW(
                HKEY_CURRENT_USER,
                wide(self.approved).as_ptr(),
                wide(NAME).as_ptr(),
                RRF_RT_REG_BINARY,
                null_mut(),
                bytes.as_mut_ptr().cast(),
                &mut len,
            )
        };
        match code {
            // 未通过任务管理器或设置更改过时，通常没有对应的审批值。
            ERROR_FILE_NOT_FOUND => Ok(AutoStartStatus::Enabled),
            ERROR_SUCCESS => Ok(approval(&bytes[..len as usize])),
            code => Err(trf!(
                "读取注册表失败：{}",
                std::io::Error::from_raw_os_error(code as i32)
            )),
        }
    }

    fn write(&self, command: &str, enabled: bool) -> Result<(), String> {
        let current = registry_text(HKEY_CURRENT_USER, self.run, NAME)?;
        if registered(current.as_deref(), command)? == enabled {
            return Ok(());
        }
        let key = wide(self.run);
        let name = wide(NAME);
        let code = if enabled {
            let value = wide(command);
            // SAFETY: 系统同步复制含终止符的 UTF-16 字符串，长度以字节计。
            unsafe {
                RegSetKeyValueW(
                    HKEY_CURRENT_USER,
                    key.as_ptr(),
                    name.as_ptr(),
                    REG_SZ,
                    value.as_ptr().cast(),
                    size_of_val(value.as_slice()) as u32,
                )
            }
        } else {
            // SAFETY: 只删除已核对归属的单个值，字符串保持到调用返回。
            unsafe { RegDeleteKeyValueW(HKEY_CURRENT_USER, key.as_ptr(), name.as_ptr()) }
        };
        if code != ERROR_SUCCESS && (enabled || code != ERROR_FILE_NOT_FOUND) {
            return Err(trf!(
                "修改开机启动失败：{}",
                std::io::Error::from_raw_os_error(code as i32)
            ));
        }
        Ok(())
    }
}

fn current_command() -> Result<String, String> {
    startup_command(&std::env::current_exe().map_err(|e| e.to_string())?)
}

/// 读取当前程序的启动命令和系统许可。读取失败或同名项被其他程序占用时返回错误。
pub fn auto_start_status() -> Result<AutoStartStatus, String> {
    ENTRY.status(&current_command()?)
}

pub(crate) fn write_auto_start(enabled: bool) -> Result<(), String> {
    ENTRY.write(&current_command()?, enabled)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn login_ownership_checks_the_entire_command() {
        let cmd = r#""G:\Apps\ZTools.exe" --background"#;
        assert_eq!(registered(None, cmd), Ok(false));
        assert_eq!(registered(Some(cmd), cmd), Ok(true));
        assert_eq!(registered(Some(&cmd.to_ascii_uppercase()), cmd), Ok(true));
        assert!(registered(Some(&format!("{cmd} --extra")), cmd).is_err());
        let other = Some(r#""G:\Other\ZTools.exe" --background"#);
        assert!(registered(other, cmd).is_err());
    }

    #[test]
    fn login_command_is_quoted_and_background_only() {
        let command = startup_command(Path::new(r"G:\常用工具\My App\RTools.exe")).unwrap();
        assert_eq!(command, r#""G:\常用工具\My App\RTools.exe" --background"#);
    }

    #[test]
    fn login_command_does_not_accept_relative_or_truncated_paths() {
        assert!(startup_command(Path::new("ztools.exe")).is_err());
        assert!(startup_command(Path::new("C:\\a\" --run")).is_err());
        let long = format!("C:\\{}\\ztools.exe", "应用".repeat(126));
        assert!(startup_command(Path::new(&long)).is_err());
    }

    #[test]
    fn unknown_approval_never_looks_enabled() {
        assert_eq!(approval(&[]), AutoStartStatus::Unconfirmed);
        assert_eq!(approval(&[2]), AutoStartStatus::Unconfirmed);
        assert_eq!(approval(&[9; 12]), AutoStartStatus::Unconfirmed);
        let mut data = [0; 12];
        data[0] = 6;
        assert_eq!(approval(&data), AutoStartStatus::Enabled);
        data[0] = 7;
        assert_eq!(approval(&data), AutoStartStatus::RequiresApproval);
    }

    // 使用与实际启动目录无关的临时子键，测试失败时也释放。
    struct TestKeys(String, String);

    impl Drop for TestKeys {
        fn drop(&mut self) {
            for key in [&self.0, &self.1] {
                // SAFETY: 仅删除本测试随机命名的叶子键，临时字符串有效至调用返回。
                unsafe {
                    windows_sys::Win32::System::Registry::RegDeleteKeyW(
                        HKEY_CURRENT_USER,
                        wide(key).as_ptr(),
                    );
                }
            }
        }
    }

    #[test]
    fn isolated_registry_round_trip_respects_system_and_other_executables() {
        use windows_sys::Win32::System::Registry::REG_BINARY;
        let dir = tempfile::tempdir().unwrap();
        let id = dir.path().file_name().unwrap().to_str().unwrap();
        let keys = TestKeys(
            format!(r"Software\RTools-test-{id}-run"),
            format!(r"Software\RTools-test-{id}-approval"),
        );
        let entry = Entry {
            run: &keys.0,
            approved: &keys.1,
        };
        let command = startup_command(Path::new(r"C:\多语言 Tools\rtools.exe")).unwrap();
        assert_eq!(entry.status(&command), Ok(AutoStartStatus::Disabled));
        entry.write(&command, true).unwrap();
        entry.write(&command, true).unwrap();
        assert_eq!(entry.status(&command), Ok(AutoStartStatus::Enabled));
        let other = r#""C:\Other\rtools.exe" --background"#;
        assert!(entry.status(other).is_err());
        assert!(entry.write(other, true).is_err());
        assert!(entry.write(other, false).is_err());

        let mut data = [0u8; 12];
        data[0] = 3;
        // SAFETY: 同步写入固定长度的模拟审批记录，目标仅为临时键。
        let code = unsafe {
            RegSetKeyValueW(
                HKEY_CURRENT_USER,
                wide(entry.approved).as_ptr(),
                wide(NAME).as_ptr(),
                REG_BINARY,
                data.as_ptr().cast(),
                data.len() as u32,
            )
        };
        assert_eq!(code, ERROR_SUCCESS);
        entry.write(&command, true).unwrap();
        assert_eq!(
            entry.status(&command),
            Ok(AutoStartStatus::RequiresApproval)
        );
        entry.write(&command, false).unwrap();
        entry.write(&command, false).unwrap();
        assert_eq!(entry.status(&command), Ok(AutoStartStatus::Disabled));
        entry.write(&command, true).unwrap();
        assert_eq!(
            entry.status(&command),
            Ok(AutoStartStatus::RequiresApproval)
        );
    }
}

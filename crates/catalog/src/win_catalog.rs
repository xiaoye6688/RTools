use super::{APPS_PREFIX, Apartment, known_folder, take_wide, valid_store_id};
use crate::App;
use std::{
    collections::HashSet,
    fs,
    path::{Component, Path, PathBuf},
};
use windows::{
    Win32::{
        System::Com::{CLSCTX_INPROC_SERVER, CoCreateInstance, IPersistFile, STGM_READ},
        UI::Shell::{
            BHID_EnumItems, FOLDERID_AppsFolder, FOLDERID_CommonPrograms, FOLDERID_Desktop,
            FOLDERID_Programs, FOLDERID_PublicDesktop, IEnumShellItems, IShellItem, IShellLinkW,
            KF_FLAG_DEFAULT, SHGetKnownFolderItem, SIGDN_NORMALDISPLAY,
            SIGDN_PARENTRELATIVEPARSING, ShellLink,
        },
    },
    core::{HSTRING, Interface},
};
use winreg::{
    RegKey,
    enums::{HKEY_CURRENT_USER, HKEY_LOCAL_MACHINE, KEY_READ, KEY_WOW64_32KEY, KEY_WOW64_64KEY},
};

const MAX_APPS: usize = 5000;

#[derive(Default)]
struct Catalog {
    apps: Vec<App>,
    names: HashSet<String>,
    compact_names: HashSet<String>,
    targets: HashSet<String>,
}

impl Catalog {
    fn accepts(&self, name: &str) -> bool {
        let key = name.trim().to_lowercase();
        self.apps.len() < MAX_APPS
            && !key.is_empty()
            && !key.chars().any(char::is_control)
            && !self.names.contains(&key)
            && ![
                "uninstall",
                "卸载",
                "readme",
                "帮助",
                "website",
                "官网",
                "release notes",
            ]
            .iter()
            .any(|s| key.contains(s))
            && !key
                .split(|c: char| !c.is_alphanumeric())
                .any(|w| w == "help")
    }

    fn insert(&mut self, name: &str, target: &str) {
        self.names.insert(name.to_lowercase());
        let key = compact(name);
        if !key.is_empty() {
            self.compact_names.insert(key);
        }
        self.targets.insert(target.to_lowercase());
        self.apps.push(App::new(name, target));
    }

    fn shortcuts(&mut self, root: &Path, desktop: bool, depth: u8) {
        let Ok(entries) = fs::read_dir(root) else {
            return;
        };
        for entry in entries.flatten() {
            if self.apps.len() >= MAX_APPS {
                return;
            }
            let Ok(kind) = entry.file_type() else {
                continue;
            };
            let path = entry.path();
            if kind.is_dir() && !desktop && depth < 4 {
                self.shortcuts(&path, false, depth + 1);
                continue;
            }
            if !kind.is_file()
                || !ext_is(&path, "lnk")
                || !entry.metadata().is_ok_and(|m| m.len() > 0)
            {
                continue;
            }
            let Some(name) = path.file_stem().and_then(|s| s.to_str()).map(str::trim) else {
                continue;
            };
            if !self.accepts(name) {
                continue;
            }
            let resolved = shortcut_target(&path);
            // Desktop links to documents and folders are not application candidates.
            if desktop && !resolved.as_deref().is_some_and(launchable_exe) {
                continue;
            }
            if let Some(actual) = resolved.as_deref().filter(|p| local_drive(p)) {
                // A protected package can be launchable through its .lnk even
                // when file metadata is inaccessible. Only skip known misses.
                if !desktop && matches!(actual.try_exists(), Ok(false)) {
                    continue;
                }
                self.targets.insert(actual.to_string_lossy().to_lowercase());
            }
            if let Some(path) = path.to_str() {
                self.insert(name, path);
            }
        }
    }

    fn store_apps(&mut self) -> windows::core::Result<()> {
        // Enumerate the local Windows AppsFolder namespace, not the filesystem.
        let folder: IShellItem =
            unsafe { SHGetKnownFolderItem(&FOLDERID_AppsFolder, KF_FLAG_DEFAULT, None)? };
        let items: IEnumShellItems = unsafe { folder.BindToHandler(None, &BHID_EnumItems)? };
        for _ in 0..MAX_APPS {
            let mut next = [None];
            unsafe { items.Next(&mut next, None)? };
            let Some(item) = next[0].take() else { break };
            let name = unsafe {
                item.GetDisplayName(SIGDN_NORMALDISPLAY)
                    .ok()
                    .and_then(|v| take_wide(v))
            };
            let Some(name) = name.as_deref().map(str::trim).filter(|n| self.accepts(n)) else {
                continue;
            };
            let id = unsafe {
                item.GetDisplayName(SIGDN_PARENTRELATIVEPARSING)
                    .ok()
                    .and_then(|v| take_wide(v))
            };
            let Some(id) = id.as_deref().filter(|id| valid_store_id(id)) else {
                continue;
            };
            let target = format!("{APPS_PREFIX}{id}");
            if !self.targets.contains(&target.to_lowercase()) {
                self.insert(name, &target);
            }
        }
        Ok(())
    }

    fn registry(&mut self) {
        const KEY: &str = r"SOFTWARE\Microsoft\Windows\CurrentVersion\Uninstall";
        for root in [HKEY_CURRENT_USER, HKEY_LOCAL_MACHINE] {
            for view in [KEY_WOW64_64KEY, KEY_WOW64_32KEY] {
                let Ok(uninstall) =
                    RegKey::predef(root).open_subkey_with_flags(KEY, KEY_READ | view)
                else {
                    continue;
                };
                for subkey in uninstall.enum_keys().flatten() {
                    if self.apps.len() >= MAX_APPS {
                        return;
                    }
                    let Ok(entry) = uninstall.open_subkey_with_flags(subkey, KEY_READ | view)
                    else {
                        continue;
                    };
                    let string =
                        |field: &str| entry.get_value::<String, _>(field).unwrap_or_default();
                    let display = string("DisplayName");
                    let name = display.trim();
                    if !self.accepts(name)
                        || self.compact_names.contains(&compact(name))
                        || noisy_registry_name(name)
                        || entry
                            .get_value::<u32, _>("SystemComponent")
                            .unwrap_or_default()
                            != 0
                        || !string("ParentKeyName").is_empty()
                    {
                        continue;
                    }
                    let release = string("ReleaseType").to_ascii_lowercase();
                    if ["update", "hotfix", "security"]
                        .iter()
                        .any(|s| release.contains(s))
                    {
                        continue;
                    }
                    let uninstall = registry_exe(&string("UninstallString"))
                        .map(|path| path.to_string_lossy().to_lowercase());
                    let safe_target = |path: &Path| {
                        let key = path.to_string_lossy().to_lowercase();
                        !self.targets.contains(&key)
                            && uninstall.as_ref() != Some(&key)
                            && launchable_exe(path)
                    };
                    let direct = registry_exe(&string("DisplayIcon"));
                    if direct.as_ref().is_some_and(|path| {
                        self.targets
                            .contains(&path.to_string_lossy().to_lowercase())
                    }) {
                        continue;
                    }
                    let candidate = direct.filter(|path| safe_target(path)).or_else(|| {
                        install_location_exe(&string("InstallLocation"), name, safe_target)
                    });
                    if let Some(path) = candidate.as_deref().and_then(Path::to_str) {
                        self.insert(name, path);
                    }
                }
            }
        }
    }
}

pub fn scan_apps() -> Vec<App> {
    let Some(_com) = Apartment::init() else {
        return Vec::new();
    };
    let mut catalog = Catalog::default();
    for (id, desktop) in [
        (FOLDERID_Programs, false),
        (FOLDERID_CommonPrograms, false),
        (FOLDERID_Desktop, true),
        (FOLDERID_PublicDesktop, true),
    ] {
        if let Some(path) = known_folder(&id) {
            catalog.shortcuts(&path, desktop, 0);
        }
    }
    let _ = catalog.store_apps();
    catalog.registry();
    catalog.apps
}

fn ext_is(path: &Path, ext: &str) -> bool {
    path.extension()
        .is_some_and(|s| s.eq_ignore_ascii_case(ext))
}

/// Load the shell link locally. Do not call Resolve, which can display dialogs or search the network.
fn shortcut_target(path: &Path) -> Option<PathBuf> {
    let mut buffer = [0u16; 4096];
    unsafe {
        let link: IShellLinkW = CoCreateInstance(&ShellLink, None, CLSCTX_INPROC_SERVER).ok()?;
        let file: IPersistFile = link.cast().ok()?;
        file.Load(&HSTRING::from(path.as_os_str()), STGM_READ)
            .ok()?;
        link.GetPath(&mut buffer, std::ptr::null_mut(), 0).ok()?;
    }
    let end = buffer.iter().position(|&c| c == 0)?;
    if end == 0 || end >= buffer.len() - 1 {
        return None;
    }
    String::from_utf16(&buffer[..end]).ok().map(PathBuf::from)
}

fn local_drive(path: &Path) -> bool {
    let Some(value) = path.to_str() else {
        return false;
    };
    let bytes = value.as_bytes();
    matches!(
        bytes,
        [b'a'..=b'z' | b'A'..=b'Z', b':', b'/' | b'\\', _, ..]
    ) && !value[2..].contains([':', '\0', '"', '<', '>', '|', '*', '?'])
        && !path.components().any(|p| p == Component::ParentDir)
}

fn registry_exe(value: &str) -> Option<PathBuf> {
    if value.contains(['\0', '\n', '\r']) {
        return None;
    }
    let trimmed = value.trim();
    let exe = if let Some(tail) = trimmed.strip_prefix('"') {
        tail.split_once('"')?.0
    } else {
        let end = trimmed
            .to_ascii_lowercase()
            .match_indices(".exe")
            .map(|(offset, _)| offset + 4)
            .find(|end| trimmed[*end..].starts_with([',', ' ', '\t']) || *end == trimmed.len())?;
        &trimmed[..end]
    };
    let path = PathBuf::from(exe.replace('/', "\\"));
    (local_drive(&path) && ext_is(&path, "exe")).then_some(path)
}

fn launchable_exe(path: &Path) -> bool {
    local_drive(path) && ext_is(path, "exe") && !is_maintenance_tool(path) && path.is_file()
}

fn is_maintenance_tool(path: &Path) -> bool {
    let normalized = path.to_string_lossy().replace('/', "\\").to_lowercase();
    let stem = path
        .file_stem()
        .unwrap_or_default()
        .to_string_lossy()
        .to_lowercase();
    [
        r"\package cache\",
        r"\windows\installer\",
        r"\difx\",
        r"\windowsapps\",
    ]
    .iter()
    .any(|s| normalized.contains(s))
        || [
            "unins",
            "maintenancetool",
            "dpinst",
            "msiexec",
            "vcredist",
            "crashreport",
            "crashhandler",
            "setup",
            "installer",
            "updater",
        ]
        .iter()
        .any(|s| stem.contains(s))
        || stem
            .split(|ch: char| !ch.is_alphabetic())
            .any(|word| word.ends_with("install") || word == "update")
}

fn noisy_registry_name(value: &str) -> bool {
    let lower = value.to_lowercase();
    [
        "redistributable",
        "驱动程序包",
        "hotfix",
        "security update",
        "update for",
        "windows sdk",
        "application compatibility",
    ]
    .iter()
    .any(|s| lower.contains(s))
        || lower.split(|ch: char| !ch.is_alphanumeric()).any(|word| {
            word == "driver"
                || word.strip_prefix("kb").is_some_and(|suffix| {
                    suffix.len() >= 5 && suffix.bytes().all(|b| b.is_ascii_digit())
                })
        })
        || (lower.contains(".net")
            && ["runtime", "sdk", "hosting", "targeting"]
                .iter()
                .any(|s| lower.contains(s)))
}

fn compact(value: &str) -> String {
    // Keep the product suffix in e.g. "Vendor (64-bit) Editor". Dropping
    // everything after '(' would hide all other products from that vendor.
    let mut lower = value.to_lowercase().replace("版本", " ");
    while let Some(left) = lower.find('(') {
        let Some(right) = lower[left..].find(')') else {
            break;
        };
        lower.replace_range(left..=left + right, " ");
    }
    lower
        .split_whitespace()
        .filter(|w| {
            let version = w
                .trim_start_matches('v')
                .split(['+', '-'])
                .next()
                .unwrap_or_default();
            !matches!(
                *w,
                "x64" | "x86" | "64bit" | "32bit" | "64-bit" | "32-bit" | "version"
            ) && !(version.contains('.')
                && version.bytes().all(|b| b.is_ascii_digit() || b == b'.'))
        })
        .flat_map(str::chars)
        .filter(|c| c.is_alphanumeric())
        .collect()
}

fn install_location_exe(
    value: &str,
    name: &str,
    allowed: impl Fn(&Path) -> bool,
) -> Option<PathBuf> {
    let dir = Path::new(value.trim().trim_matches('"'));
    if !local_drive(dir) || dir.parent().is_none() {
        return None;
    }
    let name = compact(name);
    let folder = compact(dir.file_name()?.to_str()?);
    // A localized display name (e.g. 微信) may not contain the executable's
    // English name. A match with the install folder is another strong signal.
    fs::read_dir(dir)
        .ok()?
        .flatten()
        .take(120)
        .map(|entry| entry.path())
        .filter(|path| ext_is(path, "exe"))
        .find(|path| {
            let exe = compact(&path.file_stem().unwrap_or_default().to_string_lossy());
            !exe.is_empty() && (exe == name || exe == folder) && allowed(path)
        })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn registry_paths_are_not_commands() {
        for (input, expected) in [
            (
                r#""C:\Program Files\示例.exe",-1"#,
                r"C:\Program Files\示例.exe",
            ),
            (r"C:/Program Files/示例.EXE,0", r"C:\Program Files\示例.EXE"),
            (r#""C:\App\a.exe" --uninstall "ignored""#, r"C:\App\a.exe"),
            (r"C:\App\a.exe /S", r"C:\App\a.exe"),
        ] {
            assert_eq!(registry_exe(input).as_deref(), Some(Path::new(expected)));
        }
        for invalid in [
            "",
            "relative.exe",
            "setup.msi",
            "%TEMP%/app.exe",
            r"C:\example.exe.old",
            r#""C:\App\app.exe"#,
            r"\\server\share\a.exe",
            r"C:\App\..\wrong.exe",
            r"\\?\C:\App\a.exe",
            r"C:\app:stream.exe",
            "C:\\bad\0target.exe",
            r"C:\app.dll,1",
            r"C:\installer.exe&something",
        ] {
            assert_eq!(registry_exe(invalid), None, "{invalid:?}");
        }
    }

    #[test]
    fn shortcut_names_take_priority_over_registry_variants() {
        let mut catalog = Catalog::default();
        catalog.insert("Visual Studio Code", r"C:\Links\Code.lnk");
        assert!(!catalog.accepts(" VISUAL STUDIO CODE "));
        assert!(
            catalog
                .compact_names
                .contains(&compact("Visual Studio Code (User)"))
        );
        assert_eq!(compact("软件 v2.2.0 x64"), compact("软件"));
        assert_eq!(compact("软件版本2.3.4-beta"), compact("软件"));
        assert_eq!(compact("Vendor (64-bit) Editor"), compact("Vendor Editor"));
        assert_ne!(
            compact("Vendor (64-bit) Editor"),
            compact("Vendor (64-bit) Player")
        );
        assert_ne!(compact("示例 3"), compact("示例 4"));
        assert!(catalog.accepts("Helper"));
        assert!(!catalog.accepts("App Help"));
        assert!(!catalog.accepts("卸载程序"));
        assert!(!catalog.accepts("name\0with a hidden suffix"));
    }

    #[test]
    fn runtime_installers_are_not_apps() {
        for path in [
            r"C:\tools\NPFInstall.exe",
            r"C:\tools\unins000.exe",
            r"C:\tools\crashreport.exe",
            r"C:\tools\OneDriveSetup.exe",
            r"C:\tools\electron-update.exe",
            r"C:\Program Files\WindowsApps\package\app.exe",
        ] {
            assert!(is_maintenance_tool(Path::new(path)), "{path}");
        }
        assert!(!is_maintenance_tool(Path::new(r"C:\tools\launcher.exe")));
        assert!(noisy_registry_name("Driver (64-bit)"));
        assert!(noisy_registry_name("Windows (KB123456)"));
        assert!(noisy_registry_name("Microsoft .NET Runtime 8.0"));
        assert!(noisy_registry_name("Microsoft Visual C++ Redistributable"));
        assert!(!noisy_registry_name("Visual Studio"));
    }
}

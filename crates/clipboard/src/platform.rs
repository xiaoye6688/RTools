use crate::content::Content;

#[cfg(windows)]
mod windows;
#[cfg(windows)]
pub(crate) use windows::{capture, sequence};

#[cfg(target_os = "macos")]
mod macos;
#[cfg(target_os = "macos")]
pub(crate) use macos::{capture, sequence};

pub(crate) enum Read {
    Value(Content),
    Skip,
    #[cfg(windows)]
    Rendered(u64, Option<Content>),
    #[cfg(any(not(windows), test))]
    Retry(u64),
}

// No collection on platforms where exclusion flags cannot be checked.
#[cfg(not(any(windows, target_os = "macos")))]
pub(crate) fn sequence() -> Option<u64> {
    None
}

#[cfg(not(any(windows, target_os = "macos")))]
pub(crate) fn capture(_: u64, _: u64) -> Read {
    Read::Skip
}

pub(super) fn excluded_source(name: &str) -> bool {
    let name = name.to_ascii_lowercase();
    [
        "1password",
        "onepassword",
        "bitwarden",
        "keepass",
        "lastpass",
        "enpass",
        "dashlane",
        "nordpass",
        "roboform",
        "authy",
        "authenticator",
        "totp",
        "protonpass",
        "proton.pass",
        "keychainaccess",
        "com.apple.passwords",
    ]
    .iter()
    .any(|part| name.contains(part))
}

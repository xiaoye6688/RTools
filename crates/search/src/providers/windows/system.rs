//! Microsoft Windows Search, ADO over the read-only Search.CollatorDSO provider.
//! https://learn.microsoft.com/windows/win32/search/using-sql-and-aqs-to-query-the-index

use super::{Results, local};
use std::path::PathBuf;
use windows::Win32::System::Com::{
    CLSCTX_INPROC_SERVER, COINIT_MULTITHREADED, CoCreateInstance, CoInitializeEx, CoUninitialize,
    DISPATCH_FLAGS, DISPATCH_METHOD, DISPATCH_PROPERTYGET, DISPATCH_PROPERTYPUT, DISPPARAMS,
    IDispatch,
};
use windows::Win32::System::Ole::DISPID_PROPERTYPUT;
use windows::Win32::System::Variant::{VARIANT, VT_BSTR};
use windows::core::{GUID, PCWSTR, Result, w};

const CONNECTION: GUID = GUID::from_u128(0x00000514_0000_0010_8000_00aa006d2ea4);
const PROVIDER: &str = "Provider=Search.CollatorDSO;Extended Properties='Application=Windows';";

pub(super) fn search(term: &str, limit: usize) -> Results {
    // SAFETY: Each call runs on a new worker. Release all interfaces on this
    // thread before balancing a successful CoInitializeEx, including S_FALSE.
    unsafe {
        CoInitializeEx(None, COINIT_MULTITHREADED).ok().ok()?;
        let result = execute(&sql(term, limit), limit);
        CoUninitialize();
        result.ok()
    }
}

fn sql(term: &str, limit: usize) -> String {
    // Use the filename token index. A leading wildcard or LIKE '%...%'
    // can force a scan of the entire catalog. The caller rejects " and *
    // so the user cannot break out of this quoted CONTAINS phrase.
    let term = term.replace('\'', "''");
    format!(
        "SELECT TOP {limit} System.ItemUrl FROM SystemIndex \
         WHERE SCOPE='file:' AND CONTAINS(System.FileName, '\"{term}*\"')"
    )
}

fn execute(sql: &str, limit: usize) -> Result<Vec<PathBuf>> {
    // SAFETY: COM is initialized by search and the CLSID is ADODB.Connection.
    let connection: IDispatch =
        unsafe { CoCreateInstance(&CONNECTION, None, CLSCTX_INPROC_SERVER)? };
    for name in [w!("ConnectionTimeout"), w!("CommandTimeout")] {
        invoke(&connection, name, DISPATCH_PROPERTYPUT, Some(1.into()))?;
    }
    invoke(
        &connection,
        w!("Open"),
        DISPATCH_METHOD,
        Some(PROVIDER.into()),
    )?;
    let rows = IDispatch::try_from(&invoke(
        &connection,
        w!("Execute"),
        DISPATCH_METHOD,
        Some(sql.into()),
    )?)?;
    let fields = IDispatch::try_from(&get(&rows, w!("Fields"))?)?;
    let path = IDispatch::try_from(&invoke(
        &fields,
        w!("Item"),
        DISPATCH_PROPERTYGET,
        Some(0.into()),
    )?)?;
    let mut results = Vec::new();
    for _ in 0..limit {
        if bool::try_from(&get(&rows, w!("EOF"))?)? {
            break;
        }
        if let Some(file) = file_path(&get(&path, w!("Value"))?) {
            results.push(file);
        }
        invoke(&rows, w!("MoveNext"), DISPATCH_METHOD, None)?;
    }
    Ok(results)
}

fn file_path(value: &VARIANT) -> Option<PathBuf> {
    // SAFETY: Only access the BSTR arm of a tagged VT_BSTR and copy it
    // while the owning VARIANT is still alive. NULL properties are ignored.
    unsafe {
        let v = &value.Anonymous.Anonymous;
        if v.vt != VT_BSTR {
            return None;
        }
        let url = String::from_utf16(&v.Anonymous.bstrVal).ok()?;
        item_path(&url)
    }
}

// ItemPathDisplay may contain localized folder names that do not exist on disk.
// The search catalog uses unescaped file:C:/... URLs. Keep literal # and %.
fn item_path(url: &str) -> Option<PathBuf> {
    let path = url.strip_prefix("file:")?;
    let path = path.strip_prefix("///").unwrap_or(path);
    if path.contains('\0') {
        return None;
    }
    let file = PathBuf::from(path.replace('/', "\\"));
    local(&file).then_some(file)
}

fn get(target: &IDispatch, name: PCWSTR) -> Result<VARIANT> {
    invoke(target, name, DISPATCH_PROPERTYGET, None)
}

fn invoke(
    target: &IDispatch,
    name: PCWSTR,
    flags: DISPATCH_FLAGS,
    mut arg: Option<VARIANT>,
) -> Result<VARIANT> {
    let mut member = 0;
    let mut result = VARIANT::default();
    let mut put = DISPID_PROPERTYPUT;
    let mut params = DISPPARAMS::default();
    if let Some(value) = &mut arg {
        params.cArgs = 1;
        params.rgvarg = value;
    }
    if flags == DISPATCH_PROPERTYPUT {
        params.cNamedArgs = 1;
        params.rgdispidNamedArgs = &mut put;
    }
    // SAFETY: The name is a static wide literal. Each synchronous call
    // borrows the live named argument, optional VARIANT and output slot only.
    unsafe {
        target.GetIDsOfNames(&GUID::zeroed(), &name, 1, 0, &mut member)?;
        target.Invoke(
            member,
            &GUID::zeroed(),
            0,
            flags,
            &params,
            Some(&mut result),
            None,
            None,
        )?;
    }
    Ok(result)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn sql_escapes_apostrophes_and_quotes_operators() {
        assert!(sql("a'b OR 文", 5).ends_with("CONTAINS(System.FileName, '\"a''b OR 文*\"')"));
        assert!(sql("name", 7).starts_with("SELECT TOP 7 System.ItemUrl"));
    }

    #[test]
    fn catalog_urls_retain_literal_characters_and_use_local_paths_only() {
        assert_eq!(
            item_path("file:C:/Users/test/文档 02/项目#1%20.pdf"),
            Some(PathBuf::from(r"C:\Users\test\文档 02\项目#1%20.pdf"))
        );
        assert_eq!(
            item_path("file:///D:/dir/a.txt"),
            Some(PathBuf::from(r"D:\dir\a.txt"))
        );
        for invalid in [
            "file://host/share/doc",
            "file:C:/doc.txt:stream",
            "file:C:/../test",
            "file:C:/x\0.exe",
            "file:relative",
            "https://host/",
        ] {
            assert!(item_path(invalid).is_none());
        }
    }

    #[test]
    #[ignore = "requires a running Windows Search service and populated file index"]
    fn native_windows_search() {
        let paths = search("pdf", 3).expect("Windows Search query failed");
        assert!((1..=3).contains(&paths.len()));
        assert!(paths.iter().all(|p| local(p)));
        assert!(
            paths.iter().any(|p| p.exists()),
            "check for localized display names"
        );
        assert!(paths.windows(2).all(|pair| pair[0] != pair[1]));
        assert!(search("rtools-nosuchfile-0ba2d16c9", 3).is_some_and(|r| r.is_empty()));
    }
}

use std::path::PathBuf;

#[cfg(target_os = "macos")]
pub(super) fn system(term: &str, limit: usize) -> Option<Vec<PathBuf>> {
    use std::process::Command;
    use std::time::Duration;

    if limit == 0 {
        return Some(Vec::new());
    }
    let mut command = Command::new("/usr/bin/mdfind");
    command.args(["-0", &predicate(term)?]);
    run(command, limit.min(256), Duration::from_millis(350))
}

// Only the surrounding wildcards are operators. Never forward a Spotlight predicate.
fn predicate(term: &str) -> Option<String> {
    if term.trim().is_empty()
        || term.len() > 255
        || term.chars().any(char::is_control)
        || term.contains(['/', '\\', '*', '?'])
    {
        return None;
    }
    let literal = term.replace('"', "\\\"").replace('\'', "\\'");
    Some(format!(r#"kMDItemFSName == "*{literal}*"c"#))
}

#[cfg(target_os = "macos")]
fn run(
    mut command: std::process::Command,
    limit: usize,
    timeout: std::time::Duration,
) -> Option<Vec<PathBuf>> {
    use std::io::Read;
    use std::os::fd::OwnedFd;
    use std::os::unix::net::UnixStream;
    use std::process::Stdio;
    use std::time::{Duration, Instant};

    let deadline = Instant::now() + timeout;
    // Unlike a blocking pipe, a socket lets a single worker bound even a stalled read.
    let (mut reader, writer) = UnixStream::pair().ok()?;
    let mut child = command
        .stdin(Stdio::null())
        .stderr(Stdio::null())
        .stdout(OwnedFd::from(writer))
        .spawn()
        .ok()?;
    drop(command); // Close the parent's duplicate writer, otherwise EOF never arrives.
    let paths = read_paths(limit, |buffer| {
        reader
            .set_read_timeout(Some(deadline.checked_duration_since(Instant::now())?))
            .ok()?;
        reader.read(buffer).ok()
    });
    let full = paths.as_ref().is_some_and(|paths| paths.len() == limit);
    if paths.is_some() && !full {
        // stdout may close slightly before exit. Never block waiting for a normal exit.
        while Instant::now() < deadline {
            match child.try_wait() {
                Ok(Some(status)) => return if status.success() { paths } else { None },
                Ok(None) => std::thread::sleep(Duration::from_millis(1)),
                Err(_) => break,
            }
        }
    }
    let _ = child.kill();
    let _ = child.wait();
    if full { paths } else { None }
}

// mdfind -0 preserves embedded newlines. Do not retain arbitrary command output.
fn read_paths(
    limit: usize,
    mut read: impl FnMut(&mut [u8]) -> Option<usize>,
) -> Option<Vec<PathBuf>> {
    let mut paths = Vec::new();
    let mut buffer = [0; 4096];
    let mut path = Vec::new();
    while paths.len() < limit {
        let n = read(&mut buffer)?;
        if n == 0 {
            return path.is_empty().then_some(paths);
        }
        for &byte in &buffer[..n] {
            if byte == 0 {
                let name = std::str::from_utf8(&path).ok()?;
                if !name.starts_with('/') || name.split('/').any(|s| matches!(s, "." | "..")) {
                    return None;
                }
                paths.push(PathBuf::from(name));
                if paths.len() == limit {
                    return Some(paths);
                }
                path.clear();
            } else if path.len() < 4096 {
                path.push(byte);
            } else {
                return None;
            }
        }
    }
    Some(paths)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::Read;

    #[test]
    fn only_builds_filename_predicates() {
        assert_eq!(
            predicate("报告 Q1").as_deref(),
            Some(r#"kMDItemFSName == "*报告 Q1*"c"#)
        );
        assert_eq!(
            predicate(r#"A" || X == "B"#).as_deref(),
            Some(r#"kMDItemFSName == "*A\" || X == \"B*"c"#)
        );
        for input in ["", "\n", "xx\0", "a/b", r#"\""#, "*", "?", &"a".repeat(256)] {
            assert!(predicate(input).is_none());
        }
    }

    #[test]
    fn bounded_reads_preserve_split_unicode_and_newlines() {
        let mut bytes = "/报告\n数据\0/a\0/ignored".as_bytes();
        let paths = read_paths(2, |buffer| bytes.read(&mut buffer[..2]).ok()).unwrap();
        assert_eq!(paths, [PathBuf::from("/报告\n数据"), PathBuf::from("/a")]);
        assert_eq!(read_paths(0, |_| panic!()), Some(vec![]));
    }

    #[test]
    fn rejects_incomplete_invalid_and_unbounded_records() {
        for mut bytes in [&b"/ab"[..], b"/\xff\0", b"relative\0", b"/../a\0", b"\0"] {
            assert!(read_paths(1, |buf| bytes.read(buf).ok()).is_none());
        }
        assert!(
            read_paths(1, |buf| {
                buf.fill(b'x');
                Some(buf.len())
            })
            .is_none()
        );
        assert!(read_paths(2, |_| None).is_none());
    }

    #[cfg(target_os = "macos")]
    #[test]
    fn cleans_up_stalled_and_failed_searches() {
        use std::process::Command;
        use std::time::{Duration, Instant};

        let mut slow = Command::new("/bin/sleep");
        slow.arg("5");
        let started = Instant::now();
        assert!(run(slow, 1, Duration::from_millis(50)).is_none());
        assert!(started.elapsed() < Duration::from_secs(3));
        assert!(run(Command::new("/usr/bin/false"), 1, Duration::from_secs(1)).is_none());
        for limit in [1, 3] {
            let mut command = Command::new("/usr/bin/printf");
            command.arg(r"/a\000/b\000");
            let expected = [PathBuf::from("/a"), PathBuf::from("/b")];
            assert_eq!(
                run(command, limit, Duration::from_secs(1)),
                Some(expected[..limit.min(2)].to_vec())
            );
        }
    }
}

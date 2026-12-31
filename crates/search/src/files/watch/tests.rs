use super::Watch;
use std::fs;
use std::path::PathBuf;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::thread;
use std::time::{Duration, Instant};

struct Fixture(PathBuf);

impl Fixture {
    fn new() -> Self {
        static NEXT: AtomicUsize = AtomicUsize::new(0);
        let path = std::env::temp_dir().join(format!(
            "rtools-watch-{}-{}",
            std::process::id(),
            NEXT.fetch_add(1, Ordering::Relaxed)
        ));
        fs::create_dir(&path).unwrap();
        Self(path)
    }
}

impl Drop for Fixture {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

fn wait_for_change(watch: &mut Watch) {
    let deadline = Instant::now() + Duration::from_secs(5);
    while !watch.changed() {
        assert!(Instant::now() < deadline, "missing change notification");
        thread::sleep(Duration::from_millis(5));
    }
}

#[test]
fn nested_changes_rearm_and_can_move_between_threads() {
    let fixture = Fixture::new();
    let folder = fixture.0.join("二级目录");
    fs::create_dir(&folder).unwrap();
    let mut watch = Watch::new(std::slice::from_ref(&fixture.0)).unwrap();
    assert!(!watch.changed());
    thread::spawn(move || {
        let first = folder.join("first.txt");
        let second = folder.join("second.txt");
        fs::write(&first, b"new").unwrap();
        wait_for_change(&mut watch);
        fs::rename(&first, &second).unwrap();
        wait_for_change(&mut watch);
        fs::remove_file(second).unwrap();
        wait_for_change(&mut watch);
    })
    .join()
    .unwrap();
    // Recreate the watched path after releasing its last handle.
    fs::remove_dir_all(&fixture.0).unwrap();
    fs::create_dir(&fixture.0).unwrap();
}

#[test]
fn unsupported_roots_do_not_disable_other_watches() {
    let fixture = Fixture::new();
    let missing = fixture.0.join("missing");
    assert!(Watch::new(&[]).is_none());
    assert!(Watch::new(std::slice::from_ref(&missing)).is_none());
    let mut watch = Watch::new(&[missing, fixture.0.clone()]).unwrap();
    assert_eq!(watch.signals.len(), 1);
    assert!(!watch.changed());
    fs::create_dir(fixture.0.join("new")).unwrap();
    wait_for_change(&mut watch);
}

use super::Read;
use std::time::Duration;
use windows_sys::Win32::UI::Input::KeyboardAndMouse::{
    GetAsyncKeyState, VK_C, VK_CONTROL, VK_LWIN, VK_RWIN, VK_V,
};

pub(super) enum Attempt {
    KeyDown,
    Busy,
    Done(Read),
}

pub(super) fn keys_down() -> bool {
    // SAFETY: Only the high bit indicates a currently pressed key. Do not use
    // the unreliable "pressed since last query" bit or install a keyboard hook.
    [VK_CONTROL, VK_C, VK_V, VK_LWIN, VK_RWIN]
        .into_iter()
        .any(|key| unsafe { GetAsyncKeyState(key.into()) < 0 })
}

pub(super) fn collect(
    mut wait: impl FnMut(Duration),
    mut attempt: impl FnMut() -> Attempt,
) -> Read {
    // Leave the writer and Windows clipboard history the first opportunity.
    wait(Duration::from_millis(100));
    let mut busy = 0;
    let mut held = 0;
    loop {
        match attempt() {
            Attempt::Done(read) => return read,
            Attempt::Busy => {
                busy += 1;
                if busy == 4 {
                    return Read::Skip;
                }
                wait(Duration::from_millis(40 * busy));
            }
            Attempt::KeyDown => {
                held += 1;
                if held == 40 {
                    return Read::Skip;
                }
                wait(Duration::from_millis(50));
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn held_keys_do_not_consume_open_attempts() {
        let mut waits = vec![];
        let mut steps = [
            Attempt::KeyDown,
            Attempt::Busy,
            Attempt::Busy,
            Attempt::KeyDown,
            Attempt::Busy,
            Attempt::Done(Read::Rendered(2, None)),
        ]
        .into_iter();
        let result = collect(
            |delay| waits.push(delay.as_millis()),
            || steps.next().unwrap(),
        );
        assert!(matches!(result, Read::Rendered(2, None)));
        assert_eq!(waits, [100, 50, 40, 80, 50, 120]);
    }

    #[test]
    fn busy_or_held_forever_stops_without_requesting_another_poll() {
        let mut calls = 0;
        let read = collect(
            |_| {},
            || {
                calls += 1;
                Attempt::Busy
            },
        );
        assert!(matches!(read, Read::Skip));
        assert_eq!(calls, 4);
        let mut elapsed = Duration::ZERO;
        let read = collect(|delay| elapsed += delay, || Attempt::KeyDown);
        assert!(matches!(read, Read::Skip));
        assert!(elapsed < Duration::from_secs(3));
    }
}

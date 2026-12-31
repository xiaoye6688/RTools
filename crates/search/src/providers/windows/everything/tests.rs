use super::*;

fn reply(folder: &str, name: &str) -> Vec<u8> {
    let body = format!("{name}\0{folder}\0");
    let path = 40 + 2 * (name.encode_utf16().count() as u32 + 1);
    [0_u32, 1, 1, 0, 1, 1, 0, 0, 40, path]
        .into_iter()
        .flat_map(u32::to_le_bytes)
        .chain(body.encode_utf16().flat_map(u16::to_le_bytes))
        .collect()
}

#[test]
fn unicode_wire_uses_byte_offsets_and_literal_search() {
    let packet = request(HWND::default(), "年度 OR 合同", 17);
    assert_eq!(&packet[16..20], &17_u32.to_le_bytes());
    let payload = packet[20..]
        .as_chunks::<2>()
        .0
        .iter()
        .copied()
        .map(u16::from_le_bytes);
    assert!(payload.eq("\"年度 OR 合同\"\0".encode_utf16()));
    let packet = reply(r"D:\资料", "报告📄.pdf");
    assert_eq!(
        parse(&packet, 1),
        Some(vec![PathBuf::from(r"D:\资料\报告📄.pdf")])
    );
    assert_eq!(
        parse(&reply("C:", "test.txt"), 1),
        Some(vec![PathBuf::from(r"C:\test.txt")])
    );
}

#[test]
fn reject_invalid_or_oversized_reply_data() {
    let packet = reply(r"C:\Docs", "test.txt");
    for i in 0..packet.len() {
        assert!(parse(&packet[..i], 5).is_none());
    }
    for offset in [0, 39, 41, u32::MAX] {
        let mut invalid = packet.clone();
        invalid[32..36].copy_from_slice(&offset.to_le_bytes());
        assert!(parse(&invalid, 5).is_none());
    }
    assert_eq!(parse(&packet, 0), None);
    assert_eq!(parse(&reply(r"\\share\secret", "a.txt"), 1), Some(vec![]));
    assert_eq!(parse(&reply(r"C:\Docs", r"..\b.txt"), 1), Some(vec![]));
}

#[test]
fn message_only_window_receives_cross_thread_copydata() {
    let window = Window::create().unwrap();
    let handle = window.0.0 as usize;
    let request = request(window.0, "one", 1);
    let id = u32::from_le_bytes(request[4..8].try_into().unwrap());
    let (ready, wait) = std::sync::mpsc::channel();
    let sender = std::thread::spawn(move || {
        let mut bytes = reply(r"D:\Docs", "one.txt");
        let packet = COPYDATASTRUCT {
            dwData: id as usize,
            cbData: bytes.len() as u32,
            lpData: bytes.as_mut_ptr().cast(),
        };
        ready.send(()).unwrap();
        // SAFETY: The receiver lives through join and the payload stays
        // alive during the synchronous send.
        unsafe {
            SendMessageTimeoutW(
                HWND(handle as *mut _),
                WM_COPYDATA,
                WPARAM(0),
                LPARAM(&packet as *const _ as isize),
                SMTO_ABORTIFHUNG,
                500,
                None,
            )
            .0
        }
    });
    wait.recv().unwrap();
    let data = receive(window.0);
    assert_ne!(sender.join().unwrap(), 0);
    assert_eq!(data, Some(reply(r"D:\Docs", "one.txt")));
}

#[test]
fn rejects_wrong_request_id_and_duplicate_reply() {
    use windows::Win32::UI::WindowsAndMessaging::SendMessageW;

    let window = Window::create().unwrap();
    let _ = request(window.0, "test", 3);
    let expected = EXPECTED.get() as usize;
    let post = |id| {
        let mut bytes = reply(r"D:\Docs", "test.txt");
        let packet = COPYDATASTRUCT {
            dwData: id,
            cbData: bytes.len() as u32,
            lpData: bytes.as_mut_ptr().cast(),
        };
        // SAFETY: This synchronous send is dispatched to our own private
        // message-only receiver while all input buffers are alive.
        unsafe {
            SendMessageW(
                window.0,
                WM_COPYDATA,
                Some(WPARAM(0)),
                Some(LPARAM(&packet as *const _ as isize)),
            )
            .0
        }
    };
    assert_ne!(expected, 0);
    assert_eq!(post(expected + 1), 0);
    assert_eq!(post(expected), 1);
    assert_eq!(post(expected), 0);
    assert_eq!(receive(window.0), Some(reply(r"D:\Docs", "test.txt")));
}

#[test]
fn sends_unicode_request_to_message_only_test_peer() {
    let client = Window::create().unwrap();
    let (ready, wait) = std::sync::mpsc::channel();
    let peer = std::thread::spawn(move || {
        // Reuse our receiver to observe the SDK's query packet. This peer
        // never registers a public Everything instance or starts the app.
        let server = Window::create().unwrap();
        EXPECTED.set(QUERY_W as u32);
        ready.send(server.0.0 as usize).unwrap();
        receive(server.0)
    });
    let server = HWND(wait.recv().unwrap() as *mut _);
    send(server, client.0, "测试文件", 31).unwrap();
    let data = peer.join().unwrap().unwrap();
    let header: Vec<_> = data[..20]
        .as_chunks::<4>()
        .0
        .iter()
        .copied()
        .map(u32::from_le_bytes)
        .collect();
    assert_eq!(header, [client.0.0 as u32, EXPECTED.get(), 0, 0, 31]);
    assert!(
        data[20..]
            .iter()
            .copied()
            .eq("\"测试文件\"\0".encode_utf16().flat_map(u16::to_le_bytes))
    );
}

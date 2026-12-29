//! Text encodings use UTF-8; legacy checksums are for compatibility, never password storage.

use base64::{
    Engine,
    engine::general_purpose::{STANDARD, STANDARD_NO_PAD},
};
use hmac::{Hmac, Mac};
use md5::Md5;
use rtools_i18n::tr;
use sha1::Sha1;
use sha2::{Digest, Sha256, Sha512};
use std::fmt::Write;

pub(crate) fn run(input: &str, key: &str, mode: usize) -> Result<String, String> {
    let bytes = input.as_bytes();
    match mode {
        0 => Ok(format!("{:x}", Sha256::digest(bytes))),
        1 => Ok(format!("{:x}", Sha512::digest(bytes))),
        2 => Ok(format!("{:x}", Sha1::digest(bytes))),
        3 => Ok(format!("{:x}", Md5::digest(bytes))),
        4 => Ok(STANDARD.encode(bytes)),
        5 => {
            let compact: String = input.chars().filter(|c| !c.is_ascii_whitespace()).collect();
            let bytes = STANDARD
                .decode(&compact)
                .or_else(|_| STANDARD_NO_PAD.decode(&compact))
                .map_err(|_| tr("不是有效的 Base64 文本"))?;
            utf8(bytes)
        }
        6 => {
            let mut text = String::with_capacity(bytes.len());
            for &b in bytes {
                // Match the existing plugin's encodeURIComponent safe characters.
                if b.is_ascii_alphanumeric() || b"-._~!*'()".contains(&b) {
                    text.push(char::from(b));
                } else {
                    let _ = write!(text, "%{b:02X}");
                }
            }
            Ok(text)
        }
        7 => decode_bytes(input, true),
        8 => Ok(encode_hex(bytes)),
        9 => decode_bytes(input, false),
        10 => {
            let mut text = String::with_capacity(input.len());
            for u in input.encode_utf16() {
                let _ = write!(text, "\\u{u:04x}");
            }
            Ok(text)
        }
        11 => decode_unicode(input),
        12 | 13 if key.is_empty() => Err(tr("请输入 HMAC 密钥").into()),
        12 => authenticate(Hmac::<Sha256>::new_from_slice(key.as_bytes()), bytes),
        13 => authenticate(Hmac::<Sha512>::new_from_slice(key.as_bytes()), bytes),
        14 | 15 => generate_ids(input.trim(), mode == 15),
        _ => Err(tr("不支持的编码模式").into()),
    }
}

fn generate_ids(input: &str, ordered: bool) -> Result<String, String> {
    use uuid::Uuid;
    let count = if input.is_empty() {
        1
    } else {
        input
            .parse::<usize>()
            .ok()
            .filter(|n| (1..=1000).contains(n))
            .ok_or_else(|| tr("请输入 1 到 1000 之间的生成数量"))?
    };
    let generate = if ordered { Uuid::now_v7 } else { Uuid::new_v4 };
    let mut out = String::with_capacity(count * 37);
    for i in 0..count {
        if i > 0 {
            out.push('\n');
        }
        let _ = write!(out, "{}", generate());
    }
    Ok(out)
}

fn authenticate(
    mac: Result<impl Mac, hmac::digest::InvalidLength>,
    bytes: &[u8],
) -> Result<String, String> {
    let mut mac = mac.map_err(|_| tr("HMAC 密钥长度无效"))?;
    mac.update(bytes);
    Ok(encode_hex(&mac.finalize().into_bytes()))
}

fn encode_hex(bytes: &[u8]) -> String {
    let mut text = String::with_capacity(2 * bytes.len());
    for b in bytes {
        let _ = write!(text, "{b:02x}");
    }
    text
}

fn utf8(bytes: Vec<u8>) -> Result<String, String> {
    String::from_utf8(bytes).map_err(|_| tr("解码结果不是有效的 UTF-8 文本").into())
}

fn hex(b: u8) -> Result<u8, String> {
    char::from(b)
        .to_digit(16)
        .map(|v| v as u8)
        .ok_or_else(|| tr("包含无效的十六进制字符").into())
}

fn decode_bytes(input: &str, url: bool) -> Result<String, String> {
    let mut decoded = Vec::with_capacity(input.len());
    let mut bytes = input.bytes().filter(|b| url || !b.is_ascii_whitespace());
    while let Some(byte) = bytes.next() {
        if url && byte != b'%' {
            decoded.push(byte);
            continue;
        }
        let hi = if url {
            bytes.next().ok_or_else(|| tr("不完整的 URL 转义"))?
        } else {
            byte
        };
        let lo = bytes.next().ok_or_else(|| {
            if url {
                tr("不完整的 URL 转义")
            } else {
                tr("十六进制编码须成对出现")
            }
        })?;
        decoded.push((hex(hi)? << 4) | hex(lo)?);
    }
    utf8(decoded)
}

// Decode UTF-16 escape pairs without reinterpreting quotes or newlines in regular text.
fn decode_unicode(input: &str) -> Result<String, String> {
    let mut encoded = input.encode_utf16().peekable();
    let mut units = Vec::new();
    while let Some(unit) = encoded.next() {
        if unit == b'\\' as u16
            && encoded
                .peek()
                .is_some_and(|&u| u == b'u' as u16 || u == b'U' as u16)
        {
            encoded.next();
            let mut value = 0u16;
            for _ in 0..4 {
                let b = encoded
                    .next()
                    .ok_or_else(|| tr("Unicode 转义须有四位十六进制数"))?;
                value = (value << 4)
                    | u16::from(hex(
                        u8::try_from(b).map_err(|_| tr("Unicode 转义格式错误"))?
                    )?);
            }
            units.push(value);
        } else {
            units.push(unit);
        }
    }
    String::from_utf16(&units).map_err(|_| tr("Unicode 代理项缺失或顺序错误").into())
}

#[cfg(test)]
mod tests {
    fn run(text: &str, mode: usize) -> Result<String, String> {
        super::run(text, "", mode)
    }

    #[test]
    fn hmac_rfc_4231_case_2() {
        let msg = "what do ya want for nothing?";
        assert_eq!(
            super::run(msg, "Jefe", 12).unwrap(),
            "5bdcc146bf60754e6a042426089575c75a003f089d2739839dec58b964ec3843"
        );
        assert_eq!(
            super::run(msg, "Jefe", 13).unwrap(),
            "164b7a7bfcf819e2e395fbe73b56e0a387bd64222e831fd610270cd7ea2505549758bf75c05a994a6d034f65f8f0e6fdcaeab1a34d4a6b4b636e070a38bce737"
        );
        assert!(run(msg, 12).is_err());
    }

    #[test]
    fn uuid_count_and_version() {
        for (mode, expected) in [(14, b'4'), (15, b'7')] {
            let ids = run("12", mode).unwrap();
            assert_eq!(ids.lines().count(), 12);
            assert!(
                ids.lines()
                    .all(|v| v.len() == 36 && v.as_bytes()[14] == expected)
            );
            assert_eq!(run("", mode).unwrap().len(), 36);
            assert!(run("0", mode).is_err());
            assert!(run("1001", mode).is_err());
        }
    }

    #[test]
    fn checksum_vectors() {
        assert_eq!(
            run("abc", 0).unwrap(),
            "ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad"
        );
        assert_eq!(run("abc", 1).unwrap().len(), 128);
        assert_eq!(
            run("abc", 2).unwrap(),
            "a9993e364706816aba3e25717850c26c9cd0d89d"
        );
        assert_eq!(run("abc", 3).unwrap(), "900150983cd24fb0d6963f7d28e17f72");
        assert_ne!(run("x", 0), run("x ", 0));
    }

    #[test]
    fn roundtrip() {
        for text in ["", "🌸中文\nspace +#% / ", r#"\u1234 "C:\Documents""#] {
            for encoder in [4, 6, 8, 10] {
                let encoded = run(text, encoder).unwrap();
                assert_eq!(run(&encoded, encoder + 1).unwrap(), text);
            }
        }
        assert_eq!(run("a+b,c?/@#", 6).unwrap(), "a%2Bb%2Cc%3F%2F%40%23");
        assert_eq!(run("61 62 63", 9).unwrap(), "abc");
        assert_eq!(run("6 1 6 2\t6 3", 9).unwrap(), "abc");
        assert_eq!(run("!'()*", 6).unwrap(), "!'()*");
        assert_eq!(run(r"\U0041\U0042", 11).unwrap(), "AB");
        assert_eq!(run(r"\ud83d\ude03", 11).unwrap(), "😃");
    }

    #[test]
    fn reject_malformed_encodings() {
        for input in ["%", "%A"] {
            assert_eq!(run(input, 7).unwrap_err(), "不完整的 URL 转义");
        }
        for (input, mode) in [
            ("====", 5),
            ("%Q1", 7),
            ("ff", 9),
            ("abc", 9),
            (r"\ud83d", 11),
            (r"\u000", 11),
            ("中%文", 7),
        ] {
            assert!(run(input, mode).is_err(), "{input}");
        }
    }
}

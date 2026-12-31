//! 兼容性预检只给出明显依赖的提前提示。实际能力仍由独立进程和模块加载器限制。

use rtools_i18n::tr;

/// 识别常见 Node.js 调用和模块导入，不会加载或执行脚本。
pub fn check_script(source: &str) -> Result<(), String> {
    let source = source.trim_start_matches('\u{feff}');
    if source.trim().is_empty() || source.contains('\0') {
        return Err(tr("preload 脚本为空或不是有效文本").into());
    }
    let mut tokens = Tokens(source.as_bytes()).peekable();
    let mut previous = None;
    while let Some(word) = tokens.next() {
        if word == b"if" && test_export(&mut tokens) {
            previous = None;
            continue;
        }
        let next = tokens.peek().copied();
        let unsupported = match word {
            b"require" => matches!(next, Some(b"(" | b".")),
            b"module" | b"process" => next == Some(b".") && previous != Some(b".".as_slice()),
            b"__dirname" | b"__filename" => previous != Some(b".".as_slice()),
            b"import" => previous != Some(b".".as_slice()) && next != Some(b":"),
            _ => false,
        };
        if unsupported {
            return Err(tr(
                "仅支持独立的 uTools preload 脚本，不支持 require、Node.js 或其他模块依赖",
            )
            .into());
        }
        previous = Some(word);
    }
    Ok(())
}

// 部分独立脚本额外为单元测试导出函数。只跳过带环境判断的赋值前缀，
// 继续检查赋值内容和后续代码。运行时仍然不提供 module 或 require。
fn test_export(tokens: &mut std::iter::Peekable<Tokens<'_>>) -> bool {
    let mut lookahead = tokens.clone();
    for word in ["(", "typeof", "module", "!", "=", "="] {
        if lookahead.next() != Some(word.as_bytes()) {
            return false;
        }
    }
    if !matches!(lookahead.next(), Some(b"'undefined'" | b"\"undefined\"")) {
        return false;
    }
    for word in [
        "&", "&", "module", ".", "exports", ")", "{", "module", ".", "exports", "=",
    ] {
        if lookahead.next() != Some(word.as_bytes()) {
            return false;
        }
    }
    *tokens = lookahead;
    true
}

/// 跳过字面量和注释，避免示例文本或注释里的 require 被误认为调用。
#[derive(Clone)]
struct Tokens<'a>(&'a [u8]);

impl<'a> Iterator for Tokens<'a> {
    type Item = &'a [u8];

    fn next(&mut self) -> Option<Self::Item> {
        while let Some((&c, rest)) = self.0.split_first() {
            let token = self.0;
            self.0 = rest;
            match c {
                b'/' if rest.starts_with(b"/") => {
                    self.0 = rest
                        .iter()
                        .position(|c| matches!(c, b'\n' | b'\r'))
                        .map_or(&[], |i| &rest[i + 1..]);
                }
                b'/' if rest.starts_with(b"*") => {
                    self.0 = rest[1..]
                        .windows(2)
                        .position(|p| p == b"*/")
                        .map_or(&[], |i| &rest[i + 3..]);
                }
                b'\'' | b'"' | b'`' => {
                    while let Some((&byte, tail)) = self.0.split_first() {
                        self.0 = tail;
                        if byte == c {
                            break;
                        }
                        if byte == b'\\' && !tail.is_empty() {
                            self.0 = &tail[1..];
                        }
                    }
                    return Some(&token[..token.len() - self.0.len()]);
                }
                _ if c.is_ascii_whitespace() => continue,
                _ if ident(c) => {
                    let len = rest.iter().take_while(|&&b| ident(b)).count();
                    self.0 = &rest[len..];
                    return Some(&token[..=len]);
                }
                _ => return Some(&token[..1]),
            }
        }
        None
    }
}

fn ident(b: u8) -> bool {
    b.is_ascii_alphanumeric() || matches!(b, b'_' | b'$') || !b.is_ascii()
}

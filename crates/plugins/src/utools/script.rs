//! 兼容性预检只给出明显依赖的提前提示。实际能力仍由独立进程和模块加载器限制。

use rtools_i18n::tr;
use std::collections::BTreeSet;

/// 识别常见 Node.js 调用和模块导入，不会加载或执行脚本。
pub fn check_script(source: &str) -> Result<(), String> {
    inspect(source, false).map(|_| ())
}

/// 文本插件的静态依赖仅用于建立快照；运行时不能向宿主请求新路径。
pub(super) fn requests(source: &str) -> Result<Option<BTreeSet<String>>, String> {
    inspect(source, true)
}

fn inspect(source: &str, common_js: bool) -> Result<Option<BTreeSet<String>>, String> {
    let source = source.trim_start_matches('\u{feff}');
    if source.trim().is_empty() || source.contains('\0') {
        return Err(tr("preload 脚本为空或不是有效文本").into());
    }
    let mut tokens = Tokens(source.as_bytes()).peekable();
    let mut previous = None;
    let mut imports = BTreeSet::new();
    let mut needs_module = false;
    while let Some(word) = tokens.next() {
        if word == b"if" && test_export(&mut tokens) {
            previous = None;
            continue;
        }
        let next = tokens.peek().copied();
        if common_js && previous != Some(b".".as_slice()) {
            needs_module |= matches!(word, b"__dirname" | b"__filename")
                || (matches!(word, b"module" | b"process" | b"Buffer") && next == Some(b"."));
        }
        if common_js && word == b"require" && next == Some(b"(") {
            tokens.next();
            let request = tokens
                .next()
                .and_then(literal)
                .filter(|_| tokens.next() == Some(b")".as_slice()))
                .ok_or_else(|| tr("插件只支持使用固定模块名的 require 调用"))?;
            imports.insert(request.to_owned());
            if imports.len() > 256 {
                return Err(tr("插件脚本数量过多").into());
            }
            previous = None;
            continue;
        }
        let unsupported = match word {
            b"require" => matches!(next, Some(b"(" | b".")),
            b"module" => !common_js && next == Some(b".") && previous != Some(b".".as_slice()),
            b"process" if next == Some(b".") && previous != Some(b".".as_slice()) => {
                !common_js || !matches!(tokens.clone().nth(1), Some(b"platform" | b"arch"))
            }
            b"__dirname" | b"__filename" => !common_js && previous != Some(b".".as_slice()),
            b"import" => previous != Some(b".".as_slice()) && next != Some(b":"),
            _ => false,
        };
        if unsupported {
            if common_js {
                return Err(tr("插件使用了不支持的系统接口或模块语法").into());
            }
            return Err(tr("网页插件的 preload 不能加载 require、Node.js 或其他模块").into());
        }
        previous = Some(word);
    }
    Ok((needs_module || !imports.is_empty()).then_some(imports))
}

fn literal(token: &[u8]) -> Option<&str> {
    if token.len() < 3
        || token.len() > 514
        || !matches!(token[0], b'\'' | b'"' | b'`')
        || token.last() != token.first()
    {
        return None;
    }
    let name = std::str::from_utf8(&token[1..token.len() - 1]).ok()?;
    (!name.contains(['\\', '\0']) && !name.contains("${")).then_some(name)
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

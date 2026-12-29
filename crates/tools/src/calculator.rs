//! Only the arithmetic grammar below is accepted. No embedded script engine.

use rtools_i18n::tr;
use std::f64::consts::{E, PI};

const CAP: usize = 2048;
type Math = Result<f64, &'static str>;

/// Don't take over a search for an app named after a number (e.g. 7-Zip).
pub fn calculate(input: &str) -> Option<String> {
    let s = input.trim();
    if s.is_empty() || s.len() > CAP || s.parse::<f64>().is_ok() || s.eq_ignore_ascii_case("e") {
        return None;
    }
    run(s, false).ok()
}

pub(crate) fn run(input: &str, degrees: bool) -> Result<String, String> {
    let input = input.trim();
    if input.len() > CAP {
        return Err(tr("算式不能超过 2048 字节").into());
    }
    let text = input.strip_prefix('=').unwrap_or(input).trim();
    let text = text.strip_suffix('=').unwrap_or(text).trim();
    if text.is_empty() {
        return Err(tr("请输入算式").into());
    }
    let text = text.to_ascii_lowercase();
    if let Some(date) = crate::timestamp::expression(&text) {
        return date;
    }
    if let Some(conversion) = crate::units::evaluate(&text) {
        return conversion;
    }
    let text = text
        .replace(['×', '＊', '·'], "*")
        .replace('÷', "/")
        .replace(['−', '－'], "-")
        .replace('＋', "+")
        .replace('（', "(")
        .replace('）', ")")
        .replace('％', "%")
        .replace('π', "pi")
        .replace("**", "^");
    if !text.is_ascii() {
        return Err(tr("算式包含不支持的字符").into());
    }
    // A lone decimal integer should not lose digits on a round-trip through f64.
    if let Ok(integer) = text.parse::<i128>() {
        return Ok(integer.to_string());
    }
    let mut parser = Parser {
        rest: &text,
        degrees,
    };
    let result = parser.expr(0, 0).map_err(tr)?;
    if !parser.rest.trim().is_empty() {
        return Err(tr("算式结尾有多余的内容").into());
    }
    Ok(format_number(result))
}

pub(super) fn format_number(value: f64) -> String {
    if value == 0.0 {
        return "0".into();
    }
    if value.fract() == 0.0 && value.abs() < 1e16 {
        return value.to_string();
    }
    // Drop the least significant floating-point noise, e.g. 0.1 + 0.2.
    // The rounded decimal representation of f64::MAX can exceed f64::MAX.
    let rounded = format!("{value:.14e}")
        .parse::<f64>()
        .ok()
        .filter(|n| n.is_finite())
        .unwrap_or(value);
    if (1e-6..1e21).contains(&value.abs()) {
        rounded.to_string()
    } else {
        format!("{rounded:e}")
    }
}

fn finite(value: f64) -> Math {
    if value.is_finite() {
        Ok(value)
    } else {
        Err("结果超出范围或函数参数无效")
    }
}

struct Parser<'a> {
    rest: &'a str,
    degrees: bool,
}

impl Parser<'_> {
    fn peek(&mut self) -> Option<u8> {
        self.rest = self.rest.trim_start();
        self.rest.as_bytes().first().copied()
    }

    fn expr(&mut self, min_power: u8, depth: usize) -> Math {
        if depth >= 48 {
            return Err("算式嵌套过深");
        }
        let first = self.peek().ok_or("算式缺少参数")?;
        let mut lhs = match first {
            b'+' | b'-' => {
                self.rest = &self.rest[1..];
                let sign = if first == b'-' { -1.0 } else { 1.0 };
                sign * self.expr(5, depth + 1)?
            }
            b'(' => self.group(depth)?,
            b'0'..=b'9' | b'.' => self.number()?,
            b'a'..=b'z' => {
                let len = self
                    .rest
                    .bytes()
                    .take_while(u8::is_ascii_alphanumeric)
                    .count();
                let (name, rest) = self.rest.split_at(len);
                self.rest = rest;
                match name {
                    "pi" => PI,
                    "e" => E,
                    _ => {
                        if self.peek() != Some(b'(') {
                            return Err("函数后需要括号");
                        }
                        let x = self.group(depth)?;
                        self.function(name, x)?
                    }
                }
            }
            _ => return Err("请输入数字、函数或括号"),
        };
        while let Some(op) = self.peek() {
            // Postfix percent (50%) and infix remainder (5 % 2) share one sign.
            if op == b'%'
                && !self.rest[1..]
                    .trim_start()
                    .starts_with(|c: char| c.is_ascii_alphanumeric() || c == '.' || c == '(')
            {
                self.rest = &self.rest[1..];
                lhs /= 100.0;
                continue;
            }
            if op == b'!' {
                if lhs.fract() != 0.0 || !(0.0..=170.0).contains(&lhs) {
                    return Err("阶乘只接受 0 到 170 的整数");
                }
                self.rest = &self.rest[1..];
                lhs = (1..=lhs as u32).map(f64::from).product();
                continue;
            }
            let implicit = op == b'(' || op.is_ascii_alphabetic();
            let op = if implicit { b'*' } else { op };
            let (left, right) = match op {
                b'+' | b'-' => (1, 2),
                b'*' | b'/' | b'%' => (3, 4),
                // Exponentiation is right associative and binds more strongly than unary minus.
                b'^' => (6, 5),
                _ => break,
            };
            if left < min_power {
                break;
            }
            if !implicit {
                self.rest = &self.rest[1..];
            }
            let rhs = self.expr(right, depth + 1)?;
            lhs = finite(match op {
                b'+' => lhs + rhs,
                b'-' => lhs - rhs,
                b'*' => lhs * rhs,
                b'/' | b'%' if rhs == 0.0 => return Err("除数不能为零"),
                b'/' => lhs / rhs,
                b'%' => lhs % rhs,
                b'^' => lhs.powf(rhs),
                _ => return Err("无法识别的运算符"),
            })?;
        }
        Ok(lhs)
    }

    fn group(&mut self, depth: usize) -> Math {
        self.rest = &self.rest[1..];
        let value = self.expr(0, depth + 1)?;
        self.rest = self
            .rest
            .trim_start()
            .strip_prefix(')')
            .ok_or("缺少右括号")?;
        Ok(value)
    }

    fn number(&mut self) -> Math {
        let s = self.rest.as_bytes();
        let mut n = 0;
        while s.get(n).is_some_and(u8::is_ascii_digit) {
            n += 1;
        }
        if s.get(n) == Some(&b'.') {
            n += 1;
            while s.get(n).is_some_and(u8::is_ascii_digit) {
                n += 1;
            }
        }
        if s.get(n) == Some(&b'e') {
            let first = n + if matches!(s.get(n + 1), Some(b'+' | b'-')) {
                2
            } else {
                1
            };
            if s.get(first).is_some_and(u8::is_ascii_digit) {
                n = first;
                while s.get(n).is_some_and(u8::is_ascii_digit) {
                    n += 1;
                }
            }
        }
        let (number, rest) = self.rest.split_at(n);
        self.rest = rest;
        finite(number.parse().map_err(|_| "数字格式错误")?)
    }

    fn function(&self, name: &str, x: f64) -> Math {
        let radians = if self.degrees { x.to_radians() } else { x };
        let angle = |a: f64| if self.degrees { a.to_degrees() } else { a };
        finite(match name {
            "sqrt" => x.sqrt(),
            "cbrt" => x.cbrt(),
            "sin" => radians.sin(),
            "cos" => radians.cos(),
            "tan" => radians.tan(),
            "asin" => angle(x.asin()),
            "acos" => angle(x.acos()),
            "atan" => angle(x.atan()),
            "log" | "log10" => x.log10(),
            "log2" => x.log2(),
            "ln" => x.ln(),
            "abs" => x.abs(),
            "round" => x.round(),
            "floor" => x.floor(),
            "ceil" => x.ceil(),
            "exp" => x.exp(),
            _ => return Err("不支持该函数"),
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn operators() {
        let examples = [
            ("(2 + 3) × sqrt(16)", "20"),
            ("=0.1+0.2", "0.3"),
            ("2^3^2", "512"),
            ("-2^2", "-4"),
            ("2^-3", "0.125"),
            ("12÷(3+1)", "3"),
            ("（2＋3）×2", "10"),
            ("2(3+1)", "8"),
            ("2pi/pi", "2"),
            ("sin(π/2)", "1"),
            ("log2(8) + 5!", "123"),
            ("9%5", "4"),
            ("100 × 12%", "12"),
            ("2e-4 + 1", "1.0002"),
            ("2e3/2", "1000"),
            ("1 GB to MB", "1024 MB"),
            ("0xFF", "255"),
            ("2.5公斤转斤", "5 斤"),
        ];
        for (expr, expected) in examples {
            assert_eq!(calculate(expr).as_deref(), Some(expected), "{expr}");
        }
        assert_eq!(run("sin(30)", true).unwrap(), "0.5");
        assert_eq!(run("9007199254740993", false).unwrap(), "9007199254740993");
    }

    #[test]
    fn finite_boundaries_remain_finite() {
        for n in [f64::MAX, -f64::MAX, f64::MIN_POSITIVE, f64::from_bits(1)] {
            let output = calculate(&format!("{n:e} + 0"))
                .unwrap()
                .parse::<f64>()
                .unwrap();
            assert!(output.is_finite() && output != 0.0);
        }
        assert!(calculate("1.7976931348623157e308 * 2").is_none());
    }

    #[test]
    fn rejects_bad_queries() {
        for s in [
            "",
            "7",
            "7-Zip",
            "e",
            "abc",
            "12/0",
            "(-1)!",
            "171!",
            "sqrt(-1)",
            "system(1)",
            "(1+2",
            "1+2)",
            "1 2",
            "1.2.3",
            "1e999+1",
            "1;panic",
            "ln(0)",
            "1 +",
            "(-)",
            "📁",
        ] {
            assert_eq!(calculate(s), None, "{s}");
        }
        assert_eq!(calculate(&"(".repeat(2000)), None);
        assert_eq!(calculate(&"2^".repeat(1000)), None);
        assert_eq!(calculate(&"-".repeat(2000)), None);
    }
}

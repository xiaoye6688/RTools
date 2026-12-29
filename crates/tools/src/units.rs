//! Inline unit conversions, matching the legacy launcher's Chinese and English syntax.
use crate::calculator::format_number;
use rtools_i18n::tr;
use std::f64::consts::PI;

#[derive(PartialEq)]
enum Dimension {
    Length,
    Mass,
    Area,
    Volume,
    Speed,
    Angle,
    Storage,
    Energy,
    Time,
    Css,
    Temperature,
}

// The factor multiplies the numeric value into that dimension's base unit.
// Storage abbreviations retain the launcher's Windows convention (1 KB = 1024 B).
fn unit(name: &str) -> Option<(Dimension, f64)> {
    use Dimension::*;
    Some(match name {
        "mm" | "毫米" | "millimeter" | "millimeters" | "millimetre" | "millimetres" => {
            (Length, 0.001)
        }
        "cm" | "厘米" | "centimeter" | "centimeters" | "centimetre" | "centimetres" => {
            (Length, 0.01)
        }
        "m" | "米" | "公尺" | "meter" | "meters" | "metre" | "metres" => (Length, 1.0),
        "km" | "千米" | "公里" | "kilometer" | "kilometers" | "kilometre" | "kilometres" => {
            (Length, 1000.0)
        }
        "in" | "英寸" | "吋" | "inch" | "inches" => (Length, 0.0254),
        "ft" | "英尺" | "呎" | "foot" | "feet" => (Length, 0.3048),
        "yd" | "码" | "yard" | "yards" => (Length, 0.9144),
        "mi" | "英里" | "mile" | "miles" => (Length, 1609.344),
        "nmi" | "海里" | "nauticalmile" | "nauticalmiles" => (Length, 1852.0),

        "mg" | "毫克" | "milligram" | "milligrams" => (Mass, 1e-6),
        "g" | "克" | "gram" | "grams" => (Mass, 0.001),
        "kg" | "公斤" | "千克" | "kilogram" | "kilograms" | "kilo" | "kilos" => (Mass, 1.0),
        "t" | "吨" | "公吨" | "tonne" | "tonnes" => (Mass, 1000.0),
        "oz" | "盎司" | "ounce" | "ounces" => (Mass, 0.028349523125),
        "lb" | "磅" | "lbs" | "pound" | "pounds" => (Mass, 0.45359237),
        "斤" | "市斤" | "jin" | "catty" => (Mass, 0.5),
        "两" | "liang" | "tael" => (Mass, 0.05),

        "mm²" | "mm2" | "平方毫米" | "sqmm" => (Area, 1e-6),
        "cm²" | "cm2" | "平方厘米" | "sqcm" => (Area, 1e-4),
        "m²" | "m2" | "平方米" | "平米" | "sqm" => (Area, 1.0),
        "km²" | "km2" | "平方千米" | "平方公里" | "sqkm" => (Area, 1e6),
        "ha" | "公顷" | "hectare" | "hectares" => (Area, 1e4),
        "亩" | "市亩" | "mu" => (Area, 1e4 / 15.0),
        "in²" | "in2" | "平方英寸" | "sqin" => (Area, 0.00064516),
        "ft²" | "ft2" | "平方英尺" | "sqft" => (Area, 0.09290304),
        "yd²" | "yd2" | "平方码" | "sqyd" => (Area, 0.83612736),
        "mi²" | "mi2" | "平方英里" | "sqmi" => (Area, 2589988.110336),
        "ac" | "英亩" | "acre" | "acres" => (Area, 4046.8564224),

        "ml" | "毫升" | "milliliter" | "milliliters" | "millilitre" | "millilitres" | "cm³"
        | "cm3" | "立方厘米" | "cc" => (Volume, 0.001),
        "l" | "公升" | "升" | "liter" | "liters" | "litre" | "litres" => (Volume, 1.0),
        "m³" | "m3" | "立方米" | "方" => (Volume, 1000.0),
        "tsp" | "茶匙" | "teaspoon" | "teaspoons" => (Volume, 0.00492892159375),
        "tbsp" | "汤匙" | "tablespoon" | "tablespoons" => (Volume, 0.01478676478125),
        "floz" | "fl oz" | "液体盎司" | "fluidounce" | "fluidounces" => {
            (Volume, 0.0295735295625)
        }
        "cup" | "杯" | "cups" => (Volume, 0.2365882365),
        "pt" | "品脱" | "pint" | "pints" => (Volume, 0.473176473),
        "qt" | "夸脱" | "quart" | "quarts" => (Volume, 0.946352946),
        "gal" | "加仑" | "美制加仑" | "gallon" | "gallons" => (Volume, 3.785411784),
        "impgal" | "英制加仑" | "ukgal" => (Volume, 4.54609),

        "m/s" | "米每秒" | "米/秒" | "mps" => (Speed, 1.0),
        "km/h" | "千米每小时" | "公里每小时" | "千米/时" | "公里/时" | "公里/小时" | "kmh"
        | "kph" => (Speed, 1.0 / 3.6),
        "mph" | "英里每小时" | "英里/时" | "mi/h" => (Speed, 0.44704),
        "ft/s" | "英尺每秒" | "英尺/秒" | "fps" => (Speed, 0.3048),
        "kn" | "节" | "kt" | "knot" | "knots" => (Speed, 1852.0 / 3600.0),
        "mach" | "马赫" => (Speed, 340.29),

        "°" | "度" | "deg" | "degree" | "degrees" => (Angle, PI / 180.0),
        "圈" | "周" | "整圆" | "turn" | "turns" | "circle" | "rev" => (Angle, PI * 2.0),
        "直角" | "rightangle" => (Angle, PI / 2.0),
        "gon" | "百分度" | "grad" | "gradian" | "gradians" => (Angle, PI / 200.0),
        "′" | "角分" | "arcmin" | "arcminute" | "arcminutes" => (Angle, PI / 10800.0),
        "″" | "角秒" | "arcsec" | "arcsecond" | "arcseconds" => (Angle, PI / 648000.0),
        "rad" | "弧度" | "radian" | "radians" => (Angle, 1.0),
        "mrad" | "毫弧度" | "milliradian" | "milliradians" => (Angle, 0.001),

        "bit" | "比特" | "bits" => (Storage, 0.125),
        "b" | "字节" | "byte" | "bytes" => (Storage, 1.0),
        "kilobyte" | "kilobytes" => (Storage, 1e3),
        "megabyte" | "megabytes" => (Storage, 1e6),
        "gigabyte" | "gigabytes" => (Storage, 1e9),
        "terabyte" | "terabytes" => (Storage, 1e12),
        "petabyte" | "petabytes" => (Storage, 1e15),
        "kb" | "kib" | "kibibyte" | "kibibytes" => (Storage, 1024.0),
        "mb" | "mib" | "mebibyte" | "mebibytes" => (Storage, 1024f64.powi(2)),
        "gb" | "gib" | "gibibyte" | "gibibytes" => (Storage, 1024f64.powi(3)),
        "tb" | "tib" | "tebibyte" | "tebibytes" => (Storage, 1024f64.powi(4)),
        "pb" | "pib" | "pebibyte" | "pebibytes" => (Storage, 1024f64.powi(5)),

        "j" | "焦耳" | "焦" | "joule" | "joules" => (Energy, 1.0),
        "kj" | "千焦" | "千焦耳" | "kilojoule" | "kilojoules" => (Energy, 1e3),
        "mj" | "兆焦" | "兆焦耳" | "megajoule" | "megajoules" => (Energy, 1e6),
        "wh" | "瓦时" | "w·h" | "watthour" | "watthours" => (Energy, 3600.0),
        "kwh" | "千瓦时" | "度电" | "kw·h" | "kilowatthour" | "kilowatthours" => {
            (Energy, 3.6e6)
        }
        "cal" | "卡" | "卡路里" | "calorie" | "calories" => (Energy, 4.1868),
        "kcal" | "大卡" | "千卡" | "kilocalorie" | "kilocalories" => (Energy, 4186.8),
        "btu" | "英热单位" => (Energy, 1055.05585262),
        "ft·lbf" | "英尺磅" | "ftlbf" | "ftlb" => (Energy, 1.3558179483314),

        "ms" | "毫秒" | "millisecond" | "milliseconds" => (Time, 0.001),
        "s" | "秒" | "second" | "seconds" => (Time, 1.0),
        "min" | "分" | "分钟" | "minute" | "minutes" => (Time, 60.0),
        "h" | "时" | "小时" | "hour" | "hours" => (Time, 3600.0),
        "d" | "天" | "日" | "day" | "days" => (Time, 86400.0),
        "星期" | "week" | "weeks" => (Time, 604800.0),
        "px" => (Css, 1.0),
        "rem" => (Css, 16.0),

        // Absolute temperatures also need an origin, handled separately below.
        "c" | "°c" | "℃" | "摄氏度" | "celsius" | "k" | "开" | "开尔文" | "kelvin" => {
            (Temperature, 1.0)
        }
        "f" | "°f" | "℉" | "华氏度" | "fahrenheit" | "r" | "°r" | "兰氏度" | "rankine" => {
            (Temperature, 5.0 / 9.0)
        }
        _ => return None,
    })
}

fn temperature(name: &str) -> (&'static str, f64) {
    match name {
        "k" | "开" | "开尔文" | "kelvin" => ("K", 273.15),
        "f" | "°f" | "℉" | "华氏度" | "fahrenheit" => ("°F", 32.0),
        "r" | "°r" | "兰氏度" | "rankine" => ("°R", 491.67),
        _ => ("°C", 0.0),
    }
}

fn convert(raw: &str, from: &str, to: &str) -> Option<Result<String, String>> {
    let (category, factor) = unit(from)?;
    let (target, scale) = unit(to)?;
    if category != target {
        return Some(Err(tr("这两个单位的类型不同，无法换算").into()));
    }
    let amount = raw.parse::<f64>().ok()?;
    let (result, suffix, digits) = match category {
        Dimension::Temperature => {
            let (_, start) = temperature(from);
            let (name, end) = temperature(to);
            let celsius = (amount - start) * factor;
            if celsius < -273.15 - 1e-10 {
                return Some(Err(tr("温度不能低于绝对零度").into()));
            }
            (celsius / scale + end, name.to_string(), 2)
        }
        Dimension::Storage if to.len() <= 3 && to.ends_with('b') => (
            amount * (factor / scale),
            to.to_ascii_uppercase().replace("IB", "iB"),
            4,
        ),
        _ => (amount * (factor / scale), to.to_string(), 4),
    };
    if !result.is_finite() {
        return Some(Err(tr("换算结果超出数值范围").into()));
    }
    let rounded = format!("{result:.digits$}").parse::<f64>().ok()?;
    let value = if rounded == 0.0 && digits != 2 {
        result
    } else {
        rounded
    };
    Some(Ok(format!("{} {suffix}", format_number(value))))
}

fn radix(raw: &str, target: &str) -> Option<String> {
    let (base, digits) = if let Some(s) = raw.strip_prefix("0x") {
        (16, s)
    } else if let Some(s) = raw.strip_prefix("0o") {
        (8, s)
    } else if let Some(s) = raw.strip_prefix("0b") {
        (2, s)
    } else {
        (10, raw)
    };
    if !digits.as_bytes().first()?.is_ascii_alphanumeric() {
        return None;
    }
    let n = u128::from_str_radix(digits, base).ok()?;
    Some(match target {
        "hex" | "十六进制" => format!("0x{n:X}"),
        "bin" | "二进制" => format!("0b{n:b}"),
        "oct" | "八进制" => format!("0o{n:o}"),
        "dec" | "十进制" => n.to_string(),
        _ => return None,
    })
}

pub(crate) fn evaluate(text: &str) -> Option<Result<String, String>> {
    let first = text.as_bytes().first()?;
    if !first.is_ascii_digit() && !b".+-".contains(first) {
        return None;
    }
    if ["0x", "0o", "0b"].iter().any(|s| text.starts_with(s))
        && let Some(answer) = radix(text, "dec")
    {
        return Some(Ok(answer));
    }
    // The 'e' exponent sign is part of the numeric prefix in e.g. 1e-3m to cm.
    let index = text.find(|c: char| !c.is_ascii_digit() && !".+-e".contains(c))?;
    let (raw, rest) = text.split_at(index);
    for separator in [
        "转换成",
        "转换为",
        "换算成",
        "换算为",
        "转成",
        "转为",
        "换成",
        "等于多少",
        "合多少",
        "是多少",
        "转",
        "→",
        "->",
        "=",
        "to",
        "in",
        "as",
    ] {
        // "in" and "to" can also be part of unit names such as inch or tonne.
        for (index, _) in rest.match_indices(separator) {
            let from = rest[..index].trim();
            let to = rest[index + separator.len()..].trim();
            if let Some(answer) = convert(raw, from, to) {
                return Some(answer);
            }
            if let Some(answer) = radix(text[..raw.len() + index].trim(), to) {
                return Some(Ok(answer));
            }
        }
    }
    None
}

#[cfg(test)]
mod tests {
    use super::evaluate;

    #[test]
    fn examples() {
        for (input, expected) in [
            ("0xffffffffffffffff", "18446744073709551615"),
            ("0o177 to bin", "0b1111111"),
            ("0b1010 in dec", "10"),
            ("255转十六进制", "0xFF"),
            ("1.5km转米", "1500 米"),
            ("1e-3m to cm", "0.1 cm"),
            ("1e308km to km", "1e308 km"),
            ("1 inch in cm", "2.54 cm"),
            ("4斤等于多少公斤", "2 公斤"),
            ("1公顷换算成亩", "15 亩"),
            ("1m³→升", "1000 升"),
            ("36km/h->m/s", "10 m/s"),
            ("1圈转度", "360 度"),
            ("180° to rad", "3.1416 rad"),
            ("1gb=mb", "1024 MB"),
            ("1gigabyte to b", "1000000000 B"),
            ("1度电转千焦", "3600 千焦"),
            ("24小时=天", "1 天"),
            ("-40℃转华氏度", "-40 °F"),
            ("32f to c", "0 °C"),
            ("0k to ℃", "-273.15 °C"),
            ("24px to rem", "1.5 rem"),
        ] {
            assert_eq!(evaluate(input).unwrap().unwrap(), expected, "{input}");
        }
        assert!(evaluate("1kg to m").unwrap().is_err());
        assert!(evaluate("-1k to ℃").unwrap().is_err());
        assert!(evaluate("1e309 km to mm").unwrap().is_err());
    }
}

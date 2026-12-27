//! Render the legacy QR plugin's exact matrix format. We never invoke an SVG
//! parser, resolve URLs, or pass plugin-provided image files to the GUI.
use png::{BitDepth, ColorType, Encoder};

pub(super) fn rasterize(source: &str) -> Option<Vec<u8>> {
    if source.len() > 384 * 1024 {
        return None;
    }
    let remaining =
        source.strip_prefix(r#"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 "#)?;
    let (dim, remaining) = remaining.split_once(' ')?;
    let dim: usize = dim.parse().ok()?;
    // Versions 1 through 40 plus a four-module quiet zone on each edge.
    if !(29..=185).contains(&dim) || !(dim - 29).is_multiple_of(4) {
        return None;
    }
    let width = dim * 8;
    let prefix = format!(
        r##"{dim}" width="{width}" height="{width}" shape-rendering="crispEdges"><rect width="100%" height="100%" fill="#FFFFFF"/><path d=""##
    );
    let path = remaining
        .strip_prefix(&prefix)?
        .strip_suffix(r##"" fill="#000000"/></svg>"##)?;
    let scale = (1024 / dim).min(8);
    let side = dim * scale;
    let mut pixels = vec![255; side * side];
    let mut count = 0;
    for command in path.strip_prefix('M')?.split('M') {
        let (x, y) = command.strip_suffix("h1v1h-1z")?.split_once(',')?;
        let x = x.parse::<usize>().ok()?;
        let y = y.parse::<usize>().ok()?;
        count += 1;
        if count > dim * dim || !(4..dim - 4).contains(&x) || !(4..dim - 4).contains(&y) {
            return None;
        }
        for dy in 0..scale {
            let start = (y * scale + dy) * side + x * scale;
            pixels[start..start + scale].fill(0);
        }
    }
    let mut png = Vec::new();
    let mut encoder = Encoder::new(&mut png, side as u32, side as u32);
    encoder.set_color(ColorType::Grayscale);
    encoder.set_depth(BitDepth::Eight);
    let mut writer = encoder.write_header().ok()?;
    writer.write_image_data(&pixels).ok()?;
    writer.finish().ok()?;
    (png.len() <= 128 * 1024).then_some(png)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reject_unrecognized_or_out_of_range_sources() {
        let valid = r##"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 29 29" width="232" height="232" shape-rendering="crispEdges"><rect width="100%" height="100%" fill="#FFFFFF"/><path d="M4,4h1v1h-1z" fill="#000000"/></svg>"##;
        assert!(rasterize(valid).unwrap().starts_with(b"\x89PNG\r\n\x1a\n"));
        assert!(rasterize(&valid.replace("M4,4", "M29,4")).is_none());
        assert!(rasterize(&valid.replace("M4,4", "M4,3")).is_none());
        assert!(rasterize(&valid.replace("M4,4", "url(x)")).is_none());
        assert!(rasterize("file:///local.svg").is_none());
    }
}

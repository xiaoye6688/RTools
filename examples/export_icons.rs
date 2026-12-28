//! 从同一份 SVG 生成桌面端和安装器资源。只在修改图标时运行。
use image::{
    ExtendedColorType,
    codecs::ico::{IcoEncoder, IcoFrame},
};
use resvg::{
    tiny_skia::{Pixmap, Transform},
    usvg::{Options, Tree},
};
use std::{collections::BTreeMap, error::Error, fs, path::Path};

fn main() -> Result<(), Box<dyn Error>> {
    let assets = Path::new(env!("CARGO_MANIFEST_DIR")).join("assets");
    let svg = Tree::from_data(&fs::read(assets.join("rtools.svg"))?, &Options::default())?;
    let mut images = BTreeMap::new();
    // 从矢量原稿直接栅格化每一帧，避免连续缩放造成模糊。
    for n in [16, 24, 32, 48, 64, 128, 256, 512, 1024] {
        let scale = n as f32 / svg.size().width();
        let mut frame = Pixmap::new(n, n).ok_or("无法分配图标画布")?;
        resvg::render(
            &svg,
            Transform::from_scale(scale, scale),
            &mut frame.as_mut(),
        );
        images.insert(n, frame.encode_png()?);
    }
    let frames = images
        .range(..=256)
        .map(|(&n, png)| IcoFrame::with_encoded(png.as_slice(), n, n, ExtendedColorType::Rgba8))
        .collect::<Result<Vec<_>, _>>()?;
    let mut ico = Vec::new();
    IcoEncoder::new(&mut ico).encode_images(&frames)?;

    // 在 Mac 上同时生成不足 256 像素的缩略图和 Retina 图标。
    #[cfg(target_os = "macos")]
    {
        let work = tempfile::tempdir()?;
        let set = work.path().join("RTools.iconset");
        fs::create_dir(&set)?;
        for n in [16, 32, 128, 256, 512] {
            fs::write(set.join(format!("icon_{n}x{n}.png")), &images[&n])?;
            fs::write(set.join(format!("icon_{n}x{n}@2x.png")), &images[&(n * 2)])?;
        }
        let result = std::process::Command::new("iconutil")
            .args(["-c", "icns"])
            .arg(&set)
            .status()?;
        if !result.success() {
            return Err("无法生成 Mac 图标".into());
        }
        fs::copy(work.path().join("RTools.icns"), assets.join("RTools.icns"))?;
    }
    fs::write(assets.join("icon.ico"), ico)?;
    fs::write(assets.join("rtools.png"), &images[&512])?;
    Ok(())
}

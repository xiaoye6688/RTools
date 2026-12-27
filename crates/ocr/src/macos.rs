use image::{DynamicImage, GrayImage, ImageFormat};
use objc2::{AnyThread, available, rc::autoreleasepool};
use objc2_foundation::{NSArray, NSData, NSDictionary, NSString};
use objc2_vision::{
    VNImageRequestHandler, VNRecognizeTextRequest, VNRequest, VNRequestTextRecognitionLevel,
};
use std::io::Cursor;

pub(super) fn read(gray: GrayImage) -> Result<Vec<String>, String> {
    if !available!(macos = 10.15) {
        return Err("本地文字识别需要 macOS 10.15 或更高版本".into());
    }
    // Feeding a re-encoded image avoids asking Vision to parse the original
    // file's metadata and applies the same resource limits on both platforms.
    let mut png = Cursor::new(Vec::new());
    DynamicImage::ImageLuma8(gray)
        .write_to(&mut png, ImageFormat::Png)
        .map_err(|_| "无法准备文字识别图片")?;
    autoreleasepool(|_| {
        let data = NSData::with_bytes(png.get_ref());
        let request = VNRecognizeTextRequest::new();
        request.setRecognitionLevel(VNRequestTextRecognitionLevel::Accurate);
        if available!(macos = 13.0) {
            request.setAutomaticallyDetectsLanguage(true);
        } else if available!(macos = 11.0) {
            let chinese = NSString::from_str("zh-Hans");
            let english = NSString::from_str("en-US");
            request
                .setRecognitionLanguages(&NSArray::<NSString>::from_slice(&[&chinese, &english]));
        }
        let handler = VNImageRequestHandler::initWithData_options(
            VNImageRequestHandler::alloc(),
            &data,
            &NSDictionary::new(),
        );
        let requests = NSArray::<VNRequest>::from_slice(&[&request]);
        handler
            .performRequests_error(&requests)
            .map_err(|error| format!("macOS 文字识别失败，{}", error.localizedDescription()))?;
        let mut lines = Vec::new();
        if let Some(results) = request.results() {
            for index in 0..results.count() {
                let candidates = results.objectAtIndex(index).topCandidates(1);
                if let Some(best) = candidates.firstObject() {
                    lines.push(best.string().to_string());
                }
            }
        }
        Ok(lines)
    })
}

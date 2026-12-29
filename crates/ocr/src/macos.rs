use image::{DynamicImage, GrayImage, ImageFormat};
use objc2::{
    AnyThread, ClassType, available, msg_send,
    rc::{Retained, autoreleasepool},
};
use objc2_foundation::{NSArray, NSData, NSDictionary, NSIndexSet, NSString};
use objc2_vision::{
    VNImageRequestHandler, VNRecognizeTextRequest, VNRequest, VNRequestTextRecognitionLevel,
};
use rtools_i18n::{tr, trf};
use std::io::Cursor;

// 新版 Vision 的自动语言模型首次编译可能耗时数十秒，甚至失败。
// 仅在系统仍声明支持时使用较轻的中英文模型，保留默认模型作为回退。
#[allow(deprecated)]
fn bilingual_request() -> Option<Retained<VNRecognizeTextRequest>> {
    let revision = objc2_vision::VNRecognizeTextRequestRevision2;
    // SAFETY: 必须查询具体请求子类的 supportedRevisions，返回对象为 NSIndexSet。
    let revisions: Retained<NSIndexSet> =
        unsafe { msg_send![VNRecognizeTextRequest::class(), supportedRevisions] };
    if !revisions.containsIndex(revision) {
        return None;
    }
    let request = VNRecognizeTextRequest::new();
    // SAFETY: 上面已确认当前系统支持此请求版本。
    unsafe { request.setRevision(revision) };
    request.setRecognitionLanguages(&NSArray::<NSString>::from_slice(&[
        &NSString::from_str("zh-Hans"),
        &NSString::from_str("en-US"),
    ]));
    Some(request)
}

pub(super) fn read(gray: GrayImage) -> Result<Vec<String>, String> {
    if !available!(macos = 10.15) {
        return Err(tr("本地文字识别需要 macOS 10.15 或更高版本").into());
    }
    // Feeding a re-encoded image avoids asking Vision to parse the original
    // file's metadata and applies the same resource limits on both platforms.
    let mut png = Cursor::new(Vec::new());
    DynamicImage::ImageLuma8(gray)
        .write_to(&mut png, ImageFormat::Png)
        .map_err(|_| tr("无法准备文字识别图片"))?;
    autoreleasepool(|_| {
        let data = NSData::with_bytes(png.get_ref());
        if available!(macos = 11.0)
            && let Some(request) = bilingual_request()
            && let Ok(lines) = perform(&data, &request)
            && lines.iter().any(|s| !s.trim().is_empty())
        {
            return Ok(lines);
        }
        let request = VNRecognizeTextRequest::new();
        if available!(macos = 13.0) {
            request.setAutomaticallyDetectsLanguage(true);
        } else if available!(macos = 11.0) {
            let chinese = NSString::from_str("zh-Hans");
            let english = NSString::from_str("en-US");
            request
                .setRecognitionLanguages(&NSArray::<NSString>::from_slice(&[&chinese, &english]));
        }
        perform(&data, &request)
    })
}

fn perform(data: &NSData, request: &VNRecognizeTextRequest) -> Result<Vec<String>, String> {
    request.setRecognitionLevel(VNRequestTextRecognitionLevel::Accurate);
    let handler = VNImageRequestHandler::initWithData_options(
        VNImageRequestHandler::alloc(),
        data,
        &NSDictionary::new(),
    );
    let requests = NSArray::<VNRequest>::from_slice(&[request]);
    handler
        .performRequests_error(&requests)
        .map_err(|error| trf!("macOS 文字识别失败，{}", error.localizedDescription()))?;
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
}

// 与 dmg-settings.py 的窗口尺寸和图标中心对齐，输出普通及 Retina 两套背景。
import AppKit

let folder = URL(fileURLWithPath: CommandLine.arguments[1], isDirectory: true)
let size = NSSize(width: 620, height: 398)
let accent = NSColor(srgbRed: 0.98, green: 0.38, blue: 0.15, alpha: 1)
let ink = NSColor(srgbRed: 0.12, green: 0.13, blue: 0.16, alpha: 1)

func label(_ title: String, y: CGFloat, font: NSFont, color: NSColor) {
    let attributes: [NSAttributedString.Key: Any] = [.font: font, .foregroundColor: color]
    let text = title as NSString
    let bounds = text.size(withAttributes: attributes)
    let point = NSPoint(x: round((size.width - bounds.width) / 2),
                        y: round(size.height - y - bounds.height / 2))
    text.draw(at: point, withAttributes: attributes)
}

for scale in [1, 2] {
    let bitmap = NSBitmapImageRep(bitmapDataPlanes: nil, pixelsWide: Int(size.width) * scale,
        pixelsHigh: Int(size.height) * scale, bitsPerSample: 8, samplesPerPixel: 4,
        hasAlpha: true, isPlanar: false, colorSpaceName: .deviceRGB,
        bytesPerRow: 0, bitsPerPixel: 0)!
    NSGraphicsContext.saveGraphicsState()
    let context = NSGraphicsContext(bitmapImageRep: bitmap)!
    NSGraphicsContext.current = context
    context.cgContext.scaleBy(x: CGFloat(scale), y: CGFloat(scale))
    let canvas = NSRect(origin: .zero, size: size)
    let warm = NSColor(srgbRed: 1, green: 0.96, blue: 0.93, alpha: 1)
    NSGradient(starting: warm, ending: .white)!.draw(in: canvas, angle: -90)

    // 访达在所有语言下共用此图片。只保留品牌和拖放方向，避免写入构建机的语言。
    label("RTools", y: 58, font: .systemFont(ofSize: 28, weight: .bold), color: ink)

    let arrow = NSBezierPath()
    let y = size.height - 169
    arrow.move(to: NSPoint(x: 256, y: y))
    arrow.line(to: NSPoint(x: 364, y: y))
    arrow.move(to: NSPoint(x: 346, y: y + 18))
    arrow.line(to: NSPoint(x: 364, y: y))
    arrow.line(to: NSPoint(x: 346, y: y - 18))
    arrow.lineWidth = 5
    arrow.lineCapStyle = .round
    arrow.lineJoinStyle = .round
    accent.setStroke()
    arrow.stroke()

    NSGraphicsContext.restoreGraphicsState()
    bitmap.size = size
    let name = scale == 1 ? "background.png" : "background@2x.png"
    try bitmap.representation(using: .png, properties: [:])!.write(to: folder.appendingPathComponent(name))
}

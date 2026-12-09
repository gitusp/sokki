// Draws the menu bar icons for the input modes as template TIFFs, 16 pt at 1x and 2x.
//
//   swift scripts/macos-icons.swift <dir>

import AppKit

let icons: [(file: String, glyph: String)] = [
    ("Hiragana.tiff", "あ"),
    ("Katakana.tiff", "ア"),
    ("HankakuKatakana.tiff", "ｱ"),
    ("Ascii.tiff", "A"),
    ("ZenkakuAscii.tiff", "Ａ"),
]

func bitmap(_ glyph: String, points: CGFloat, scale: CGFloat) -> NSBitmapImageRep {
    let pixels = Int(points * scale)
    let rep = NSBitmapImageRep(
        bitmapDataPlanes: nil, pixelsWide: pixels, pixelsHigh: pixels, bitsPerSample: 8,
        samplesPerPixel: 4, hasAlpha: true, isPlanar: false, colorSpaceName: .deviceRGB,
        bytesPerRow: 0, bitsPerPixel: 0)!
    rep.size = NSSize(width: points, height: points)
    NSGraphicsContext.saveGraphicsState()
    NSGraphicsContext.current = NSGraphicsContext(bitmapImageRep: rep)
    let text = NSAttributedString(string: glyph, attributes: [
        .font: NSFont.systemFont(ofSize: points * 0.8, weight: .semibold),
        .foregroundColor: NSColor.black,
    ])
    let bounds = text.boundingRect(with: .zero, options: [.usesLineFragmentOrigin])
    text.draw(at: NSPoint(x: (points - bounds.width) / 2, y: (points - bounds.height) / 2))
    NSGraphicsContext.restoreGraphicsState()
    return rep
}

guard CommandLine.arguments.count == 2 else {
    FileHandle.standardError.write(Data("usage: macos-icons.swift <dir>\n".utf8))
    exit(1)
}
let dir = URL(fileURLWithPath: CommandLine.arguments[1])
try FileManager.default.createDirectory(at: dir, withIntermediateDirectories: true)
for icon in icons {
    let image = NSImage(size: NSSize(width: 16, height: 16))
    image.addRepresentation(bitmap(icon.glyph, points: 16, scale: 1))
    image.addRepresentation(bitmap(icon.glyph, points: 16, scale: 2))
    try image.tiffRepresentation!.write(to: dir.appendingPathComponent(icon.file))
}

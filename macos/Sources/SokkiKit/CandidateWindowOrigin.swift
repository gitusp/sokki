import CoreGraphics

/// Where the candidate window of `size` goes for a line of marked text: just below the line, or
/// just above it when below would cross the bottom of `screen`. It stays inside the screen
/// horizontally. All rects are in screen coordinates, origin at the bottom left.
public func candidateWindowOrigin(line: CGRect, size: CGSize, screen: CGRect) -> CGPoint {
    let x = max(screen.minX, min(line.minX, screen.maxX - size.width))
    let below = line.minY - size.height
    return CGPoint(x: x, y: below >= screen.minY ? below : line.maxY)
}

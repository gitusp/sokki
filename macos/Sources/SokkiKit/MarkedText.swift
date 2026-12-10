import AppKit
import Carbon.HIToolbox

/// The marked text for a client, built from a session's snapshot.
public struct MarkedText {
    public let text: NSAttributedString
    /// The focused bunsetsu in UTF-16 units, or the caret as an empty range when no bunsetsu is
    /// focused.
    public let selection: NSRange
    /// UTF-16 offset of the focused bunsetsu, where the candidate window lines up, or 0.
    public let focusOffset: Int
}

extension SpanStyle {
    /// The `kTSMHilite…` style for `IMKInputController.mark(forStyle:at:)`.
    public var markStyle: Int {
        switch self {
        case .input: kTSMHiliteRawText
        case .converted: kTSMHiliteConvertedText
        case .focused: kTSMHiliteSelectedConvertedText
        }
    }
}

/// Builds the marked text for `snapshot`. `mark` returns the attributes for a style and the
/// range it covers, as `IMKInputController.mark(forStyle:at:)` does.
public func markedText(
    _ snapshot: Snapshot,
    mark: (_ style: Int, _ range: NSRange) -> [NSAttributedString.Key: Any]
) -> MarkedText {
    let text = NSMutableAttributedString()
    var focused: NSRange?
    for span in snapshot.preedit {
        let range = NSRange(location: text.length, length: span.text.utf16.count)
        text.append(NSAttributedString(string: span.text, attributes: mark(span.style.markStyle, range)))
        if span.style == .focused, focused == nil {
            focused = range
        }
    }
    let string = text.string
    let scalars = string.unicodeScalars
    let caret = scalars.index(scalars.startIndex, offsetBy: min(Int(snapshot.cursor), scalars.count))
    let location = string.utf16.distance(from: string.utf16.startIndex, to: caret)
    return MarkedText(
        text: text,
        selection: focused ?? NSRange(location: location, length: 0),
        focusOffset: focused?.location ?? 0
    )
}

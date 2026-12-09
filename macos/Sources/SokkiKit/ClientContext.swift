import Foundation

/// How many UTF-16 units of the client's text to read on each side of the preedit.
public let contextUnits = 30

/// What the client's text is read around: its marked text, or its selection when it has no
/// marked text. Nil when the client reports neither.
public func contextAnchor(marked: NSRange, selected: NSRange) -> NSRange? {
    if isRange(marked), marked.length > 0 {
        return marked
    }
    return isRange(selected) ? selected : nil
}

private func isRange(_ range: NSRange) -> Bool {
    range.location != NSNotFound && range.length != NSNotFound && range.location >= 0 && range.length >= 0
}

/// The ranges to read: up to `contextUnits` UTF-16 units before `anchor` and after it. `length`
/// is the client's text length. It cuts the range after only when the client reports a length
/// that reaches past `anchor`, so `NSNotFound` reads the full `contextUnits`.
public func contextRanges(around anchor: NSRange, length: Int) -> (before: NSRange, after: NSRange) {
    let start = max(0, anchor.location - contextUnits)
    let end = NSMaxRange(anchor)
    let after = length >= end ? min(contextUnits, length - end) : contextUnits
    return (
        NSRange(location: start, length: anchor.location - start),
        NSRange(location: end, length: after)
    )
}

/// Which side of the preedit a piece of the client's text comes from.
public enum ContextSide {
    case before
    case after
}

/// The client's text as the session should see it, from what the client returned for a range
/// of `length` units on `side`. A client can return more than it was asked for. This keeps the
/// `length` units nearest the preedit, then drops a lone surrogate left at the far edge.
public func contextText(_ read: NSAttributedString, length: Int, side: ContextSide) -> String {
    var units: ArraySlice<UInt16>
    switch side {
    case .before:
        units = utf16Units(read).suffix(length)
        if let first = units.first, UTF16.isTrailSurrogate(first) {
            units = units.dropFirst()
        }
    case .after:
        units = utf16Units(read).prefix(length)
        if let last = units.last, UTF16.isLeadSurrogate(last) {
            units = units.dropLast()
        }
    }
    return String(decoding: units, as: UTF16.self)
}

/// The UTF-16 units as the client sent them. `read.string` would bridge to a Swift `String`,
/// which turns a lone surrogate into U+FFFD, so this reads them through Core Foundation.
private func utf16Units(_ read: NSAttributedString) -> [UInt16] {
    let string = CFAttributedStringGetString(read as CFAttributedString)
    let length = CFStringGetLength(string)
    var units = [UniChar](repeating: 0, count: length)
    CFStringGetCharacters(string, CFRange(location: 0, length: length), &units)
    return units
}

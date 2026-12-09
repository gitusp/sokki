import AppKit
import InputMethodKit
import os
import SokkiKit

/// Logs what each client gives of its text: ranges and lengths, never the text.
private let contextLog = Logger(subsystem: "io.github.gitusp.inputmethod.sokki", category: "context")

/// The current client's text around the marked text, which a session reads when a conversion
/// starts. It holds the controller weakly, because the controller owns the session.
///
/// The session calls `read` inside `handleKey`, with its lock held. So `read` only asks the
/// client, and never calls the session. That call comes on the main thread, where InputMethodKit
/// calls the controller, which is why this class can be `@unchecked Sendable`.
final class ClientText: SurroundingText, @unchecked Sendable {
    private weak var controller: IMKInputController?

    init(_ controller: IMKInputController) {
        self.controller = controller
    }

    func read() -> Surroundings? {
        guard let client = controller?.client() else {
            contextLog.info("no client")
            return nil
        }
        return surroundings(of: client)
    }
}

private func surroundings(of client: IMKTextInput & NSObjectProtocol) -> Surroundings? {
    let id = client.bundleIdentifier() ?? "?"
    let marked = client.markedRange()
    let selected = client.selectedRange()
    var summary = "marked \(label(marked)), selected \(label(selected))"
    defer { contextLog.info("\(id, privacy: .public): \(summary, privacy: .public)") }
    guard let anchor = contextAnchor(marked: marked, selected: selected) else {
        summary += ", so no context"
        return nil
    }
    let length = client.length()
    let ranges = contextRanges(around: anchor, length: length)
    let before = substring(of: client, ranges.before, side: .before)
    let after = substring(of: client, ranges.after, side: .after)
    summary += ", length \(length == NSNotFound ? "unknown" : String(length))"
    summary += ", before \(label(ranges.before)) read \(before.map { "\($0.utf16.count) units" } ?? "nil")"
    summary += ", after \(label(ranges.after)) read \(after.map { "\($0.utf16.count) units" } ?? "nil")"
    if before == nil, after == nil {
        return nil
    }
    return Surroundings(before: before ?? "", after: after ?? "")
}

/// The client's text in `range`, or nil when the client gives none. An empty range is empty
/// text without asking the client.
private func substring(of client: IMKTextInput, _ range: NSRange, side: ContextSide) -> String? {
    if range.length == 0 {
        return ""
    }
    guard let read = client.attributedSubstring(from: range) else { return nil }
    return contextText(read, length: range.length, side: side)
}

private func label(_ range: NSRange) -> String {
    range.location == NSNotFound ? "none" : "\(range.location)+\(range.length)"
}

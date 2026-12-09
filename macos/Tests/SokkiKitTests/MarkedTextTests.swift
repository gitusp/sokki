import AppKit
import Carbon.HIToolbox
import SokkiKit
import XCTest

private let styleKey = NSAttributedString.Key("style")

private func marked(_ spans: [(String, SpanStyle)], cursor: UInt32) -> MarkedText {
    let snapshot = Snapshot(
        mode: .hiragana,
        preedit: spans.map { PreeditSpan(text: $0.0, style: $0.1) },
        cursor: cursor,
        candidates: nil
    )
    return markedText(snapshot) { style, _ in [styleKey: style] }
}

private func style(_ text: MarkedText, at utf16Offset: Int) -> Int? {
    text.text.attribute(styleKey, at: utf16Offset, effectiveRange: nil) as? Int
}

final class MarkedTextTests: XCTestCase {
    func testEachSpanGetsTheIMKStyleForItsRole() {
        let text = marked([("▼", .input), ("私の", .converted), ("名前", .focused), ("t", .input)], cursor: 6)
        XCTAssertEqual(text.text.string, "▼私の名前t")
        XCTAssertEqual(style(text, at: 0), kTSMHiliteRawText)
        XCTAssertEqual(style(text, at: 1), kTSMHiliteConvertedText)
        XCTAssertEqual(style(text, at: 2), kTSMHiliteConvertedText)
        XCTAssertEqual(style(text, at: 3), kTSMHiliteSelectedConvertedText)
        XCTAssertEqual(style(text, at: 4), kTSMHiliteSelectedConvertedText)
        XCTAssertEqual(style(text, at: 5), kTSMHiliteRawText)
        XCTAssertEqual(text.focusOffset, 3)
    }

    func testTheCaretCountsUTF16UnitsNotScalars() {
        // 𠮷 is one scalar and two UTF-16 units.
        let spans: [(String, SpanStyle)] = [("▼", .input), ("𠮷野", .focused), ("家", .converted)]
        XCTAssertEqual(marked(spans, cursor: 4).selection, NSRange(location: 5, length: 0))
        XCTAssertEqual(marked(spans, cursor: 2).selection, NSRange(location: 3, length: 0))
        XCTAssertEqual(marked(spans, cursor: 2).focusOffset, 1)
        XCTAssertEqual(style(marked(spans, cursor: 4), at: 4), kTSMHiliteConvertedText)
    }

    func testWithoutAFocusedSpanTheCandidateWindowLinesUpWithTheStart() {
        let text = marked([("▽", .input), ("かk", .input)], cursor: 3)
        XCTAssertEqual(text.focusOffset, 0)
        XCTAssertEqual(text.selection, NSRange(location: 3, length: 0))
    }
}

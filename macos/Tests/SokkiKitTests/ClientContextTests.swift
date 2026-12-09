import Foundation
import SokkiKit
import XCTest

private let none = NSRange(location: NSNotFound, length: NSNotFound)

final class ClientContextTests: XCTestCase {
    func testTheMarkedTextAnchorsTheContext() {
        let marked = NSRange(location: 5, length: 3)
        let selected = NSRange(location: 8, length: 0)
        XCTAssertEqual(contextAnchor(marked: marked, selected: selected), marked)
    }

    func testWithoutMarkedTextTheSelectionAnchorsTheContext() {
        let selected = NSRange(location: 8, length: 0)
        XCTAssertEqual(contextAnchor(marked: none, selected: selected), selected)
        XCTAssertEqual(contextAnchor(marked: NSRange(location: 8, length: 0), selected: selected), selected)
    }

    func testAClientWithoutRangesGivesNoContext() {
        XCTAssertNil(contextAnchor(marked: none, selected: none))
        XCTAssertNil(contextAnchor(marked: none, selected: NSRange(location: NSNotFound, length: 0)))
    }

    func testTheRangesReachThirtyUnitsEachWay() {
        let ranges = contextRanges(around: NSRange(location: 100, length: 4), length: 1000)
        XCTAssertEqual(ranges.before, NSRange(location: 70, length: 30))
        XCTAssertEqual(ranges.after, NSRange(location: 104, length: 30))
    }

    func testTheRangesStopAtTheEdgesOfTheText() {
        let ranges = contextRanges(around: NSRange(location: 5, length: 2), length: 10)
        XCTAssertEqual(ranges.before, NSRange(location: 0, length: 5))
        XCTAssertEqual(ranges.after, NSRange(location: 7, length: 3))
        let atEnd = contextRanges(around: NSRange(location: 10, length: 0), length: 10)
        XCTAssertEqual(atEnd.after, NSRange(location: 10, length: 0))
    }

    func testAnUnknownOrShortLengthReadsTheFullRangeAfter() {
        let anchor = NSRange(location: 5, length: 2)
        XCTAssertEqual(contextRanges(around: anchor, length: NSNotFound).after.length, 30)
        XCTAssertEqual(contextRanges(around: anchor, length: 3).after.length, 30)
    }

    func testOnlyTheUnitsNearestThePreeditAreKept() {
        XCTAssertEqual(contextText(attributed("あいうえお"), length: 2, side: .before), "えお")
        XCTAssertEqual(contextText(attributed("あいうえお"), length: 2, side: .after), "あい")
    }

    func testASurrogatePairCutInHalfLosesItsHalf() {
        XCTAssertEqual(contextText(attributed("😀あい"), length: 3, side: .before), "あい")
        XCTAssertEqual(contextText(attributed("あい😀"), length: 3, side: .after), "あい")
        XCTAssertEqual(contextText(attributed("😀あ😀"), length: 6, side: .before), "😀あ😀")
        XCTAssertEqual(contextText(attributed(""), length: 30, side: .after), "")
    }

    /// A client hands over an NSString, which can begin or end with half a surrogate pair.
    func testALoneSurrogateFromTheClientIsDropped() {
        XCTAssertEqual(contextText(attributed([0xDE00, 0x3042]), length: 2, side: .before), "あ")
        XCTAssertEqual(contextText(attributed([0x3042, 0xD83D]), length: 2, side: .after), "あ")
    }
}

private func attributed(_ text: String) -> NSAttributedString {
    attributed(Array(text.utf16))
}

/// Text from UTF-16 units, made without a Swift `String`, so a lone surrogate stays.
private func attributed(_ units: [UniChar]) -> NSAttributedString {
    let string = CFStringCreateWithCharacters(nil, units, units.count)
    return CFAttributedStringCreate(nil, string, nil) as NSAttributedString
}

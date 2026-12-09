import CoreGraphics
import SokkiKit
import XCTest

final class CandidateWindowOriginTests: XCTestCase {
    let screen = CGRect(x: 0, y: 0, width: 1000, height: 800)
    let size = CGSize(width: 200, height: 150)

    func testTheWindowHangsBelowTheLine() {
        let line = CGRect(x: 100, y: 400, width: 2, height: 20)
        XCTAssertEqual(candidateWindowOrigin(line: line, size: size, screen: screen), CGPoint(x: 100, y: 250))
    }

    func testNearTheBottomTheWindowSitsAboveTheLine() {
        let line = CGRect(x: 100, y: 100, width: 2, height: 20)
        XCTAssertEqual(candidateWindowOrigin(line: line, size: size, screen: screen), CGPoint(x: 100, y: 120))
    }

    func testTheWindowStaysOnScreenAtTheRightEdge() {
        let line = CGRect(x: 950, y: 400, width: 2, height: 20)
        XCTAssertEqual(candidateWindowOrigin(line: line, size: size, screen: screen), CGPoint(x: 800, y: 250))
    }
}

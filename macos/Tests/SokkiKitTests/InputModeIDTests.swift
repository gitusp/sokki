import Foundation
import SokkiKit
import XCTest

private let package = URL(fileURLWithPath: #filePath)
    .deletingLastPathComponent().deletingLastPathComponent().deletingLastPathComponent()

final class InputModeIDTests: XCTestCase {
    func testEveryModeHasAnInputSourceInInfoPlist() throws {
        let info = try XCTUnwrap(NSDictionary(contentsOf: package.appendingPathComponent("Info.plist")))
        let modes = try XCTUnwrap(info["ComponentInputModeDict"] as? [String: Any])
        let list = try XCTUnwrap(modes["tsInputModeListKey"] as? [String: [String: Any]])
        let visible = try XCTUnwrap(modes["tsVisibleInputModeOrderedArrayKey"] as? [String])

        XCTAssertEqual(visible, InputMode.all.map(\.modeID))
        XCTAssertEqual(Set(list.keys), Set(visible))
        for (id, mode) in list {
            XCTAssertEqual(mode["TISInputSourceID"] as? String, id)
        }
    }

    func testEveryModeHasANameInEachLanguage() throws {
        for language in ["ja", "en"] {
            let file = package.appendingPathComponent("Resources/\(language).lproj/InfoPlist.strings")
            let names = try XCTUnwrap(NSDictionary(contentsOf: file) as? [String: String], file.path)
            for mode in InputMode.all {
                XCTAssertNotNil(names[mode.modeID], "\(language) has no name for \(mode.modeID)")
            }
        }
    }

    func testModeIDsRoundTrip() {
        XCTAssertEqual(Set(InputMode.all.map(\.modeID)).count, 5)
        for mode in InputMode.all {
            XCTAssertEqual(InputMode(modeID: mode.modeID), mode)
        }
        XCTAssertNil(InputMode(modeID: "com.apple.inputmethod.Roman"))
    }
}

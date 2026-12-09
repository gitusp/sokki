import AppKit
import Carbon.HIToolbox
import SokkiKit
import XCTest

func keyDown(
    _ keyCode: Int,
    _ characters: String,
    ignoringModifiers: String? = nil,
    _ flags: NSEvent.ModifierFlags = []
) -> NSEvent {
    NSEvent.keyEvent(
        with: .keyDown, location: .zero, modifierFlags: flags, timestamp: 0, windowNumber: 0,
        context: nil, characters: characters,
        charactersIgnoringModifiers: ignoringModifiers ?? characters, isARepeat: false,
        keyCode: UInt16(keyCode)
    )!
}

func key(_ key: Key, shift: Bool = false, ctrl: Bool = false) -> KeyInput {
    .key(KeyEvent(key: key, mods: Modifiers(shift: shift, ctrl: ctrl, alt: false, cmd: false)))
}

final class KeyMappingTests: XCTestCase {
    func testShiftLetterIsTheUppercaseCharacter() {
        let event = keyDown(kVK_ANSI_K, "K", [.shift])
        XCTAssertEqual(keyInput(for: event), key(.char(text: "K"), shift: true))
    }

    func testControlChordUsesTheCharacterIgnoringModifiers() {
        let event = keyDown(kVK_ANSI_G, "\u{07}", ignoringModifiers: "g", [.control])
        XCTAssertEqual(keyInput(for: event), key(.char(text: "g"), ctrl: true))
    }

    func testShiftLeftIsLeftWithShift() {
        let event = keyDown(kVK_LeftArrow, "\u{F702}", [.shift, .function, .numericPad])
        XCTAssertEqual(keyInput(for: event), key(.left, shift: true))
    }

    func testF7IsAFunctionKey() {
        let event = keyDown(kVK_F7, "\u{F70A}", [.function])
        XCTAssertEqual(keyInput(for: event), key(.f(number: 7)))
    }

    func testJISEisuAndKanaSwitchModes() {
        XCTAssertEqual(keyInput(for: keyDown(kVK_JIS_Eisu, "")), .mode(.ascii))
        XCTAssertEqual(keyInput(for: keyDown(kVK_JIS_Kana, "")), .mode(.hiragana))
    }

    func testReturnAndKeypadEnterAreBothEnter() {
        XCTAssertEqual(keyInput(for: keyDown(kVK_Return, "\r")), key(.enter))
        XCTAssertEqual(keyInput(for: keyDown(kVK_ANSI_KeypadEnter, "\u{03}", [.numericPad])), key(.enter))
    }

    func testShiftSpaceIsSpaceWithShift() {
        XCTAssertEqual(keyInput(for: keyDown(kVK_Space, " ", [.shift])), key(.space, shift: true))
    }

    func testKeysWithoutANamePassThrough() {
        XCTAssertNil(keyInput(for: keyDown(kVK_Help, "\u{05}")))
        XCTAssertNil(keyInput(for: keyDown(kVK_ANSI_E, "")))
    }
}

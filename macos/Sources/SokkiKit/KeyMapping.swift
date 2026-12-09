import AppKit
import Carbon.HIToolbox

/// What a key press means to sokki.
public enum KeyInput: Equatable {
    /// A key for `SokkiSession.handleKey`.
    case key(KeyEvent)
    /// The JIS eisu and kana keys switch modes directly and never reach the application.
    case mode(InputMode)
}

private let modeKeys: [Int: InputMode] = [
    kVK_JIS_Eisu: .ascii,
    kVK_JIS_Kana: .hiragana,
]

/// Keys named by their position, because their characters are control codes or private-use
/// function key characters. Return and keypad Enter are both Enter.
private let namedKeys: [Int: Key] = [
    kVK_Return: .enter,
    kVK_ANSI_KeypadEnter: .enter,
    kVK_Space: .space,
    kVK_Delete: .backspace,
    kVK_ForwardDelete: .delete,
    kVK_Escape: .escape,
    kVK_Tab: .tab,
    kVK_LeftArrow: .left,
    kVK_RightArrow: .right,
    kVK_UpArrow: .up,
    kVK_DownArrow: .down,
    kVK_Home: .home,
    kVK_End: .end,
    kVK_PageUp: .pageUp,
    kVK_PageDown: .pageDown,
    kVK_F1: .f(number: 1),
    kVK_F2: .f(number: 2),
    kVK_F3: .f(number: 3),
    kVK_F4: .f(number: 4),
    kVK_F5: .f(number: 5),
    kVK_F6: .f(number: 6),
    kVK_F7: .f(number: 7),
    kVK_F8: .f(number: 8),
    kVK_F9: .f(number: 9),
    kVK_F10: .f(number: 10),
    kVK_F11: .f(number: 11),
    kVK_F12: .f(number: 12),
]

/// Maps a key-down event to sokki's terms, or returns nil when sokki has no name for the key and
/// the application should get it.
///
/// Characters come from the keyboard layout, so Shift+k is `K`. With Control, Option, or Command
/// held they come from `charactersIgnoringModifiers`, so Control+g is `g` with `ctrl` set.
public func keyInput(for event: NSEvent) -> KeyInput? {
    let code = Int(event.keyCode)
    if let mode = modeKeys[code] {
        return .mode(mode)
    }
    let flags = event.modifierFlags
    let mods = Modifiers(
        shift: flags.contains(.shift),
        ctrl: flags.contains(.control),
        alt: flags.contains(.option),
        cmd: flags.contains(.command)
    )
    if let key = namedKeys[code] {
        return .key(KeyEvent(key: key, mods: mods))
    }
    let chord = mods.ctrl || mods.alt || mods.cmd
    guard let text = chord ? event.charactersIgnoringModifiers : event.characters,
          let scalar = text.unicodeScalars.first,
          text.unicodeScalars.count == 1,
          scalar.properties.generalCategory != .control,
          scalar.properties.generalCategory != .privateUse
    else { return nil }
    return .key(KeyEvent(key: .char(text: text), mods: mods))
}

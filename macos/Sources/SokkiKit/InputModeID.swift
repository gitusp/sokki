extension InputMode {
    /// Every mode, in the order of the input source menu.
    public static let all: [InputMode] = [.hiragana, .katakana, .hankakuKatakana, .ascii, .zenkakuAscii]

    /// The input source id of this mode, a key of `tsInputModeListKey` in Info.plist.
    public var modeID: String {
        let name = switch self {
        case .hiragana: "Hiragana"
        case .katakana: "Katakana"
        case .hankakuKatakana: "HankakuKatakana"
        case .ascii: "Ascii"
        case .zenkakuAscii: "ZenkakuAscii"
        }
        return "io.github.gitusp.inputmethod.sokki." + name
    }

    public init?(modeID: String) {
        guard let mode = InputMode.all.first(where: { $0.modeID == modeID }) else { return nil }
        self = mode
    }
}

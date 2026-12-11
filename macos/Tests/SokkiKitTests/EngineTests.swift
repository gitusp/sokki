import Carbon.HIToolbox
import Foundation
import SokkiKit
import XCTest

/// Config and data directories in a fresh temp dir, so tests never read or write the user's
/// config or learning history.
private func scratchDirs() throws -> (config: URL, data: URL, cache: URL) {
    let root = FileManager.default.temporaryDirectory.appendingPathComponent("sokki-\(UUID().uuidString)")
    let dirs = (
        config: root.appendingPathComponent("config"),
        data: root.appendingPathComponent("data"),
        cache: root.appendingPathComponent("cache")
    )
    for dir in [dirs.config, dirs.data] {
        try FileManager.default.createDirectory(at: dir, withIntermediateDirectories: true)
    }
    return dirs
}

/// `$XDG_DATA_HOME/sokki/system.dict`, or `~/.local/share/sokki/system.dict`.
private func realDictionary() -> URL {
    let env = ProcessInfo.processInfo.environment
    let base = env["XDG_DATA_HOME"].flatMap { $0.hasPrefix("/") ? URL(fileURLWithPath: $0) : nil }
        ?? FileManager.default.homeDirectoryForCurrentUser.appendingPathComponent(".local/share")
    return base.appendingPathComponent("sokki/system.dict")
}

final class EngineTests: XCTestCase {
    func testAMissingDictionaryIsADictionaryError() throws {
        let dirs = try scratchDirs()
        XCTAssertThrowsError(
            try SokkiEngine.withDirs(configDir: dirs.config.path, dataDir: dirs.data.path, cacheDir: dirs.cache.path)
        ) { error in
            guard case EngineError.Dictionary = error else {
                return XCTFail("expected EngineError.Dictionary, got \(error)")
            }
        }
    }

    /// Types Shift+k, a, Shift+k, u, Return as key events through KeyMapping and the FFI.
    func testKaKuThenReturnCommitsTheVerb() throws {
        let session = SokkiSession(engine: try realEngine())
        let events = [
            keyDown(kVK_ANSI_K, "K", [.shift]),
            keyDown(kVK_ANSI_A, "a"),
            keyDown(kVK_ANSI_K, "K", [.shift]),
            keyDown(kVK_ANSI_U, "u"),
            keyDown(kVK_Return, "\r"),
        ]
        var committed = ""
        for event in events {
            let response = press(session, event)
            XCTAssertTrue(response.handled)
            committed += response.commit
        }
        XCTAssertEqual(committed, "書く")
        XCTAssertEqual(session.view().preedit, [])
    }

    func testTheCommittedTextReachesTheNextConversionUntilReset() throws {
        let session = SokkiSession(engine: try realEngine())
        func convertKatei() -> String {
            let events = [
                keyDown(kVK_ANSI_K, "K", [.shift]),
                keyDown(kVK_ANSI_A, "a"),
                keyDown(kVK_ANSI_T, "t"),
                keyDown(kVK_ANSI_E, "e"),
                keyDown(kVK_ANSI_I, "i"),
                keyDown(kVK_Space, " "),
            ]
            for event in events {
                _ = press(session, event)
            }
            let top = session.view().preedit[1].text
            for _ in 0..<2 {
                _ = press(session, keyDown(kVK_Escape, "\u{1b}"))
            }
            return top
        }
        let kono = [
            keyDown(kVK_ANSI_K, "K", [.shift]),
            keyDown(kVK_ANSI_O, "o"),
            keyDown(kVK_ANSI_N, "n"),
            keyDown(kVK_ANSI_O, "o"),
            keyDown(kVK_Return, "\r"),
        ]
        for event in kono {
            _ = press(session, event)
        }
        XCTAssertEqual(convertKatei(), "過程")
        session.resetContext()
        XCTAssertEqual(convertKatei(), "家庭")
    }
}

/// An engine on the dictionary `sokki dict build` wrote. Skips when there is none, or when it
/// is of another format.
private func realEngine() throws -> SokkiEngine {
    let dictionary = realDictionary()
    try XCTSkipUnless(FileManager.default.fileExists(atPath: dictionary.path), "no \(dictionary.path); run `sokki dict build`")
    let dirs = try scratchDirs()
    try FileManager.default.createSymbolicLink(
        at: dirs.data.appendingPathComponent("system.dict"), withDestinationURL: dictionary)
    do {
        return try SokkiEngine.withDirs(configDir: dirs.config.path, dataDir: dirs.data.path, cacheDir: dirs.cache.path)
    } catch EngineError.Dictionary(message: let message) {
        throw XCTSkip(message)
    }
}

private func press(_ session: SokkiSession, _ event: NSEvent) -> Response {
    guard case .key(let key) = keyInput(for: event) else {
        XCTFail("\(event) did not map to a key")
        return Response(handled: false, commit: "")
    }
    return session.handleKey(event: key)
}

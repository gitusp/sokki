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
        let dictionary = realDictionary()
        try XCTSkipUnless(FileManager.default.fileExists(atPath: dictionary.path), "no \(dictionary.path); run `sokki dict build`")
        let dirs = try scratchDirs()
        try FileManager.default.createSymbolicLink(
            at: dirs.data.appendingPathComponent("system.dict"), withDestinationURL: dictionary)
        let engine = try SokkiEngine.withDirs(configDir: dirs.config.path, dataDir: dirs.data.path, cacheDir: dirs.cache.path)
        let session = SokkiSession(engine: engine)

        let events = [
            keyDown(kVK_ANSI_K, "K", [.shift]),
            keyDown(kVK_ANSI_A, "a"),
            keyDown(kVK_ANSI_K, "K", [.shift]),
            keyDown(kVK_ANSI_U, "u"),
            keyDown(kVK_Return, "\r"),
        ]
        var committed = ""
        for event in events {
            guard case .key(let key) = keyInput(for: event) else {
                return XCTFail("\(event) did not map to a key")
            }
            let response = session.handleKey(event: key)
            XCTAssertTrue(response.handled)
            committed += response.commit
        }
        XCTAssertEqual(committed, "書く")
        XCTAssertEqual(session.view().preedit, [])
    }
}

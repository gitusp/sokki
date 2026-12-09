// Registers an input method bundle with Text Input Sources, or checks that it is registered.
// It never enables, selects, or disables an input source.
//
//   swift scripts/macos-tis.swift register <app>
//   swift scripts/macos-tis.swift check <app>
//
// `check` reads the bundle id and the mode ids from the app's Info.plist, lists the input sources
// TIS knows for that bundle id, and exits non-zero when any mode id is missing.

import Carbon
import Foundation

func fail(_ message: String) -> Never {
    FileHandle.standardError.write(Data("macos-tis: \(message)\n".utf8))
    exit(1)
}

func property(_ source: TISInputSource, _ key: CFString) -> AnyObject? {
    guard let raw = TISGetInputSourceProperty(source, key) else { return nil }
    return Unmanaged<AnyObject>.fromOpaque(raw).takeUnretainedValue()
}

let args = Array(CommandLine.arguments.dropFirst())
guard args.count == 2, ["register", "check"].contains(args[0]) else {
    fail("usage: macos-tis.swift register|check <app>")
}
let app = URL(fileURLWithPath: args[1])
guard let info = NSDictionary(contentsOf: app.appendingPathComponent("Contents/Info.plist")),
      let bundleID = info["CFBundleIdentifier"] as? String,
      let modeDict = info["ComponentInputModeDict"] as? [String: Any],
      let modes = modeDict["tsInputModeListKey"] as? [String: [String: Any]]
else { fail("\(app.path) has no input method Info.plist") }

if args[0] == "register" {
    let status = TISRegisterInputSource(app as CFURL)
    guard status == noErr else { fail("TISRegisterInputSource returned \(status)") }
    print("registered \(app.path)")
    exit(0)
}

let filter = [kTISPropertyBundleID as String: bundleID] as CFDictionary
let sources = TISCreateInputSourceList(filter, true)?.takeRetainedValue() as? [TISInputSource] ?? []
var found: Set<String> = []
for source in sources {
    let id = property(source, kTISPropertyInputSourceID) as? String ?? "?"
    let enabled = property(source, kTISPropertyInputSourceIsEnabled) as? Bool ?? false
    let selectable = property(source, kTISPropertyInputSourceIsSelectCapable) as? Bool ?? false
    let name = property(source, kTISPropertyLocalizedName) as? String ?? "?"
    print("\(id)\t\(name)\tenabled=\(enabled)\tselectable=\(selectable)")
    found.insert(id)
}
let expected = modes.map { $0.value["TISInputSourceID"] as? String ?? $0.key }.sorted()
let missing = expected.filter { !found.contains($0) }
guard missing.isEmpty else { fail("not registered: \(missing.joined(separator: ", "))") }
print("all \(expected.count) mode ids of \(bundleID) are registered")

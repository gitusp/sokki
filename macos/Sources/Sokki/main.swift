import AppKit
import InputMethodKit

guard let connection = Bundle.main.infoDictionary?["InputMethodConnectionName"] as? String,
      let server = IMKServer(name: connection, bundleIdentifier: Bundle.main.bundleIdentifier)
else {
    log.fault("cannot start the input method server; is this running from Sokki.app?")
    exit(1)
}

// The install script and logout stop the process with SIGTERM. Save the learning history and
// the user dictionary first.
signal(SIGTERM, SIG_IGN)
let terminate = DispatchSource.makeSignalSource(signal: SIGTERM, queue: .main)
terminate.setEventHandler {
    save()
    exit(0)
}
terminate.resume()

withExtendedLifetime(server) {
    NSApplication.shared.run()
}

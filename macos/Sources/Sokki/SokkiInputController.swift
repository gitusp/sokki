import AppKit
import Carbon
import InputMethodKit
import os
import SokkiKit

let log = Logger(subsystem: "io.github.gitusp.inputmethod.sokki", category: "ime")

/// The dictionary and learning history, loaded once per process. When it fails to load, every
/// key passes through to the application.
let engine: SokkiEngine? = {
    do {
        return try SokkiEngine()
    } catch {
        log.error("sokki cannot load its engine, so keys pass through: \(String(describing: error), privacy: .public)")
        return nil
    }
}()

func saveHistory() {
    do {
        try engine?.saveHistory()
    } catch {
        log.error("\(String(describing: error), privacy: .public)")
    }
}

private let noReplacement = NSRange(location: NSNotFound, length: 0)

/// One controller per client text field, each with its own session.
@objc(SokkiInputController)
final class SokkiInputController: IMKInputController {
    private let session = engine.map { SokkiSession(engine: $0) }
    /// Whether this controller left marked text in the client.
    private var hasMarkedText = false
    /// The mode the input source menu shows, as far as this controller knows.
    private var shownMode: InputMode?

    override func recognizedEvents(_ sender: Any!) -> Int {
        Int(NSEvent.EventTypeMask.keyDown.rawValue)
    }

    override func handle(_ event: NSEvent!, client sender: Any!) -> Bool {
        guard let session, let event, let client = sender as? IMKTextInput,
              let input = keyInput(for: event)
        else { return false }
        switch input {
        case .key(let key):
            let response = session.handleKey(event: key)
            update(client, session, response)
            return response.handled
        case .mode(let mode):
            update(client, session, session.setMode(mode: mode))
            return true
        }
    }

    /// The user picked a mode from the input source menu, or the system echoes a `selectMode`.
    /// Picking the current mode keeps the composition.
    override func setValue(_ value: Any!, forTag tag: Int, client sender: Any!) {
        guard tag == kTextServiceInputModePropertyTag, let session,
              let client = sender as? IMKTextInput,
              let id = value as? String, let mode = InputMode(modeID: id)
        else { return }
        shownMode = mode
        if mode != session.mode() {
            update(client, session, session.setMode(mode: mode))
        }
    }

    override func activateServer(_ sender: Any!) {
        super.activateServer(sender)
        guard let session else { return }
        session.resetContext()
        if let mode = selectedMode(), mode != session.mode() {
            _ = session.setMode(mode: mode)
        }
        shownMode = session.mode()
    }

    override func deactivateServer(_ sender: Any!) {
        commitComposition(sender)
        CandidatePanel.shared.hide()
        saveHistory()
        super.deactivateServer(sender)
    }

    override func commitComposition(_ sender: Any!) {
        guard let session, let client = sender as? IMKTextInput else { return }
        update(client, session, session.flush())
    }

    /// Inserts the commit, redraws the marked text and the candidate window, and tells the
    /// client when the session changed mode.
    private func update(_ client: IMKTextInput, _ session: SokkiSession, _ response: Response) {
        if !response.commit.isEmpty {
            client.insertText(response.commit, replacementRange: noReplacement)
            hasMarkedText = false
        }
        let snapshot = session.view()
        if snapshot.preedit.isEmpty {
            if hasMarkedText {
                client.setMarkedText("", selectionRange: NSRange(location: 0, length: 0), replacementRange: noReplacement)
                hasMarkedText = false
            }
            CandidatePanel.shared.hide()
        } else {
            let marked = markedText(snapshot) { style, range in
                var attributes: [NSAttributedString.Key: Any] = [:]
                for (key, value) in mark(forStyle: style, at: range) ?? [:] {
                    if let name = key.base as? String {
                        attributes[NSAttributedString.Key(name)] = value
                    }
                }
                return attributes
            }
            client.setMarkedText(marked.text, selectionRange: marked.selection, replacementRange: noReplacement)
            hasMarkedText = true
            if let list = snapshot.candidates {
                var line = NSRect.zero
                _ = client.attributes(forCharacterIndex: marked.focusOffset, lineHeightRectangle: &line)
                CandidatePanel.shared.show(list, below: line, clientLevel: client.windowLevel())
            } else {
                CandidatePanel.shared.hide()
            }
        }
        if snapshot.mode != shownMode {
            shownMode = snapshot.mode
            client.selectMode(snapshot.mode.modeID)
        }
    }
}

/// The sokki mode of the selected input source, so a new controller starts in the mode the menu
/// shows.
private func selectedMode() -> InputMode? {
    let source = TISCopyCurrentKeyboardInputSource().takeRetainedValue()
    guard let raw = TISGetInputSourceProperty(source, kTISPropertyInputSourceID) else { return nil }
    return InputMode(modeID: Unmanaged<CFString>.fromOpaque(raw).takeUnretainedValue() as String)
}

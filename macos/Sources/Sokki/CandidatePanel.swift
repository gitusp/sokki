import AppKit
import SokkiKit

/// The text of the label in front of candidate `row` of `list`.
func label(for row: Int, of list: CandidateList) -> String {
    list.labels[row]
}

/// The candidate window: one page of candidates with labels, the selected one highlighted, and
/// the page number. One per process, since only one client has focus at a time.
final class CandidatePanel {
    static let shared = CandidatePanel()

    private let panel = NSPanel(
        contentRect: .zero,
        styleMask: [.borderless, .nonactivatingPanel],
        backing: .buffered,
        defer: true
    )
    private let rows = NSStackView()
    private let page = NSTextField(labelWithString: "")
    private let content: NSStackView

    private init() {
        rows.orientation = .vertical
        rows.spacing = 0
        page.font = .monospacedDigitSystemFont(ofSize: NSFont.smallSystemFontSize, weight: .regular)
        page.textColor = .secondaryLabelColor
        content = NSStackView(views: [rows, page])
        content.orientation = .vertical
        content.alignment = .trailing
        content.spacing = 2
        content.edgeInsets = NSEdgeInsets(top: 4, left: 4, bottom: 4, right: 8)
        content.translatesAutoresizingMaskIntoConstraints = false

        let background = NSVisualEffectView()
        background.material = .menu
        background.state = .active
        background.wantsLayer = true
        background.layer?.cornerRadius = 6
        background.layer?.masksToBounds = true
        background.addSubview(content)
        NSLayoutConstraint.activate([
            content.leadingAnchor.constraint(equalTo: background.leadingAnchor),
            content.trailingAnchor.constraint(equalTo: background.trailingAnchor),
            content.topAnchor.constraint(equalTo: background.topAnchor),
            content.bottomAnchor.constraint(equalTo: background.bottomAnchor),
            rows.leadingAnchor.constraint(equalTo: content.leadingAnchor, constant: 4),
        ])

        panel.contentView = background
        panel.isOpaque = false
        panel.backgroundColor = .clear
        panel.hasShadow = true
        panel.hidesOnDeactivate = false
        panel.collectionBehavior = [.canJoinAllSpaces, .fullScreenAuxiliary]
    }

    /// Shows `list` below `line`, the screen rect of the line holding the marked text, above the
    /// client's windows at `clientLevel`.
    func show(_ list: CandidateList, below line: NSRect, clientLevel: CGWindowLevel) {
        panel.level = NSWindow.Level(max(Int(clientLevel) + 1, NSWindow.Level.popUpMenu.rawValue))
        let views = list.items.enumerated().map { row, item in
            CandidateRow(label: label(for: row, of: list), text: item, selected: row == Int(list.selected))
        }
        rows.setViews(views, in: .top)
        for view in views {
            view.widthAnchor.constraint(equalTo: rows.widthAnchor).isActive = true
        }
        page.stringValue = "\(list.page + 1)/\(list.pages)"
        content.layoutSubtreeIfNeeded()
        let size = content.fittingSize
        let screen = NSScreen.screens.first { $0.frame.contains(line.origin) } ?? NSScreen.main
        let origin = candidateWindowOrigin(line: line, size: size, screen: screen?.visibleFrame ?? .infinite)
        panel.setFrame(NSRect(origin: origin, size: size), display: true)
        panel.orderFrontRegardless()
    }

    func hide() {
        panel.orderOut(nil)
    }
}

private final class CandidateRow: NSView {
    private let selected: Bool

    init(label: String, text: String, selected: Bool) {
        self.selected = selected
        super.init(frame: .zero)
        let foreground: NSColor = selected ? .alternateSelectedControlTextColor : .labelColor
        let labelField = NSTextField(labelWithString: label)
        labelField.font = .monospacedDigitSystemFont(ofSize: NSFont.systemFontSize, weight: .regular)
        labelField.textColor = selected ? foreground : .secondaryLabelColor
        let textField = NSTextField(labelWithString: text)
        textField.font = .systemFont(ofSize: 15)
        textField.textColor = foreground
        let stack = NSStackView(views: [labelField, textField])
        stack.spacing = 8
        stack.edgeInsets = NSEdgeInsets(top: 2, left: 6, bottom: 2, right: 6)
        stack.translatesAutoresizingMaskIntoConstraints = false
        addSubview(stack)
        NSLayoutConstraint.activate([
            stack.leadingAnchor.constraint(equalTo: leadingAnchor),
            stack.trailingAnchor.constraint(lessThanOrEqualTo: trailingAnchor),
            stack.topAnchor.constraint(equalTo: topAnchor),
            stack.bottomAnchor.constraint(equalTo: bottomAnchor),
        ])
    }

    required init?(coder: NSCoder) {
        fatalError("not used from nibs")
    }

    override func draw(_ dirtyRect: NSRect) {
        guard selected else { return }
        NSColor.selectedContentBackgroundColor.setFill()
        NSBezierPath(roundedRect: bounds, xRadius: 4, yRadius: 4).fill()
    }
}

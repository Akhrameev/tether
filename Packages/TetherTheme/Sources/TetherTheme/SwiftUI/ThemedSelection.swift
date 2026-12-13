import AppKit
import SwiftUI

extension View {
    /// Draws a `List` row's selection in the theme's colours. Apply it to each selectable row.
    ///
    /// AppKit draws a list's selection in the system accent, whatever the theme, so a theme's text
    /// can lose its contrast on it. With any theme but System this turns AppKit's highlight off for
    /// the row's table and draws the selection under the row instead, as AppKit would: a rounded
    /// fill of `accent` with `onAccent` content while the list has the focus in the key window,
    /// the theme's `selection` wash otherwise. The row's `\.backgroundProminence` follows, so rows
    /// that adapt to AppKit's highlight adapt to this one. The System theme keeps AppKit's own.
    ///
    /// - Parameter isSelected: whether the list's selection holds this row.
    public func themedSelection(_ isSelected: Bool) -> some View {
        modifier(ThemedSelectionModifier(isSelected: isSelected))
    }
}

struct ThemedSelectionModifier: ViewModifier {
    let isSelected: Bool
    @Environment(\.theme) private var theme
    @Environment(\.controlActiveState) private var activeState
    /// Whether AppKit counts the row's table as focused (its row views' `isEmphasized`).
    @State private var tableIsEmphasized: Bool?

    /// Like AppKit: the accent while the list has the focus in the key window, a wash otherwise.
    private var isEmphasized: Bool {
        isSelected && (tableIsEmphasized ?? (activeState == .key))
    }

    func body(content: Content) -> some View {
        if theme.isSystem {
            // AppKit's highlight, back on if a theme had turned it off.
            content.background { bridge(drawsSystemHighlight: true) }
        } else {
            content
                .foregroundStyle(theme.color(isEmphasized ? .onAccent : .primaryText))
                .environment(\.backgroundProminence, isEmphasized ? .increased : .standard)
                .background { bridge(drawsSystemHighlight: false) }
                .listRowBackground(isSelected ? selectionShape : nil)
        }
    }

    private func bridge(drawsSystemHighlight: Bool) -> some View {
        TableHighlightBridge(drawsSystemHighlight: drawsSystemHighlight) { emphasized in
            if tableIsEmphasized != emphasized { tableIsEmphasized = emphasized }
        }
        .frame(width: 0, height: 0)
        .accessibilityHidden(true)
    }

    private var selectionShape: some View {
        // The size and rounding of AppKit's own selection in a sidebar list.
        RoundedRectangle(cornerRadius: 9, style: .continuous)
            .fill(theme.color(isEmphasized ? .accent : .selection))
            .padding(.horizontal, 10)
    }
}

// MARK: - AppKit bridge

/// Sits inside a list row to reach the `NSTableView` behind the list: turns its highlight off (or
/// back on for the System theme) and reports whether AppKit draws the row emphasized.
struct TableHighlightBridge: NSViewRepresentable {
    let drawsSystemHighlight: Bool
    let emphasisChanged: @MainActor (Bool) -> Void

    func makeNSView(context: Context) -> BridgeView {
        BridgeView()
    }

    func updateNSView(_ view: BridgeView, context: Context) {
        view.drawsSystemHighlight = drawsSystemHighlight
        view.emphasisChanged = emphasisChanged
        view.apply()
    }

    final class BridgeView: NSView {
        var drawsSystemHighlight = true
        var emphasisChanged: (@MainActor (Bool) -> Void)?
        private weak var observedRow: NSTableRowView?
        private var observation: NSKeyValueObservation?

        /// Each table's highlight style before a theme turned it off.
        private static let originalStyles = NSMapTable<NSTableView, NSNumber>.weakToStrongObjects()

        override func viewDidMoveToWindow() {
            super.viewDidMoveToWindow()
            apply()
        }

        override func viewDidMoveToSuperview() {
            super.viewDidMoveToSuperview()
            apply()
        }

        func apply() {
            guard window != nil else { return }
            let row = enclosing(NSTableRowView.self)
            if let table = enclosing(NSTableView.self) {
                setHighlight(of: table)
            }
            if row !== observedRow {
                observedRow = row
                observation = row?.observe(\.isEmphasized, options: [.initial, .new]) { [weak self] _, change in
                    guard let emphasized = change.newValue else { return }
                    // AppKit's table changes the value on the main thread. Report it after the
                    // current SwiftUI update.
                    DispatchQueue.main.async { self?.emphasisChanged?(emphasized) }
                }
            }
        }

        private func setHighlight(of table: NSTableView) {
            if drawsSystemHighlight {
                if let original = Self.originalStyles.object(forKey: table) {
                    table.selectionHighlightStyle = NSTableView.SelectionHighlightStyle(rawValue: original.intValue) ?? .regular
                    Self.originalStyles.removeObject(forKey: table)
                }
            } else if table.selectionHighlightStyle != .none {
                Self.originalStyles.setObject(NSNumber(value: table.selectionHighlightStyle.rawValue), forKey: table)
                table.selectionHighlightStyle = .none
            }
        }

        private func enclosing<T: NSView>(_ type: T.Type) -> T? {
            var view = superview
            while let current = view {
                if let match = current as? T { return match }
                view = current.superview
            }
            return nil
        }
    }
}

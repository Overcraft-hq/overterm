import AppKit
import SwiftUI
import UniformTypeIdentifiers

/// An `order` setting's moves, on the options' values. Pure.
package enum SettingOrder {
    package enum Step: CaseIterable {
        case up, down, top, bottom

        package var title: String {
            switch self {
            case .up: "Move Up"
            case .down: "Move Down"
            case .top: "Move to Top"
            case .bottom: "Move to Bottom"
            }
        }
    }

    /// The options as the file orders them — `SettingKind.order`'s rule:
    /// unknown names passed over, each once, the ones left out at the end.
    package static func ordered(_ names: [String], options: [String]) -> [String] {
        var out: [String] = []
        for name in names where options.contains(name) && !out.contains(name) { out.append(name) }
        return out + options.filter { !out.contains($0) }
    }

    /// `value` put at `index` of the list it ends up in (clamped); the list
    /// unchanged when it isn't there.
    package static func move(_ value: String, to index: Int, in list: [String]) -> [String] {
        guard let from = list.firstIndex(of: value) else { return list }
        var out = list
        out.remove(at: from)
        out.insert(value, at: min(max(index, 0), out.count))
        return out
    }

    /// `value` moved a step; the list unchanged where it can't go.
    package static func move(_ value: String, _ step: Step, in list: [String]) -> [String] {
        guard let from = list.firstIndex(of: value) else { return list }
        switch step {
        case .up: return move(value, to: from - 1, in: list)
        case .down: return move(value, to: from + 1, in: list)
        case .top: return move(value, to: 0, in: list)
        case .bottom: return move(value, to: list.count - 1, in: list)
        }
    }

    /// Whether `step` would move `value` at all.
    package static func can(_ step: Step, _ value: String, in list: [String]) -> Bool {
        move(value, step, in: list) != list
    }

    /// The row a drag over the list at `y` points to: rows `rowHeight`
    /// tall from `inset`, clamped to the list.
    package static func index(atY y: CGFloat, rowHeight: CGFloat, inset: CGFloat, count: Int) -> Int {
        guard count > 0, rowHeight > 0 else { return 0 }
        return min(max(Int(((y - inset) / rowHeight).rounded(.down)), 0), count - 1)
    }
}

/// An `order` setting: its options in the user's order, dragged to move,
/// each with the tick of the toggle that shows it (`SettingOption.toggle`).
/// A plain stack, never a `List`: a list is a scroll view of its own, which
/// took the page's scrolling under the pointer and clipped its last row.
/// Moved by a drag (the rows make room as it goes), a row's menu, or
/// ⌥⌘↑/↓ on a focused row.
struct SettingOrderList: View {
    let spec: SettingSpec
    let options: [SettingOption]
    @ObservedObject var settings: Settings
    @ObservedObject var theme: ChromeTheme

    static let rowHeight: CGFloat = 30
    static let inset: CGFloat = 4

    /// The row being dragged, and the order shown while it is.
    @State private var dragging: String?
    @State private var draft: [String]?
    @FocusState private var focused: String?

    private var saved: [String] {
        SettingOrder.ordered(settings.value(spec.key)?.list ?? [], options: options.map(\.value))
    }

    private func write(_ list: [String]) {
        settings.set(spec.key, .list(list), by: .settingsPage)
    }

    private func move(_ value: String, _ step: SettingOrder.Step) {
        let list = saved
        let moved = SettingOrder.move(value, step, in: list)
        if moved != list { write(moved) }
    }

    var body: some View {
        let list = saved
        let shown = draft ?? list
        VStack(spacing: 0) {
            ForEach(shown, id: \.self) { value in
                if let option = options.first(where: { $0.value == value }) {
                    row(option, in: list)
                }
            }
        }
        .motionAnimation(.easeInOut(duration: 0.15), value: shown)
        .padding(.vertical, Self.inset)
        .frame(width: 320, alignment: .leading)
        .background(RoundedRectangle(cornerRadius: 8).fill(theme.dimText.opacity(0.06)))
        .onDrop(
            of: [.text],
            delegate: SettingOrderDrop(
                rows: shown, dragging: $dragging, draft: $draft, rowHeight: Self.rowHeight, inset: Self.inset,
                commit: { order in if order != saved { write(order) } })
        )
        .accessibilityElement(children: .contain)
        .accessibilityIdentifier("settings.order.\(spec.key)")
    }

    private func row(_ option: SettingOption, in list: [String]) -> some View {
        let value = option.value
        return HStack(spacing: 10) {
            Image(systemName: "line.3.horizontal").font(.system(size: ChromeMetrics.text(11))).foregroundStyle(theme.dimText)
            if let toggle = option.toggle {
                Toggle("", isOn: Binding(get: { settings.bool(toggle) }, set: { settings.set(toggle, .bool($0), by: .settingsPage) }))
                    .toggleStyle(.checkbox)
                    .labelsHidden()
                    .help(Text(verbatim: toggle))
            } else {
                Toggle("", isOn: .constant(true)).toggleStyle(.checkbox).labelsHidden().disabled(true)
                    .help("Always in the sidebar")
            }
            Text(option.label).foregroundStyle(option.toggle.map { settings.bool($0) } ?? true ? theme.text : theme.dimText)
            Spacer()
        }
        .padding(.horizontal, 10)
        .frame(height: Self.rowHeight)
        .background(
            RoundedRectangle(cornerRadius: 6).fill(dragging == value && draft != nil ? theme.selected : .clear)
        )
        .overlay(
            RoundedRectangle(cornerRadius: 6)
                .strokeBorder(Color(nsColor: .keyboardFocusIndicatorColor), lineWidth: focused == value ? 2 : 0)
        )
        .padding(.horizontal, 4)
        .contentShape(Rectangle())
        .onDrag {
            dragging = value
            return NSItemProvider(object: value as NSString)
        }
        .focusable(interactions: .edit)
        .focusEffectDisabled()
        .focused($focused, equals: value)
        .onKeyPress(keys: [.upArrow, .downArrow], phases: [.down, .repeat]) { press in
            let up = press.key == .upArrow
            // Arrows come with the numeric pad's flag on macOS.
            let modifiers = press.modifiers.subtracting(.numericPad)
            if modifiers == [.option, .command] {
                move(value, up ? .up : .down)
                return .handled
            }
            guard modifiers.isEmpty, let at = list.firstIndex(of: value) else { return .ignored }
            let next = at + (up ? -1 : 1)
            if list.indices.contains(next) { focused = list[next] }
            return .handled
        }
        .onKeyPress(.space) {
            guard let toggle = option.toggle else { return .ignored }
            settings.set(toggle, .bool(!settings.bool(toggle)), by: .settingsPage)
            return .handled
        }
        .contextMenu {
            ForEach(SettingOrder.Step.allCases, id: \.self) { step in
                Button(step.title) { move(value, step) }
                    .disabled(!SettingOrder.can(step, value, in: list))
            }
        }
        .accessibilityElement(children: .contain)
        .accessibilityLabel(Text(option.label))
        .accessibilityAction(named: Text("Move Up")) { move(value, .up) }
        .accessibilityAction(named: Text("Move Down")) { move(value, .down) }
        .accessibilityAction(named: Text("Move to Top")) { move(value, .top) }
        .accessibilityAction(named: Text("Move to Bottom")) { move(value, .bottom) }
        .accessibilityIdentifier("settings.order.\(spec.key).\(value)")
    }
}

/// A row dragged over the list: the rows make room under the pointer as it
/// goes; dropped, the order is written; dragged out, it goes back.
@MainActor
private struct SettingOrderDrop: DropDelegate {
    let rows: [String]
    @Binding var dragging: String?
    @Binding var draft: [String]?
    let rowHeight: CGFloat
    let inset: CGFloat
    let commit: @MainActor ([String]) -> Void

    func validateDrop(info: DropInfo) -> Bool {
        dragging != nil && info.hasItemsConforming(to: [.text])
    }

    func dropUpdated(info: DropInfo) -> DropProposal? {
        guard let dragging else { return DropProposal(operation: .forbidden) }
        let index = SettingOrder.index(atY: info.location.y, rowHeight: rowHeight, inset: inset, count: rows.count)
        let moved = SettingOrder.move(dragging, to: index, in: rows)
        if moved != rows { draft = moved }
        return DropProposal(operation: .move)
    }

    func dropExited(info: DropInfo) {
        draft = nil
    }

    func performDrop(info: DropInfo) -> Bool {
        defer {
            draft = nil
            dragging = nil
        }
        guard dragging != nil else { return false }
        commit(draft ?? rows)
        return true
    }
}

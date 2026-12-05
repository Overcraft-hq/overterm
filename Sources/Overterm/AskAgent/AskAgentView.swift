import AppKit
import SwiftUI

package struct SelectionActions {
    package var ask: () -> Void
    package var copy: () -> Void
    package var copyAsMarkdown: () -> Void
    package var search: () -> Void
    /// Into today's note — nil while notes are off.
    package var toNote: (() -> Void)? = nil

    package init(ask: @escaping () -> Void, copy: @escaping () -> Void, copyAsMarkdown: @escaping () -> Void, search: @escaping () -> Void, toNote: (() -> Void)? = nil) {
        self.ask = ask
        self.copy = copy
        self.copyAsMarkdown = copyAsMarkdown
        self.search = search
        self.toNote = toNote
    }
}

/// The strip that appears over a selection: the four things you do with
/// terminal text you have just picked out.
///
/// It can be placed because the selection is the one region libghostty
/// reports a position for (`ghostty_text_s.tl_px_x/y`) — and only while
/// it is on screen, which is also the only time a toolbar over it would
/// make sense.
package struct SelectionBar: View {
    @ObservedObject package var theme: ChromeTheme
    /// The keys it names, as bound now.
    @ObservedObject var keys = Keybindings.shared
    package let actions: SelectionActions

    package init(theme: ChromeTheme, actions: SelectionActions) {
        self._theme = ObservedObject(wrappedValue: theme)
        self.actions = actions
    }

    package var body: some View {
        HStack(spacing: 2) {
            Button(action: actions.ask) {
                HStack(spacing: 6) {
                    Image(systemName: "sparkles").font(.system(size: ChromeMetrics.text(11)))
                    Text("Ask an Agent").font(.system(size: ChromeMetrics.text(12), weight: .semibold))
                    if let key = KeyHints.key("agents.askSelection", keys: keys) {
                        Text(verbatim: key).font(.system(size: ChromeMetrics.text(12))).opacity(0.8)
                    }
                }
                .padding(.horizontal, 10)
                .frame(height: ChromeMetrics.row(28))
                .background(RoundedRectangle(cornerRadius: 7).fill(TabColor.purple.color.opacity(0.28)))
                .contentShape(Rectangle())
            }
            .buttonStyle(.plain)
            .foregroundStyle(TabColor.purple.color)
            // A11Y (AGT-U11): its name, not the sparkle or the key drawn beside it.
            .accessibilityLabel(Text(verbatim: "Ask an Agent"))
            .accessibilityIdentifier("askAgent.ask")
            plain("Copy", actions.copy)
            plain("Copy as Markdown", actions.copyAsMarkdown)
            plain("Search the Web", actions.search)
            if let toNote = actions.toNote, Settings.shared.notesEnabled { plain("To Note", toNote) }
        }
        .padding(4)
        .background(
            RoundedRectangle(cornerRadius: 10)
                .fill(theme.menu)
                .overlay(RoundedRectangle(cornerRadius: 10).strokeBorder(theme.menuEdge, lineWidth: 0.5))
                .shadow(color: .black.opacity(0.45), radius: 14, y: 6)
        )
        .environment(\.colorScheme, theme.isDark ? .dark : .light)
    }

    private func plain(_ title: String, _ action: @escaping () -> Void) -> some View {
        Button(action: action) {
            Text(title)
                .font(.system(size: ChromeMetrics.text(12)))
                .padding(.horizontal, 10)
                .frame(height: ChromeMetrics.row(28))
                .contentShape(Rectangle())
        }
        .buttonStyle(.plain)
        .foregroundStyle(theme.text)
    }
}

/// Where the selection goes, what goes with it, and what to say about it.
package struct AskAgentView: View {
    @ObservedObject package var model: AskAgentModel
    @ObservedObject package var theme: ChromeTheme
    package let send: (AskAgentModel.Delivery) -> Void
    package let cancel: () -> Void

    package init(model: AskAgentModel, theme: ChromeTheme, send: @escaping (AskAgentModel.Delivery) -> Void, cancel: @escaping () -> Void) {
        self._model = ObservedObject(wrappedValue: model)
        self._theme = ObservedObject(wrappedValue: theme)
        self.send = send
        self.cancel = cancel
    }

    package var body: some View {
        VStack(alignment: .leading, spacing: 10) {
            label(model.chosenSends ? "Send to" : "Type into")
            VStack(alignment: .leading, spacing: 2) {
                ForEach(model.targets) { target in
                    Button {
                        model.chosen = target.id
                    } label: {
                        HStack(spacing: 8) {
                            if let color = target.color {
                                RoundedRectangle(cornerRadius: 2).fill(color.color).frame(width: 8, height: 8)
                            } else {
                                Image(systemName: "plus").font(.system(size: ChromeMetrics.text(10))).foregroundStyle(theme.text3)
                            }
                            Text(target.title).font(.system(size: ChromeMetrics.text(13)))
                            Spacer(minLength: 8)
                            Text(target.detail).font(.system(size: ChromeMetrics.text(11))).opacity(0.85)
                        }
                        .padding(.horizontal, 10)
                        .frame(height: ChromeMetrics.row(34))
                        .background(
                            RoundedRectangle(cornerRadius: 7)
                                .fill(model.chosen == target.id ? TabStatusStyle.working : .clear)
                        )
                        .contentShape(Rectangle())
                    }
                    .buttonStyle(.plain)
                    .foregroundStyle(model.chosen == target.id ? Color.white : theme.text)
                    // Which one is chosen, said and not only filled (AGT-U11).
                    .accessibilityAddTraits(model.chosen == target.id ? .isSelected : [])
                }
            }
            label("Include")
            HStack(spacing: 6) {
                chip(model.subject ?? "\(model.lines) selected line\(model.lines == 1 ? "" : "s")", .constant(true), fixed: true)
                if model.command != nil { chip("command", $model.extras.command) }
                if model.command?.exit != nil { chip("exit code", $model.extras.exit) }
                if model.canDiff { chip("git diff", $model.extras.diff) }
            }
            // What else came with it (a container's logs, its compose
            // service), a chip each.
            if !model.parts.isEmpty {
                if model.showsBrief {
                    // A brief has more parts than a line holds.
                    LazyVGrid(columns: [GridItem(.adaptive(minimum: 140), spacing: 6, alignment: .leading)], alignment: .leading, spacing: 6) {
                        ForEach($model.parts) { $part in chip(part.title, $part.on) }
                    }
                } else {
                    HStack(spacing: 6) {
                        // By the part, not its place: a sheet given other parts
                        // reuses no chip for a different one.
                        ForEach($model.parts) { $part in chip(part.title, $part.on) }
                    }
                }
            }
            if model.showsBrief {
                // What will be sent, whole: the chips switch parts in and out.
                label("What is sent")
                sent(height: 240)
            } else {
                // A selection's too, a click away (AGT-G4): it is what the
                // agent's transcript will hold.
                DisclosureGroup(isExpanded: $showsSent) {
                    sent(height: 160).padding(.top, 4)
                } label: {
                    label("What is sent")
                }
                .accessibilityIdentifier("askAgent.whatIsSent")
            }
            if let note = maskedNote {
                HStack(spacing: 8) {
                    Image(systemName: "eye.slash").font(.system(size: ChromeMetrics.text(10))).foregroundStyle(theme.text3)
                    Text(verbatim: note)
                        .font(.system(size: ChromeMetrics.text(11))).foregroundStyle(theme.text2)
                    Spacer(minLength: 8)
                    chip("Send unmasked", $model.sendsUnmasked)
                }
                .accessibilityElement(children: .combine)
                .accessibilityIdentifier("askAgent.masked")
            }
            TextField("What should it do with this?", text: $model.message)
                .textFieldStyle(.plain)
                .font(.system(size: ChromeMetrics.text(13)))
                .padding(.horizontal, 10)
                .frame(height: ChromeMetrics.row(30))
                .background(RoundedRectangle(cornerRadius: 7).fill(theme.term))
                .onSubmit { send(model.chosenSends ? .send : .type) }
            HStack(spacing: 8) {
                // The agent's tab isn't switched to: what you were doing stays in front.
                if model.chosen != nil {
                    chip("Stay here", $model.staysHere).accessibilityIdentifier("askAgent.stayHere")
                }
                Spacer()
                Button("Cancel", action: cancel)
                if model.chosenSends {
                    // Typed, Return yours: a keystroke away (D-22).
                    Button("Type It  ⌥↩") { send(.type) }.keyboardShortcut(.return, modifiers: .option).accessibilityIdentifier("askAgent.typeIt")
                    Button("Send  ↩") { send(.send) }.keyboardShortcut(.defaultAction).accessibilityIdentifier("askAgent.send")
                        .help("Sent when its turn is over and it asks nothing; queued for then otherwise")
                } else {
                    Button("Type It  ↩") { send(.type) }.keyboardShortcut(.defaultAction)
                        .help(
                            model.chosen == nil
                                ? "Typed into the new tab once its agent starts; Return is yours"
                                : "Typed, not sent: only an agent whose hooks speak (Claude Code started from Overterm) can be sent to")
                }
            }
        }
        .padding(14)
        .frame(width: model.showsBrief ? 620 : 380)
        .environment(\.colorScheme, theme.isDark ? .dark : .light)
    }

    @State private var showsSent = false

    /// The line under the prompt while the gate masks something; nil when it masks nothing.
    package static func maskedNote(_ count: Int, unmasked: Bool) -> String? {
        guard count > 0 else { return nil }
        return unmasked ? "\(values(count)) go unmasked" : "\(values(count)) masked as \(Secrets.credentialMask)"
    }

    /// The line the sheet shows now.
    package var maskedNote: String? { Self.maskedNote(model.maskedCount(diff: nil), unmasked: model.sendsUnmasked) }

    /// "1 value", "3 values".
    package static func values(_ count: Int) -> String { count == 1 ? "1 value" : "\(count) values" }

    /// The prompt as it will be typed.
    private func sent(height: CGFloat) -> some View {
        ScrollView {
            Text(verbatim: model.prompt(diff: nil))
                .font(.system(size: ChromeMetrics.text(11), design: .monospaced))
                .foregroundStyle(theme.text)
                .textSelection(.enabled)
                .frame(maxWidth: .infinity, alignment: .leading)
                .padding(8)
        }
        .frame(height: height)
        .background(RoundedRectangle(cornerRadius: 7).fill(theme.term))
        .accessibilityIdentifier("askAgent.brief")
    }

    private func label(_ text: String) -> some View {
        Text(text).font(.system(size: ChromeMetrics.text(11), weight: .semibold)).foregroundStyle(theme.text2)
    }

    private func chip(_ title: String, _ on: Binding<Bool>, fixed: Bool = false) -> some View {
        Button {
            if !fixed { on.wrappedValue.toggle() }
        } label: {
            HStack(spacing: 5) {
                Image(systemName: on.wrappedValue ? "checkmark.square.fill" : "square")
                    .font(.system(size: ChromeMetrics.text(10)))
                    .foregroundStyle(on.wrappedValue ? TabStatusStyle.working : theme.text3)
                // A container's name can be long; the sheet is 380 pt.
                Text(title).font(.system(size: ChromeMetrics.text(12))).foregroundStyle(theme.text).lineLimit(1).truncationMode(.middle)
            }
            .padding(.horizontal, 8)
            .frame(height: ChromeMetrics.row(24))
            .background(Capsule().fill(theme.iconBg))
            .contentShape(Capsule())
        }
        .buttonStyle(.plain)
        .opacity(fixed ? 0.75 : 1)
        // A checkbox drawn as a glyph: its state in words (AGT-U11).
        .accessibilityLabel(Text(verbatim: title))
        .accessibilityValue(Text(verbatim: on.wrappedValue ? "On" : "Off"))
        .accessibilityAddTraits(on.wrappedValue ? .isSelected : [])
    }
}

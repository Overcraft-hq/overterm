import SwiftUI

/// An environment as the editor shows it (API-U10): its variables as a
/// table — on or off, name, value, secret — over the file's text, which the
/// header's eye shows. A secret's value is typed here and kept in the
/// keychain; the file only names it, as Bruno's `vars:secret` does.
package struct APIEnvironmentView: View {
    @ObservedObject package var model: APIEnvironmentModel
    @ObservedObject package var theme: ChromeTheme
    /// A row's identity, which moves with it (as `APIPairsEditor`'s).
    @State private var ids: [UUID] = []
    /// The secret rows whose value is shown, not dotted.
    @State private var revealed: Set<UUID> = []

    private var rowIDs: [UUID] {
        let count = model.rows.count
        return ids.count == count ? ids : Array((ids + (0..<max(0, count - ids.count)).map { _ in UUID() }).prefix(count))
    }

    package var body: some View {
        VStack(alignment: .leading, spacing: 0) {
            header
            Rectangle().fill(theme.border).frame(height: 1)
            ScrollView {
                VStack(alignment: .leading, spacing: 0) {
                    columns
                    ForEach(Array(zip(model.rows.indices, rowIDs)), id: \.1) { index, id in
                        row(index, id: id)
                    }
                    Button {
                        ids = rowIDs + [UUID()]
                        model.add()
                    } label: {
                        Label("Add Variable", systemImage: "plus").font(.system(size: ChromeMetrics.text(11.5))).foregroundStyle(theme.accentText)
                    }
                    .buttonStyle(.plain)
                    .padding(.horizontal, 12)
                    .padding(.top, 6)
                    .accessibilityIdentifier("apiEnvironmentAdd")
                }
                .padding(.vertical, 6)
            }
        }
        .frame(minWidth: 0, maxWidth: .infinity, maxHeight: .infinity, alignment: .topLeading)
        .clipped()
        .background(theme.term)
        .onAppear { ids = rowIDs }
        .onChange(of: model.rows.count) { _, _ in if ids.count != model.rows.count { ids = rowIDs } }
    }

    private var header: some View {
        VStack(alignment: .leading, spacing: 3) {
            Text(verbatim: model.name).font(.system(size: ChromeMetrics.text(13), weight: .semibold)).foregroundStyle(theme.text)
            Text(
                model.secrets == nil
                    ? "An environment's variables, in its file."
                    : "A secret's value is kept in your keychain on this Mac; the file only names it, so it can be committed."
            )
            .font(.system(size: ChromeMetrics.text(11)))
            .foregroundStyle(theme.text3)
            .fixedSize(horizontal: false, vertical: true)
            if let problem = model.nameProblem {
                APINoticeLine(text: problem, symbol: "exclamationmark.triangle.fill", color: APIResponseView.statusColor(500), theme: theme)
                    .accessibilityIdentifier("apiEnvironmentNameProblem")
            }
        }
        .padding(.horizontal, 12)
        .padding(.vertical, 8)
    }

    private var columns: some View {
        HStack(spacing: 8) {
            Color.clear.frame(width: 16, height: 1)
            Text("Name").frame(maxWidth: 200, alignment: .leading)
            Text("Value").frame(maxWidth: .infinity, alignment: .leading)
            Text("Secret").frame(width: 44)
            Color.clear.frame(width: 14, height: 1)
            Color.clear.frame(width: 12, height: 1)
        }
        .font(.system(size: ChromeMetrics.text(10), weight: .semibold))
        .foregroundStyle(theme.text3)
        .padding(.horizontal, 12)
        .padding(.bottom, 2)
    }

    private func row(_ index: Int, id: UUID) -> some View {
        let secret = model.rows.indices.contains(index) && model.rows[index].secret
        let enabled = model.rows.indices.contains(index) && model.rows[index].enabled
        return HStack(spacing: 8) {
            Toggle("", isOn: Binding(get: { enabled }, set: { model.setEnabled(at: index, $0) }))
                .toggleStyle(.checkbox)
                .labelsHidden()
            APIEnvironmentNameField(
                name: model.rows.indices.contains(index) ? model.rows[index].name : "", theme: theme,
                commit: { model.setName(at: index, $0) }
            )
            .frame(maxWidth: 200)
            HStack(spacing: 4) {
                if let here = model.override(at: index) {
                    // API-N5: this checkout's own value, sent instead of the file's.
                    field("This checkout's value", Binding(get: { model.override(at: index) ?? here }, set: { model.setOverride(at: index, $0) }), secure: false)
                        .help("Overridden here — the file's value, \(model.rows[index].value), is left as it is" as String)
                        .accessibilityIdentifier("apiEnvironmentOverride-\(index)")
                    Text("overridden here")
                        .font(.system(size: ChromeMetrics.text(9.5), weight: .semibold))
                        .foregroundStyle(theme.accentText)
                        .fixedSize()
                } else {
                    field(
                        secret ? "Secret value" : "Value", Binding(get: { model.value(at: index) }, set: { model.setValue(at: index, $0) }),
                        secure: secret && !revealed.contains(id))
                }
                if secret {
                    Button {
                        if revealed.contains(id) { revealed.remove(id) } else { revealed.insert(id) }
                    } label: {
                        Image(systemName: revealed.contains(id) ? "eye.slash" : "eye").font(.system(size: ChromeMetrics.text(10)))
                    }
                    .buttonStyle(.plain)
                    .foregroundStyle(theme.text3)
                    .help(revealed.contains(id) ? "Hide the value" : "Show the value")
                }
            }
            .frame(maxWidth: .infinity)
            Toggle("", isOn: Binding(get: { secret }, set: { model.setSecret(at: index, $0) }))
                .toggleStyle(.checkbox)
                .labelsHidden()
                .disabled(!secret && !model.canBeSecret(at: index))
                .frame(width: 44)
                .help(secret ? "Keep the value in the file again" : "Keep the value in your keychain; the file only names it")
                .accessibilityIdentifier("apiEnvironmentSecret-\(index)")
            overrideButton(index)
            Button {
                guard model.rows.indices.contains(index) else { return }
                var kept = rowIDs
                kept.remove(at: index)
                ids = kept
                model.remove(at: index)
            } label: {
                Image(systemName: "xmark").font(.system(size: ChromeMetrics.text(9), weight: .semibold)).foregroundStyle(theme.text3)
            }
            .buttonStyle(.plain)
            .frame(width: 12)
            .help("Remove")
        }
        .opacity(enabled ? 1 : 0.55)
        .padding(.horizontal, 12)
        .frame(height: ChromeMetrics.row(28))
    }

    /// The pin: a value of this checkout's own for the row (API-N5), or
    /// the file's back.
    private func overrideButton(_ index: Int) -> some View {
        let overridden = model.override(at: index) != nil
        let refusal = model.overrideRefusal(at: index)
        let help =
            overridden
            ? "Back to the file's value"
            : refusal ?? "Override in this checkout: a value of this worktree's own, kept in Overterm — never written to the file"
        let secret = model.rows.indices.contains(index) && model.rows[index].secret
        return Button {
            guard model.rows.indices.contains(index) else { return }
            model.setOverride(at: index, overridden ? nil : model.rows[index].value)
        } label: {
            Image(systemName: overridden ? "pin.fill" : "pin").font(.system(size: ChromeMetrics.text(10)))
        }
        .buttonStyle(.plain)
        .foregroundStyle(overridden ? theme.accentText : theme.text3)
        .frame(width: 14)
        .disabled(!model.canOverride(at: index) && !overridden)
        .opacity(secret && !overridden ? 0 : 1)
        .help(help)
        .accessibilityIdentifier("apiEnvironmentOverrideToggle-\(index)")
    }

    private func field(_ placeholder: String, _ text: Binding<String>, secure: Bool) -> some View {
        Group {
            if secure { SecureField(placeholder, text: text) } else { TextField(placeholder, text: text) }
        }
        .textFieldStyle(.plain)
        .font(.system(size: ChromeMetrics.text(12), design: .monospaced))
        .foregroundStyle(theme.text)
        .padding(.horizontal, 6)
        .frame(height: ChromeMetrics.row(22))
        .background(RoundedRectangle(cornerRadius: 4).fill(theme.rowHover.opacity(0.6)))
    }
}

/// A row's name, typed into a draft and given to the table when the field
/// is done with — Return or the focus leaving: a secret's value moves with
/// its name, so not on every keystroke. A refused name goes back to the
/// row's, the header saying why.
private struct APIEnvironmentNameField: View {
    let name: String
    @ObservedObject var theme: ChromeTheme
    let commit: (String) -> Bool
    @State private var draft: String?
    @FocusState private var focused: Bool

    var body: some View {
        TextField("Name", text: Binding(get: { draft ?? name }, set: { draft = $0 }))
            .focused($focused)
            .onSubmit { done() }
            .onChange(of: focused) { _, now in if !now { done() } }
            .textFieldStyle(.plain)
            .font(.system(size: ChromeMetrics.text(12), design: .monospaced))
            .foregroundStyle(theme.text)
            .padding(.horizontal, 6)
            .frame(height: ChromeMetrics.row(22))
            .background(RoundedRectangle(cornerRadius: 4).fill(theme.rowHover.opacity(0.6)))
    }

    private func done() {
        guard let typed = draft else { return }
        draft = nil
        _ = commit(typed)
    }
}

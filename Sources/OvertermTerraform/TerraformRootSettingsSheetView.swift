import SwiftUI

/// A root's settings, from its card (`TerraformRootSettingsDraft`, SET-U9):
/// the name it is shown by, a class set by hand, and whether Overterm may
/// apply shown plans there. Esc or Cancel closes it; Save writes
/// settings.json in place, or says why not. A production root made less
/// strict asks for its name, in red, before anything is written.
package struct TerraformRootSettingsSheetView: View {
    @ObservedObject package var panel: TerraformPanelModel
    @ObservedObject package var theme: ChromeTheme

    package static let identifier = "terraform.rootSettings"

    package init(panel: TerraformPanelModel, theme: ChromeTheme) {
        self._panel = ObservedObject(wrappedValue: panel)
        self._theme = ObservedObject(wrappedValue: theme)
    }

    package var body: some View {
        if let draft = panel.rootSettingsDraft { card(draft) }
    }

    private func binding<Value>(_ path: WritableKeyPath<TerraformRootSettingsDraft, Value>, _ fallback: Value) -> Binding<Value> {
        Binding(
            get: { panel.rootSettingsDraft?[keyPath: path] ?? fallback },
            set: {
                panel.rootSettingsDraft?[keyPath: path] = $0
                panel.rootSettingsDraft?.problem = nil
            })
    }

    private func row(_ title: String, @ViewBuilder _ content: () -> some View) -> some View {
        HStack(alignment: .firstTextBaseline, spacing: 10) {
            Text(title).font(.system(size: ChromeMetrics.text(12))).foregroundStyle(theme.text2).frame(width: 110, alignment: .trailing)
            content()
        }
    }

    private func note(_ text: String) -> some View {
        Text(verbatim: text).font(.system(size: ChromeMetrics.text(11))).foregroundStyle(theme.text3).fixedSize(horizontal: false, vertical: true)
            .padding(.leading, 120)
    }

    private func card(_ draft: TerraformRootSettingsDraft) -> some View {
        let production = draft.isProduction
        let lessStrict = draft.confirmingLessStrict && draft.lessStrict(entry: nil)
        return VStack(alignment: .leading, spacing: 10) {
            Text("Root Settings").font(.system(size: ChromeMetrics.text(14), weight: .semibold)).foregroundStyle(theme.text)
            Text(verbatim: "\(draft.rootName) · terraform.roots[\"\(draft.key)\"]")
                .font(.system(size: ChromeMetrics.text(11.5), design: .monospaced))
                .foregroundStyle(production ? TerraformPanelView.production : theme.text2)
                .textSelection(.enabled)
            Text(verbatim: "\(draft.currentClass.title) now: \(draft.reason)")
                .font(.system(size: ChromeMetrics.text(11))).foregroundStyle(theme.text3).fixedSize(horizontal: false, vertical: true)
            row("Shown as") {
                TextField("its path", text: binding(\.displayName, ""))
                    .textFieldStyle(.roundedBorder)
                    .font(.system(size: ChromeMetrics.text(12), design: .monospaced))
                    .accessibilityIdentifier("terraform.rootSettings.displayName")
            }
            row("Class") {
                Picker("", selection: binding(\.rootClass, nil)) {
                    Text("By its names").tag(TerraformClass?.none)
                    Text("Remote").tag(TerraformClass?.some(.remote))
                    Text("Production").tag(TerraformClass?.some(.production))
                }
                .labelsHidden().frame(width: 260)
                .accessibilityIdentifier("terraform.rootSettings.class")
            }
            note("A class set here only raises what the names say, never lowers it.")
            row("Applies") {
                Picker("", selection: binding(\.writable, nil)) {
                    Text("Default (writable)").tag(Bool?.none)
                    Text("Writable").tag(Bool?.some(true))
                    Text("Plan only").tag(Bool?.some(false))
                }
                .labelsHidden().frame(width: 260)
                .accessibilityIdentifier("terraform.rootSettings.writable")
            }
            note(draft.writableSaid)
            if lessStrict {
                VStack(alignment: .leading, spacing: 6) {
                    Text(verbatim: draft.lessStrictSaid).font(.system(size: ChromeMetrics.text(11.5), weight: .medium))
                        .foregroundStyle(TerraformPanelView.production)
                        .fixedSize(horizontal: false, vertical: true)
                        .accessibilityIdentifier("terraform.rootSettings.lessStrict")
                    TextField(draft.rootName, text: binding(\.typedName, ""))
                        .textFieldStyle(.roundedBorder)
                        .font(.system(size: ChromeMetrics.text(12), design: .monospaced))
                        .accessibilityIdentifier("terraform.rootSettings.typedName")
                }
                .padding(10)
                .background(RoundedRectangle(cornerRadius: 8).stroke(TerraformPanelView.production))
            }
            if let problem = draft.problem {
                Text(verbatim: problem).font(.system(size: ChromeMetrics.text(11.5))).foregroundStyle(theme.orangeText)
                    .fixedSize(horizontal: false, vertical: true)
                    .accessibilityIdentifier("terraform.rootSettings.problem")
            }
            HStack {
                Spacer()
                Button("Cancel") { panel.closeRootSettings() }.keyboardShortcut(.cancelAction)
                Button(lessStrict ? "Make It Less Strict" : "Save") { panel.saveRootSettings() }
                    .keyboardShortcut(.defaultAction)
                    // Return acts once the name matches (docs/vocabulary.md, 7).
                    .disabled(lessStrict && draft.typedName.trimmingCharacters(in: .whitespaces) != draft.rootName)
                    .accessibilityIdentifier("terraform.rootSettings.save")
            }
            .padding(.top, 4)
        }
        .padding(16)
        .frame(width: 480)
        .environment(\.colorScheme, theme.isDark ? .dark : .light)
        .accessibilityIdentifier(Self.identifier)
    }
}

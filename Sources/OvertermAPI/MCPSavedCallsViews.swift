import SwiftUI

/// The tool form's saved calls (API-N10): Save Call… keeps the tool and
/// its arguments by name; each saved one loads back into the form; Run
/// All calls every one as a smoke check.
struct MCPSavedCallsMenu: View {
    @ObservedObject var inspector: MCPInspector
    @ObservedObject var theme: ChromeTheme
    @State private var naming = false
    @State private var name = ""

    var body: some View {
        HStack(spacing: 8) {
            Button("Save Call…") {
                name = inspector.pickedTool ?? ""
                naming = true
            }
            .disabled(inspector.pickedTool == nil)
            .help("Keep this tool and its arguments by name, for this server — a secret argument's value in the keychain")
            .accessibilityIdentifier("mcpSaveCall")
            .popover(isPresented: $naming, arrowEdge: .bottom) {
                VStack(alignment: .leading, spacing: 8) {
                    Text("Name the call").font(.system(size: ChromeMetrics.text(12), weight: .semibold))
                    TextField("Name", text: $name)
                        .frame(width: 220)
                        .onSubmit(save)
                    HStack {
                        Spacer()
                        Button("Cancel") { naming = false }
                        Button("Save", action: save).keyboardShortcut(.defaultAction).disabled(name.trimmingCharacters(in: .whitespaces).isEmpty)
                    }
                }
                .padding(12)
            }
            if !inspector.savedCalls.isEmpty {
                Menu {
                    ForEach(inspector.savedCalls) { call in
                        Menu(call.name) {
                            Button("Load into the Form") { inspector.load(call) }
                            Button("Call It") { inspector.runCalls([call]) }
                            Divider()
                            Button("Delete") { inspector.removeCall(call) }
                        }
                    }
                    Divider()
                    Button("Run All as a Smoke Check") { inspector.runCalls() }
                        .disabled(inspector.smokeRunning)
                } label: {
                    Text(verbatim: "Saved (\(inspector.savedCalls.count))")
                }
                .menuStyle(.borderlessButton)
                .fixedSize()
                .accessibilityIdentifier("mcpSavedCalls")
            }
        }
        .font(.system(size: ChromeMetrics.text(11.5)))
    }

    private func save() {
        inspector.saveCall(named: name)
        naming = false
    }
}

/// The last smoke check's calls: passed, failed, or still to come.
struct MCPSmokeList: View {
    @ObservedObject var inspector: MCPInspector
    @ObservedObject var theme: ChromeTheme

    var body: some View {
        VStack(alignment: .leading, spacing: 3) {
            let done = inspector.smoke.filter { $0.passed != nil }
            let failed = done.filter { $0.passed == false }.count
            Text(verbatim: "Smoke check: \(done.count - failed) passed, \(failed) failed of \(inspector.smoke.count)")
                .font(.system(size: ChromeMetrics.text(11), weight: .semibold))
                .foregroundStyle(failed == 0 ? theme.text2 : DiffColors.removed)
            ForEach(inspector.smoke) { result in
                HStack(spacing: 6) {
                    Image(systemName: result.passed == nil ? "circle.dotted" : result.passed == true ? "checkmark.circle.fill" : "xmark.circle.fill")
                        .foregroundStyle(result.passed == false ? DiffColors.removed : theme.text3)
                    Text(verbatim: result.name).font(.system(size: ChromeMetrics.text(11), weight: .medium))
                    Text(verbatim: result.passed == nil ? result.tool : "\(Int(result.duration * 1000)) ms · \(result.detail)")
                        .font(.system(size: ChromeMetrics.text(11)))
                        .foregroundStyle(theme.text3)
                        .lineLimit(1)
                        .truncationMode(.tail)
                }
            }
        }
        .accessibilityIdentifier("mcpSmoke")
    }
}

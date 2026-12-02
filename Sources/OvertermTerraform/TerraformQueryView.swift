import SwiftUI

/// A `terraform query` in the right slot (TF-N5): the root, the query
/// files, each resource found with its identity — a tick for those that
/// may be imported, "in state as …" for those the root already manages,
/// why for those that can't be written — then Write import Blocks, which
/// puts the ticked ones into the root's `imports.tf` in the editor,
/// undoable and unsaved. The raw log under it all.
package struct TerraformQueryView: View {
    @ObservedObject package var run: TerraformQueryRun
    @ObservedObject package var theme: ChromeTheme
    package let actions: TerraformPlanActions

    private var red: Color { TerraformPanelView.production }

    package var body: some View {
        VStack(alignment: .leading, spacing: 0) {
            header
            Divider().opacity(0.4)
            ScrollView {
                LazyVStack(alignment: .leading, spacing: 2) {
                    ForEach(run.found) { item in
                        row(item)
                    }
                    if run.dropped > 0 {
                        Text(verbatim: "\(run.dropped) more found, not listed: narrow the list blocks' filters.")
                            .font(.system(size: ChromeMetrics.text(10.5))).foregroundStyle(theme.text3).padding(.horizontal, 12)
                    }
                    if !run.log.isEmpty {
                        TerraformLogView(lines: run.log, dropped: run.logDropped, theme: theme, identifier: "terraform.query.log")
                            .frame(height: 220).padding(.top, 10)
                    }
                }
                .padding(.vertical, 6)
            }
            .accessibilityIdentifier("terraform.query.results")
        }
        .accessibilityElement(children: .contain)
        .accessibilityIdentifier("terraform.query")
    }

    private var header: some View {
        VStack(alignment: .leading, spacing: 4) {
            HStack(spacing: 6) {
                if run.card.isProduction {
                    Text("PRODUCTION").font(.system(size: ChromeMetrics.text(9.5), weight: .bold)).foregroundStyle(Color.white)
                        .padding(.horizontal, 5).frame(height: 16).background(RoundedRectangle(cornerRadius: 4).fill(red))
                }
                Text(verbatim: "Query · " + run.card.name).font(.system(size: ChromeMetrics.text(12.5), weight: .semibold, design: .monospaced))
                    .foregroundStyle(theme.text).lineLimit(1).truncationMode(.middle)
                Text(verbatim: "· \(run.files.joined(separator: ", ")) · \(run.isGoing ? "running" : run.age())")
                    .font(.system(size: ChromeMetrics.text(10.5))).foregroundStyle(theme.text3).lineLimit(1).truncationMode(.tail)
                Spacer(minLength: 4)
                Button(action: actions.close) { Image(systemName: "xmark").font(.system(size: ChromeMetrics.text(10))) }
                    .buttonStyle(.plain).foregroundStyle(theme.text3).help("Close the pane")
            }
            HStack(spacing: 6) {
                if run.isGoing {
                    button("Stop", "stop.circle") { run.stop() }.accessibilityIdentifier("terraform.query.stop")
                } else {
                    button("Query Again", "arrow.clockwise") { actions.queryAgain(run) }.accessibilityIdentifier("terraform.query.again")
                }
                button("Write import Blocks (\(run.chosen.count))", "square.and.arrow.down") { actions.writeImports(run) }
                    .disabled(run.chosen.isEmpty)
                    .help("Into the root's imports.tf in the editor: one edit, undoable, unsaved. Saved, a plan shows them as imports.")
                    .accessibilityIdentifier("terraform.query.write")
                Spacer(minLength: 0)
                if run.found.contains(where: run.mayTick) {
                    Button(run.ticked.isEmpty ? "Tick All" : "Untick All") { run.tickAll(run.ticked.isEmpty) }
                        .buttonStyle(.link).font(.system(size: ChromeMetrics.text(10.5)))
                }
            }
            Text(verbatim: status.text).font(.system(size: ChromeMetrics.text(11.5), weight: .semibold)).foregroundStyle(status.color)
                .fixedSize(horizontal: false, vertical: true).accessibilityIdentifier("terraform.query.status")
            if !run.isGoing, !run.found.isEmpty, !run.comparedWithState {
                Text(verbatim: "Not compared with the state: open State and Outputs first to mark what this root already manages.")
                    .font(.system(size: ChromeMetrics.text(10.5))).foregroundStyle(theme.text3).fixedSize(horizontal: false, vertical: true)
            }
            if let written = run.written {
                Text(verbatim: written).font(.system(size: ChromeMetrics.text(10.5))).foregroundStyle(theme.text2)
                    .fixedSize(horizontal: false, vertical: true).accessibilityIdentifier("terraform.query.written")
            }
        }
        .padding(.horizontal, 12).padding(.vertical, 8)
    }

    private var status: (text: String, color: Color) {
        switch run.phase {
        case .preparing: ("Reading the query files…", theme.text2)
        case .running: ("Listing · \(run.found.count) found so far", theme.text2)
        case .finished:
            (run.found.isEmpty ? "Nothing found." : "\(run.found.count) found · \(run.managed.count) already in state · tick the ones to import.", theme.text2)
        case .failed(let said): ("Failed — \(said)", red)
        case .refused(let why): (why, red)
        case .stopped: ("Stopped.", theme.orangeText)
        }
    }

    private func row(_ item: TerraformImportBlocks.Found) -> some View {
        let ticked = run.ticked.contains(item.id)
        return HStack(alignment: .top, spacing: 6) {
            Image(systemName: ticked ? "checkmark.square.fill" : "square")
                .font(.system(size: ChromeMetrics.text(11.5))).foregroundStyle(run.mayTick(item) ? theme.text : theme.text3).frame(width: 14)
            VStack(alignment: .leading, spacing: 1) {
                Text(verbatim: "\(item.type) · \(item.displayName)").font(.system(size: ChromeMetrics.text(11.5), weight: .semibold, design: .monospaced))
                    .foregroundStyle(theme.text).lineLimit(1).truncationMode(.middle)
                Text(verbatim: item.identityLine).font(.system(size: ChromeMetrics.text(10.5), design: .monospaced)).foregroundStyle(theme.text2)
                    .lineLimit(1).truncationMode(.middle)
                if let address = run.managed[item.id] {
                    Text(verbatim: "Already in state as \(address)").font(.system(size: ChromeMetrics.text(10.5))).foregroundStyle(theme.text3)
                } else if let why = item.refusal {
                    Text(verbatim: "Not written: \(why)").font(.system(size: ChromeMetrics.text(10.5))).foregroundStyle(theme.orangeText)
                } else if !item.masked.isEmpty {
                    Text(verbatim: "Left out, set before planning: " + item.masked.joined(separator: ", "))
                        .font(.system(size: ChromeMetrics.text(10.5))).foregroundStyle(theme.orangeText)
                } else if item.config == nil {
                    Text(verbatim: "No block came with it: its resource block is yours to write.")
                        .font(.system(size: ChromeMetrics.text(10.5))).foregroundStyle(theme.text3)
                }
            }
            Spacer(minLength: 0)
        }
        .padding(.horizontal, 12).padding(.vertical, 3)
        .contentShape(Rectangle())
        .onTapGesture { run.toggle(item) }
        .accessibilityElement(children: .combine)
        .accessibilityAddTraits(.isButton)
        .accessibilityIdentifier("terraform.query.found.\(item.type).\(item.displayName)")
    }

    private func button(_ title: String, _ symbol: String, _ action: @escaping () -> Void) -> some View {
        Button(action: action) {
            Label(title, systemImage: symbol).font(.system(size: ChromeMetrics.text(11)))
                .padding(.horizontal, 7).frame(height: ChromeMetrics.row(22))
                .background(RoundedRectangle(cornerRadius: 5).fill(theme.iconBg))
                .contentShape(Rectangle())
        }
        .buttonStyle(.plain)
        .foregroundStyle(theme.text)
    }
}

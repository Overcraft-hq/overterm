import SwiftUI

/// Migrations… on a connection bound to the window's checkout (DB-N6): the
/// checkout's migration tools, what the database applied and what is
/// pending; Run in a Tab types the tool's command, never runs it.
package struct MigrationsView: View {
    package let session: DatabaseSession
    package let checkout: String
    @ObservedObject package var theme: ChromeTheme
    package let typeInTab: (_ command: String, _ folder: String, _ environment: [String: String]) -> Void
    package let close: () -> Void
    @State private var sets: [MigrationSet]?
    @State private var statuses: [String: MigrationStatus] = [:]

    package init(
        session: DatabaseSession, checkout: String, theme: ChromeTheme,
        typeInTab: @escaping (_ command: String, _ folder: String, _ environment: [String: String]) -> Void,
        close: @escaping () -> Void
    ) {
        self.session = session
        self.checkout = checkout
        self._theme = ObservedObject(wrappedValue: theme)
        self.typeInTab = typeInTab
        self.close = close
    }

    package var body: some View {
        VStack(alignment: .leading, spacing: 10) {
            Text(verbatim: "Migrations — \(session.connection.name)").font(.system(size: ChromeMetrics.text(13), weight: .semibold))
            Text(verbatim: "The checkout \(URL(fileURLWithPath: checkout).lastPathComponent)'s migration files against what this database applied.")
                .font(.system(size: ChromeMetrics.text(11))).foregroundStyle(theme.text3)
            Text(verbatim: "Run in a Tab: " + Migrations.reaches(session.address))
                .font(.system(size: ChromeMetrics.text(11))).foregroundStyle(theme.text3)
                .fixedSize(horizontal: false, vertical: true)
                .accessibilityIdentifier("databaseMigrationsReaches")
            if let sets {
                if sets.isEmpty {
                    Text("No migrations of Prisma, Rails, Alembic, Flyway, golang-migrate or Django in this checkout's usual folders.")
                        .font(.system(size: ChromeMetrics.text(11.5))).foregroundStyle(theme.text3)
                }
                ScrollView {
                    VStack(alignment: .leading, spacing: 12) {
                        ForEach(sets) { set in row(set) }
                    }
                    .frame(maxWidth: .infinity, alignment: .leading)
                }
                .frame(maxHeight: 360)
            } else {
                ProgressView().controlSize(.small)
            }
            HStack {
                Spacer()
                Button("Done", action: close).keyboardShortcut(.defaultAction)
            }
        }
        .padding(16)
        .frame(width: 560)
        .task { await load() }
        .accessibilityIdentifier("databaseMigrations")
    }

    private func row(_ set: MigrationSet) -> some View {
        VStack(alignment: .leading, spacing: 4) {
            HStack {
                Text(verbatim: "\(set.tool.title) · \(set.folder)").font(.system(size: ChromeMetrics.text(12), weight: .semibold)).foregroundStyle(theme.text)
                Spacer()
                Button("Run in a Tab") {
                    let url = Migrations.databaseURL(session.address)
                    typeInTab(set.tool.command(folder: set.folder), checkout, url.map { ["DATABASE_URL": $0] } ?? [:])
                    close()
                }
                .controlSize(.small)
                .help("Types “\(set.tool.command(folder: set.folder))” into a new tab in the checkout — you press Return" as String)
            }
            if let status = statuses[set.id] {
                Text(verbatim: Migrations.summary(status)).font(.system(size: ChromeMetrics.text(11)))
                    .foregroundStyle(status.pending.isEmpty && !status.dirty && status.error == nil ? theme.text2 : theme.orangeText)
                    .textSelection(.enabled)
                ForEach(status.pending.prefix(20), id: \.self) { id in
                    Text(verbatim: "pending  \(id)").font(.system(size: ChromeMetrics.text(11), design: .monospaced)).foregroundStyle(theme.text2)
                }
                if status.pending.count > 20 {
                    Text(verbatim: "and \(status.pending.count - 20) more").font(.system(size: ChromeMetrics.text(10.5))).foregroundStyle(theme.text3)
                }
            } else {
                Text("Reading its table…").font(.system(size: ChromeMetrics.text(11))).foregroundStyle(theme.text3)
            }
        }
    }

    private func load() async {
        let root = URL(fileURLWithPath: checkout)
        let found = await Task.detached(priority: .userInitiated) { Migrations.scan(root) }.value
        sets = found
        if !session.isOpen { await session.open(byPerson: true) }
        for set in found { statuses[set.id] = await Migrations.applied(set, session: session) }
    }
}

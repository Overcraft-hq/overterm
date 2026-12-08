import SwiftUI

/// A worktree of the repository the panel's checkout is in, as the window's
/// worktree list has it.
package struct DockerWorktree: Equatable, Sendable {
    package var path: URL
    /// Its branch, else its folder's name.
    package var name: String

    package init(path: URL, name: String) {
        self.path = path
        self.name = name
    }
}

/// The repository's worktrees' stacks side by side (DOCK-N1): each
/// worktree's compose project — running or not, its ports (moved for it or
/// the files'), each service's image — from what Docker's model already
/// holds; nothing read for it. Pure.
package enum DockerWorktreeStacks {
    package struct Row: Equatable, Identifiable {
        package var worktree: DockerWorktree
        /// Its project, the first when it has several; nil: none made.
        package var project: ComposeProject?
        package var others: Int
        /// `2 of 3 running`, `stopped`, `no stack`.
        package var state: String
        package var kind: StatusDotKind
        package var ports: [String]
        /// Ports of its own (Up on Free Ports).
        package var moved: Bool
        /// `web: shop-web`, a service a line.
        package var images: [String]
        package var current: Bool
        package var id: String { worktree.path.path }
    }

    /// One row a worktree, the checkout's first; a project belongs to the
    /// deepest worktree holding it (a worktree inside the main one's
    /// folder isn't the main one's). Nil-less: a worktree with no stack is
    /// a row too, so Up is offered. `moved`: whether a project runs on
    /// ports of its own.
    package static func rows(
        _ worktrees: [DockerWorktree], projects: [ComposeProject], current: URL?, remoteHost: String? = nil, moved: (ComposeProject) -> Bool = { _ in false }
    ) -> [Row] {
        let paths = worktrees.map { $0.path.standardizedFileURL.path }
        func owner(_ project: ComposeProject) -> Int? {
            let places = [project.workingDir].compactMap { $0 } + project.configFiles
            var best: Int?
            for (index, path) in paths.enumerated() {
                let holds = places.contains { WorktreeLeftovers.within(path, [$0]).isEmpty == false }
                if holds, best.map({ paths[$0].count < path.count }) ?? true { best = index }
            }
            return best
        }
        var byWorktree: [Int: [ComposeProject]] = [:]
        for project in projects where !project.planned {
            if let index = owner(project) { byWorktree[index, default: []].append(project) }
        }
        let currentPath = current?.standardizedFileURL.path
        let rows = worktrees.enumerated().map { index, worktree -> Row in
            let mine = (byWorktree[index] ?? []).sorted { $0.name < $1.name }
            let isCurrent = paths[index] == currentPath
            guard let project = mine.first else {
                return Row(worktree: worktree, project: nil, others: 0, state: "no stack", kind: .idle, ports: [], moved: false, images: [], current: isCurrent)
            }
            let lasting = project.containers.filter { !$0.isOneOff }
            let state: String
            let kind: StatusDotKind
            switch project.status {
            case .running:
                state = "running"
                kind = .good
            case .partial:
                state = "\(project.running) of \(lasting.count) running"
                kind = .pending
            case .stopped:
                state = "stopped"
                kind = .idle
            }
            var ports: [String] = []
            for container in lasting {
                for port in PublishedPort.of(container.Ports ?? [], remoteHost: remoteHost) {
                    let said = "\(port.hostPort)→\(port.containerPort)"
                    if !ports.contains(said) { ports.append(said) }
                }
            }
            let images = project.services.compactMap { service -> String? in
                guard let image = service.containers.first(where: { !$0.isOneOff })?.Image else { return nil }
                return service.name + ": " + image
            }
            return Row(
                worktree: worktree, project: project, others: mine.count - 1, state: state, kind: project.failing.isEmpty ? kind : .failed,
                ports: ports, moved: moved(project), images: images, current: isCurrent)
        }
        return rows.filter(\.current) + rows.filter { !$0.current }
    }
}

/// The panel's Worktrees section: a row a worktree, Up, Down and Open on it.
package struct DockerWorktreeStacksView: View {
    package let rows: [DockerWorktreeStacks.Row]
    @ObservedObject package var theme: ChromeTheme
    package let actions: DockerActions
    /// A project's verbs (`DockerPanelModel.projectVerbs`): Down is among them.
    package let projectVerbs: (ComposeProject) -> [ResourceVerb]
    /// The worktrees with a compose file, by path, as the panel's model read
    /// them (`DockerPanelModel.worktreesWithCompose`): nothing read here.
    package var withCompose: Set<String> = []

    package var body: some View {
        VStack(alignment: .leading, spacing: 2) {
            ForEach(rows) { row in
                VStack(alignment: .leading, spacing: 2) {
                    HStack(spacing: 6) {
                        StatusDot(row.kind, color: DockerStatusStyle.color(row.kind, idle: theme.text3)).accessibilityHidden(true)
                        Text(verbatim: row.worktree.name + (row.current ? " (here)" : "")).font(.system(size: ChromeMetrics.text(12), weight: .medium))
                            .foregroundStyle(theme.text).lineLimit(1).truncationMode(.middle)
                        Text(verbatim: row.state + (row.others > 0 ? " · +\(row.others)" : "")).font(.system(size: ChromeMetrics.text(11)))
                            .foregroundStyle(theme.text3).lineLimit(1)
                        Spacer(minLength: 4)
                        buttons(row)
                    }
                    if !row.ports.isEmpty {
                        Text(verbatim: (row.moved ? "own ports " : "ports ") + row.ports.joined(separator: ", ")).font(.system(size: ChromeMetrics.text(10.5), design: .monospaced))
                            .foregroundStyle(row.moved ? theme.accentText : theme.text2).lineLimit(1).truncationMode(.tail)
                    }
                    if !row.images.isEmpty {
                        Text(verbatim: row.images.joined(separator: "  ")).font(.system(size: ChromeMetrics.text(10.5))).foregroundStyle(theme.text3).lineLimit(1)
                            .truncationMode(.tail)
                            .help(row.images.joined(separator: "\n"))
                    }
                }
                .padding(.horizontal, 12).padding(.vertical, 4)
                .accessibilityElement(children: .contain)
                .accessibilityIdentifier("docker.worktree." + row.worktree.name)
            }
        }
    }

    @ViewBuilder private func buttons(_ row: DockerWorktreeStacks.Row) -> some View {
        if let project = row.project {
            let verbs = projectVerbs(project)
            if project.status == .stopped {
                small("play.fill", "Up — docker compose up -d in its worktree") { actions.composeUp(.project(project), .ask) }
            } else if let down = verbs.first(where: { $0.title == "Down…" }), down.unavailable == nil {
                small("stop.fill", "Down — asked first") { down.perform() }
            }
            small("arrow.up.right.square", "Open its project") { actions.showProject(project) }
        } else if withCompose.contains(row.worktree.path.path) {
            small("play.fill", "Up — docker compose up -d in its worktree, another worktree's ports or name taken, asked first") {
                actions.composeUp(.checkout(row.worktree.path), .ask)
            }
        }
    }

    private func small(_ symbol: String, _ help: String, _ action: @escaping () -> Void) -> some View {
        Button(action: action) {
            Image(systemName: symbol).font(.system(size: ChromeMetrics.text(10))).frame(width: 20, height: 18).contentShape(Rectangle())
        }
        .buttonStyle(.plain)
        .foregroundStyle(theme.text2)
        .help(help)
        .accessibilityLabel(Text(verbatim: help))
    }
}

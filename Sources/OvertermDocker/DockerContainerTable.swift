import AppKit
import SwiftUI

/// A row of the containers list: a group's own row (a compose project, a
/// test run, the rest), one of its containers, or a service of a project
/// that hasn't run.
package enum DockerTableRow: ResourceTableRow {
    case group(DockerListGroup)
    case container(ContainerSummary, group: DockerListGroup)
    case service(ComposeService, group: DockerListGroup)

    /// The selection's tag, as the page's model keeps it.
    package var id: String {
        switch self {
        case .group(let group): group.id
        case .container(let container, _): container.Id
        case .service(let service, _): DockerPageModel.serviceTag(service)
        }
    }

    package var height: CGFloat {
        switch self {
        case .group: ResourceListMetrics.rowHeight
        case .container, .service: ResourceListMetrics.tallRowHeight
        }
    }

    package var spansColumns: Bool {
        if case .group = self { return true }
        return false
    }

    package var reuseKind: String {
        switch self {
        case .group: "group"
        case .container: "container"
        case .service: "service"
        }
    }

    /// The list's rows: each group's row, then — unless it is folded — its
    /// containers and its services not yet created. Pure.
    package static func rows(_ groups: [DockerListGroup], collapsed: Set<String>) -> [DockerTableRow] {
        ResourceGrouping.rows(
            groups, collapsed: collapsed, id: \.id, header: { .group($0) },
            members: { group in group.containers.map { .container($0, group: group) } + group.services.map { .service($0, group: group) } })
    }
}

/// The containers list: a resource table of one column, each row drawing
/// its own cells under the page's SwiftUI header (`DockerListColumns`).
package typealias DockerContainerTable = ResourceTable<DockerTableRow>

extension DockerTableRow {
    /// What VoiceOver says of the row (A11Y-G3): what it is called and
    /// what it is, its state in the status dot's word, then Docker's own
    /// words — age, image, how much of a project runs. The table puts it
    /// through the secrets filter. Pure.
    package var accessibilityLabel: String {
        switch self {
        case .group(let group):
            if let project = group.project {
                let status = DockerStatusStyle.status(project)
                return ResourceRowLabel.said([
                    project.name, "Compose project", status.word,
                    project.planned ? "not created yet" : "\(project.running) of \(project.expected) running",
                    project.failing.isEmpty ? nil : "\(project.failing.count) failing",
                    project.workingDir.map { "in " + ($0 as NSString).abbreviatingWithTildeInPath },
                ])
            }
            if let session = group.session {
                return ResourceRowLabel.said([
                    "Testcontainers run", session.subtitle, DockerStatusStyle.status(session).word,
                    "\(session.running) of \(session.members.count) running", "started " + UsageFormat.age(session.startedDate),
                ])
            }
            let count = group.containers.count
            return ResourceRowLabel.said(["Other containers", count == 1 ? "1 container" : "\(count) containers"])
        case .container(let container, let group):
            let inProject = group.project != nil || group.session != nil
            let status: String = DockerStatusStyle.status(container)
            return ResourceRowLabel.said([
                DockerContainerRow.title(container, inProject: inProject), "container", DockerStatusStyle.status(container).word,
                status, container.Image,
                group.project.map { "in project " + $0.name },
            ])
        case .service(let service, _):
            let spec = service.spec
            return ResourceRowLabel.said([
                service.name, "service", "not created yet",
                spec?.image ?? spec?.buildContext.map { "built from " + ($0 as NSString).abbreviatingWithTildeInPath },
                "in project " + service.project,
            ])
        }
    }
}

import Foundation

/// What the Docker lists' filter field means: words that must all match,
/// some of them `key:value`, any of them negated with a leading `-`.
///
///     api                    a name, image, project or service holding it
///     name:web               the container's (or service's) name (`n:`)
///     status:running         running, exited, paused, created, restarting,
///                            dead; `up` and `stopped`; healthy, unhealthy
///                            (`state:`; `is:` the same words — flags read
///                            as `is:test`, `is:healthy`, `is:up`)
///     project:shop           the compose project (`p:`)
///     service:db             its service (`s:`)
///     image:postgres         the image (`i:`)
///     port:5432              published or exposed
///     is:test                Testcontainers' (`tc`, `tests`, `testcontainers`)
///     is:unused              on Images, Volumes and Networks: nothing uses
///                            it (`used`; `dangling` an untagged image,
///                            `anonymous` a volume, `builtin` Docker's own
///                            network)
///     session:3f2a           one Testcontainers run, by its session's start
///                            (`tc:`)
///     -status:exited         not exited
///     status:exited|dead     either: `|` inside a value, as on every page
///
/// Pure: `ResourceFilter`'s words, with Docker's keys and their meaning.
package typealias DockerFilter = ResourceFilter<DockerFilterKey>

/// The Docker lists' filter keys, and every name they go by.
package enum DockerFilterKey: String, ResourceFilterKey {
    case text, name, status, project, service, image, port, session

    package static let names: [String: DockerFilterKey] = [
        "name": .name, "n": .name,
        "status": .status, "state": .status, "is": .status,
        "project": .project, "p": .project, "stack": .project,
        "service": .service, "s": .service,
        "image": .image, "i": .image,
        "port": .port,
        "session": .session, "tc": .session,
    ]

    package static var help: [ResourceFilterWord] {
        [
            word(.name, "name", "the container's name"),
            word(
                .status, "status",
                "running, exited, paused, created, restarting, dead; up, stopped; healthy, unhealthy; test (Testcontainers'); on Images, Volumes and Networks unused, used, dangling (an untagged image), anonymous (a volume), builtin (Docker's own network)"
            ),
            word(.project, "project", "the compose project"),
            word(.service, "service", "its compose service"),
            word(.image, "image", "the image"),
            word(.port, "port", "a published or exposed port: port:5432"),
            word(.session, "session", "one Testcontainers run, by its session's start"),
        ]
    }
}

extension ResourceFilter where Key == DockerFilterKey {
    package func matches(_ container: ContainerSummary) -> Bool {
        matchesAny(by: { $0.matches(container) })
    }

    /// A service of a project before it runs: by its compose file's words.
    package func matches(_ service: ComposeService) -> Bool {
        matchesAny(by: { $0.matches(service) })
    }
}

extension ResourceFilter.Term where Key == DockerFilterKey {
    package func matches(_ container: ContainerSummary) -> Bool {
        switch key {
        case .text:
            return [container.name, container.Image, container.composeProject ?? "", container.composeService ?? ""]
                .contains { $0.lowercased().contains(value) } || container.Id.hasPrefix(value)
        case .name:
            return container.name.lowercased().contains(value)
        case .status:
            switch value {
            case "up": return container.state.isUp
            case "stopped", "down": return !container.state.isUp
            case "healthy", "unhealthy", "starting": return container.health == value
            case "test", "tests", "tc", "testcontainers": return Testcontainers.isMember(container)
            default: return container.State.lowercased() == value
            }
        case .project:
            return container.composeProject?.lowercased().contains(value) == true
        case .service:
            return container.composeService?.lowercased().contains(value) == true
        case .image:
            return container.Image.lowercased().contains(value)
        case .port:
            return (container.Ports ?? []).contains { "\($0.PrivatePort)" == value || $0.PublicPort.map { "\($0)" == value } == true }
        case .session:
            return Testcontainers.session(of: container)?.lowercased().hasPrefix(value) == true
        }
    }

    /// Not created: only `stopped` (`down`) is its status.
    package func matches(_ service: ComposeService) -> Bool {
        let image = service.spec?.image ?? ""
        switch key {
        case .text: return [service.name, service.project, image].contains { $0.lowercased().contains(value) }
        case .name: return service.name.lowercased().contains(value)
        case .status: return value == "stopped" || value == "down"
        case .project: return service.project.lowercased().contains(value)
        case .service: return service.name.lowercased().contains(value)
        case .image: return image.lowercased().contains(value)
        case .port: return (service.spec?.ports ?? []).contains { "\($0.target)" == value || $0.published == value }
        case .session: return false
        }
    }
}

// MARK: Images, volumes, networks (DOCK-U3)

extension ResourceFilter where Key == DockerFilterKey {
    /// An image, with the containers made from it.
    package func matches(_ image: ImageSummary, users: [ContainerSummary]) -> Bool {
        matchesAny(by: { $0.matches(image, users: users) })
    }

    /// A volume, with the containers mounting it.
    package func matches(_ volume: VolumeSummary, users: [ContainerSummary]) -> Bool {
        matchesAny(by: { $0.matches(volume, users: users) })
    }

    /// A network, with the containers on it.
    package func matches(_ network: NetworkSummary, members: [ContainerSummary]) -> Bool {
        matchesAny(by: { $0.matches(network, members: members) })
    }
}

extension ResourceFilter.Term where Key == DockerFilterKey {
    /// What `is:` (`status:`) means for something containers use: whether
    /// any does, else a word of its own (`own`), else one of its users'
    /// status. Nil for a word that means nothing here.
    private func used(_ users: [ContainerSummary], own: (String) -> Bool?) -> Bool {
        switch value {
        case "unused": return users.isEmpty
        case "used", "inuse": return !users.isEmpty
        default:
            if let mine = own(value) { return mine }
            return users.contains { matches($0) }
        }
    }

    private func projectOf(_ users: [ContainerSummary], labels: [String: String]?) -> Bool {
        (labels?["com.docker.compose.project"]?.lowercased().contains(value) ?? false)
            || users.contains { $0.composeProject?.lowercased().contains(value) == true }
    }

    package func matches(_ image: ImageSummary, users: [ContainerSummary]) -> Bool {
        let names = image.tags.map { $0.lowercased() }
        switch key {
        case .text: return names.contains { $0.contains(value) } || image.Id.lowercased().contains(value)
        case .name, .image: return names.contains { $0.contains(value) } || (image.isDangling && "<none>".contains(value))
        case .status: return used(users) { $0 == "dangling" ? image.isDangling : nil }
        case .project: return projectOf(users, labels: image.Labels)
        case .service: return users.contains { $0.composeService?.lowercased().contains(value) == true }
        case .port, .session: return users.contains { matches($0) }
        }
    }

    package func matches(_ volume: VolumeSummary, users: [ContainerSummary]) -> Bool {
        let name = volume.Name.lowercased()
        switch key {
        case .text: return name.contains(value) || volume.composeProject?.lowercased().contains(value) == true || volume.Driver.lowercased() == value
        case .name: return name.contains(value)
        case .status: return used(users) { $0 == "anonymous" ? volume.isAnonymous : nil }
        case .project: return projectOf(users, labels: volume.Labels)
        case .service, .image, .port, .session: return users.contains { matches($0) }
        }
    }

    package func matches(_ network: NetworkSummary, members: [ContainerSummary]) -> Bool {
        let name = network.Name.lowercased()
        switch key {
        case .text: return name.contains(value) || network.Driver?.lowercased().contains(value) == true || network.subnet?.contains(value) == true
        case .name: return name.contains(value)
        case .status:
            return used(members) { word -> Bool? in
                switch word {
                case "builtin", "own": return network.isBuiltIn
                case "empty": return members.isEmpty
                case "internal": return network.Internal == true
                default: return nil
                }
            }
        case .project: return projectOf(members, labels: network.Labels)
        case .service, .image, .port, .session: return members.contains { matches($0) }
        }
    }
}

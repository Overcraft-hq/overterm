import Foundation

/// The Docker lists' keys (`ResourceKey`): single letters, only while a
/// list has the keyboard — the terminal never sees them, and a list is
/// where a keystroke can't be text. `?` shows this table. The structural
/// keys mean what they mean on Kubernetes' and Activity's pages (CON-U1):
/// ↩ the detail, Space shows or hides it, Esc closes it, ⌫ removes, `y`
/// the raw view — Inspect here, `i` as before. Pure.
package enum DockerKey: String, ResourceKey {
    case details, toggleDetail, closeDetail, startStop, restart, pause, logs, followLogs, shell, debugShell, client, askAgent, inspect, files, open, database, vulnerabilities, settings, remove,
        composeUp, composeUpFreePorts, composeDown, checkUpdates, rebuild, watch, run, filter, command, cleanUp, containers, images, volumes, networks, builds, models,
        apple, help

    /// The section a digit goes to.
    package var section: DockerPageModel.Section? {
        switch self {
        case .containers: .containers
        case .images: .images
        case .volumes: .volumes
        case .networks: .networks
        case .builds: .builds
        case .models: .models
        case .apple: .apple
        default: nil
        }
    }

    /// The heading `?` lists it under (DISC-U6).
    package var sheetGroup: String? {
        switch self {
        case .details, .toggleDetail, .closeDetail, .filter, .command, .help: "Navigation"
        case .containers, .images, .volumes, .networks, .builds, .models, .apple: "Sections"
        case .composeUp, .composeUpFreePorts, .composeDown, .rebuild, .watch: "Compose"
        case .run, .checkUpdates, .cleanUp: "The page"
        case .startStop, .restart, .pause, .logs, .followLogs, .shell, .debugShell, .client, .askAgent, .inspect, .files, .open, .database,
            .vulnerabilities, .settings, .remove:
            "The selection"
        }
    }

    /// What is pressed: one character, or a key's name.
    package var key: String {
        switch self {
        case .details: "↩"
        case .toggleDetail: "Space"
        case .closeDetail: "Esc"
        case .startStop: "s"
        case .restart: "r"
        case .pause: "p"
        case .logs: "l"
        case .followLogs: "t"
        case .shell: "e"
        case .debugShell: "E"
        case .client: "q"
        case .askAgent: "a"
        case .inspect: "y"
        case .files: "f"
        case .open: "o"
        case .database: "d"
        case .vulnerabilities: "v"
        case .settings: ","
        case .run: "n"
        case .remove: "⌫"
        case .composeUp: "u"
        case .composeUpFreePorts: "U"
        case .composeDown: "D"
        case .checkUpdates: "C"
        case .rebuild: "b"
        case .watch: "w"
        case .filter: "/"
        case .command: ":"
        case .cleanUp: "c"
        case .containers: "1"
        case .images: "2"
        case .volumes: "3"
        case .networks: "4"
        case .builds: "5"
        case .models: "6"
        case .apple: "7"
        case .help: "?"
        }
    }

    /// `i`, Inspect's key until `y` became every page's raw view: still Inspect.
    package var aliases: [String] { self == .inspect ? ["i"] : [] }

    package var title: String {
        switch self {
        case .details: "The detail of the selection — a container's logs, a build's steps"
        case .toggleDetail: "Show or hide the detail"
        case .closeDetail: "Close the detail"
        case .startStop: "Start or stop"
        case .restart: "Restart"
        case .pause: "Pause or unpause"
        case .logs: "Logs"
        case .followLogs: "Follow its logs in a terminal tab — a build's as plain progress"
        case .shell: "A shell in it, in its detail's Terminal tab"
        case .debugShell: "A debug shell beside it — tools for an image with none"
        case .client: "Its own client — psql, mysql, redis-cli, mongosh… — in a terminal tab, signed in from its env"
        case .askAgent: "Ask an agent why the selected container failed — how it ended, its last log lines, its compose service"
        case .inspect: "Inspect — the container's raw JSON, as YAML is Kubernetes' (i too)"
        case .files: "Files — of the selected container or volume"
        case .open: "Open its first port in the browser"
        case .database: "Open a database container in the Database panel"
        case .vulnerabilities: "An image's vulnerabilities — Docker Scout, scanned when you press Scan (a container: its image's)"
        case .settings: "Settings… — its memory, CPUs and restart policy, changed in place"
        case .run: "Run an image — the selected one — in a new container; a model, in a chat in a tab"
        case .remove: "Remove (asks first)"
        case .composeUp: "Compose up, in a terminal tab — one not created yet too; another checkout's ports or name taken, asked first"
        case .composeUpFreePorts: "Compose up on free ports — this checkout's own, an override in Overterm's folder"
        case .composeDown: "Compose down, in a terminal tab (asks first)"
        case .checkUpdates: "Check for updates in the registries — the selected images (all if none), a project's"
        case .rebuild: "Rebuild and start its service — a project's row, all of them — in a terminal tab"
        case .watch: "Compose watch, in a terminal tab — when a service has develop.watch"
        case .filter: "Filter — status:running|paused project:api port:5432 is:test"
        case .command: "A section by name, then a filter — :images, :containers status:running, :/web the section shown"
        case .cleanUp: "Clean Up… — what is unused, listed before it goes"
        case .containers: "Containers"
        case .images: "Images"
        case .volumes: "Volumes"
        case .networks: "Networks"
        case .builds: "Builds"
        case .models: "Models — Docker Model Runner's"
        case .apple: "Apple Containers — Apple's container tool, when it is installed"
        case .help: "These keys"
        }
    }
}

import Foundation

/// The `docker` commands Overterm types into a terminal tab rather than
/// running itself: what takes long, prints as it goes, asks for input or
/// for credentials — `compose up`, a shell in a container, a log followed.
/// The user sees them and can run them again. Pure.
package enum DockerCommands {
    /// What the shell needs to reach Overterm's engine. Nothing when the
    /// shell finds the same one by itself (the CLI's own rules).
    package static func prefix(for endpoint: DockerEndpoint?) -> String {
        guard let endpoint else { return "" }
        switch endpoint.source {
        case "docker.context": return endpoint.context.map { "DOCKER_CONTEXT=\(quote($0)) " } ?? ""
        case "docker.endpoint", "OVERTERM_DOCKER_HOST": return "DOCKER_HOST=\(quote(endpoint.host)) "
        default: return ""
        }
    }

    /// A compose verb for a project Compose knows by its labels, for some
    /// of its services or all. `up`, `pull`, `build`, `run` and `watch`
    /// need the files it came from, and so does any command with profiles
    /// (they are the files'); `down`, `stop`, `restart` and `logs` find it
    /// by name. One before it runs (`planned`) is its folder's files, where
    /// the command runs: no `-p`, no `-f`, so Compose names it from the
    /// files as they are then — a name read earlier may be stale, and `-p`
    /// would make a project of it. Profiles go before the verb, as Compose
    /// takes them. `files`: what to pass for the labels' `config_files` —
    /// `ComposePortStore.files(for:)`, which every caller with files to
    /// read goes through (a stack on ports of its own adds its override).
    package static func compose(
        _ project: ComposeProject, _ verb: String, services: [String] = [], profiles: [String] = [], endpoint: DockerEndpoint? = nil,
        files: [String]? = nil
    ) -> String {
        if project.planned { return compose(name: nil, files: [], verb, services: services, profiles: profiles, endpoint: endpoint) }
        return compose(name: project.name, files: needsFiles(verb, profiles: profiles) ? files ?? project.configFiles : [], verb, services: services, profiles: profiles, endpoint: endpoint)
    }

    /// `docker compose -p <name> -f <file>… --profile <p>… <verb> <service>…`:
    /// a project by the name and the files given — no `-p` when nil.
    package static func compose(
        name: String?, files: [String], _ verb: String, services: [String] = [], profiles: [String] = [], endpoint: DockerEndpoint? = nil
    ) -> String {
        var parts = ["docker", "compose"]
        if let name { parts += ["-p", quote(name)] }
        parts += files.flatMap { ["-f", quote($0)] }
        parts += profiles.flatMap { ["--profile", quote($0)] }
        parts.append(verb)
        parts += services.map(quote)
        return prefix(for: endpoint) + parts.joined(separator: " ")
    }

    /// Whether a compose verb reads the project's files: `up`, `pull`,
    /// `build`, `config`, `create`, `run`, `watch`, and anything with
    /// profiles (they are the files'). `down`, `stop`, `restart` and `logs`
    /// find it by name.
    package static func needsFiles(_ verb: String, profiles: [String] = []) -> Bool {
        let first = verb.split(separator: " ").first.map(String.init) ?? verb
        return !profiles.isEmpty || ["up", "pull", "build", "config", "create", "run", "watch"].contains(first)
    }

    /// A shell in it: bash where there is one, else sh.
    package static func shell(in container: ContainerSummary, endpoint: DockerEndpoint? = nil) -> String {
        prefix(for: endpoint) + "docker exec -it \(quote(container.name)) sh -c 'command -v bash >/dev/null 2>&1 && exec bash || exec sh'"
    }

    /// The same shell for the detail's Terminal tab (`DockerTerminals`):
    /// typed into the pane's own shell, which `exec` replaces — so the
    /// pane's process ends when the container's shell does, and the tab
    /// says so rather than leaving a shell of the Mac's on the Docker
    /// page. The engine's variables go through `env`, which `exec` takes
    /// in every shell.
    package static func embeddedShell(in container: ContainerSummary, endpoint: DockerEndpoint? = nil) -> String {
        let prefix = prefix(for: endpoint)
        let shell = "docker exec -it \(quote(container.name)) sh -c 'command -v bash >/dev/null 2>&1 && exec bash || exec sh'"
        return prefix.isEmpty ? "exec " + shell : "exec env " + prefix + shell
    }

    /// A line run in a container in a terminal tab, for what wants one
    /// (Run in It's Open in a Tab).
    package static func exec(_ line: String, in container: ContainerSummary, endpoint: DockerEndpoint? = nil) -> String {
        prefix(for: endpoint) + "docker exec -it \(quote(container.name)) sh -c \(quote(line))"
    }

    /// A shell with tools beside a container — for an image with none of
    /// its own (distroless, scratch): a toolbox container sharing its
    /// processes and network, its volumes mounted; its own files are at
    /// `/proc/1/root`. Docker Debug's work, without its subscription.
    package static func debugShell(beside container: ContainerSummary, image: String, endpoint: DockerEndpoint? = nil) -> String {
        let name = quote(container.name)
        return prefix(for: endpoint) + "docker run --rm -it --pid container:\(name) --network container:\(name) --volumes-from \(name) \(quote(image))"
    }

    /// Docker Scout on an image: `quickview` (its vulnerabilities, its base
    /// image's), `cves` (each, by package), `recommendations` (a newer
    /// base). It sends the image's packages to Docker's service, so only
    /// when asked, where the user sees it work.
    package static func scout(_ verb: String, image: String, endpoint: DockerEndpoint? = nil) -> String {
        prefix(for: endpoint) + "docker scout \(verb) \(quote(image))"
    }

    package static func followLogs(of container: ContainerSummary, endpoint: DockerEndpoint? = nil) -> String {
        prefix(for: endpoint) + "docker logs -f --tail 200 \(quote(container.name))"
    }

    /// A build's log as plain progress — a running one's followed to its end.
    package static func buildLog(_ build: DockerBuildRecord, endpoint: DockerEndpoint? = nil) -> String {
        prefix(for: endpoint) + "docker buildx history logs " + quote(build.shortRef)
    }

    /// `docker push <image>`: the registry's sign-in is the CLI's (DOCK-G5).
    package static func push(_ image: String, endpoint: DockerEndpoint? = nil) -> String {
        prefix(for: endpoint) + "docker push " + quote(image)
    }

    /// An image's variant for a platform: `docker pull --platform linux/arm64 …`.
    package static func pull(_ image: String, platform: DockerPlatform, endpoint: DockerEndpoint? = nil) -> String {
        prefix(for: endpoint) + "docker pull --platform \(quote(platform.description)) \(quote(image))"
    }

    /// `docker pull a; docker pull b`: each tried, one refused or not.
    package static func pull(_ images: [String], endpoint: DockerEndpoint? = nil) -> String {
        images.map { prefix(for: endpoint) + "docker pull " + quote($0) }.joined(separator: "; ")
    }

    /// What runs an emulated container natively (`DockerEmulation`): a
    /// service its files build (`built`, `ComposeFacts.built`), built
    /// again for `platform` — never pulled, whatever `image:` names it;
    /// any other service's image pulled for it, then the service recreated
    /// alone; a container on its own, its image pulled — making it again
    /// is Run Another Like It's. Compose applies DOCKER_DEFAULT_PLATFORM
    /// only to the services it builds, so a pulled one is pulled first:
    /// the recreate then makes it from the image now there. Not known
    /// whether it builds (`built` nil): recreated with `--build`, nothing
    /// pulled — a pull could put a registry's image in place of a local
    /// build. `reference`: inspect's name for an image the list says by
    /// id. `files`: the project's, as `ComposePortStore.files(for:)` says
    /// them. Nil when its image has no name left to pull.
    package static func native(
        _ container: ContainerSummary, reference: String? = nil, project: ComposeProject?, platform: DockerPlatform, built: Bool?,
        endpoint: DockerEndpoint? = nil, files: [String]? = nil
    ) -> String? {
        let env = "DOCKER_DEFAULT_PLATFORM=\(quote(platform.description)) "
        if let project, let service = container.composeService, DockerEmulation.isService(container) {
            if built != false {
                return env + compose(project, "up -d --no-deps --force-recreate --build", services: [service], endpoint: endpoint, files: files)
            }
            guard let name = DockerPlatform.nameToPull(container, reference: reference) else { return nil }
            return pull(name, platform: platform, endpoint: endpoint) + " && " + env
                + compose(project, "up -d --no-deps --force-recreate", services: [service], endpoint: endpoint, files: files)
        }
        return DockerPlatform.nameToPull(container, reference: reference).map { pull($0, platform: platform, endpoint: endpoint) }
    }

    /// A word as the shell reads it: as it is when it is plain, else in
    /// single quotes.
    package static func quote(_ word: String) -> String {
        let plain = CharacterSet.alphanumerics.union(CharacterSet(charactersIn: "-_./:=@%+,"))
        if !word.isEmpty, word.unicodeScalars.allSatisfy(plain.contains) { return word }
        // A control character is never on the line raw (`ShellWord`).
        if ShellWord.hasControl(word) { return ShellWord.ansiC(word) }
        return "'" + word.replacingOccurrences(of: "'", with: #"'\''"#, options: .literal) + "'"
    }
}

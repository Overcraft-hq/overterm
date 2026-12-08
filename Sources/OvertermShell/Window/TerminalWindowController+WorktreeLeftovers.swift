import AppKit
import Overterm
import OvertermDocker
import OvertermKubernetes

/// FLOW-G8: a worktree's removal — Remove Worktree…, Finish Task's last
/// step, Clean Up Merged — handles what it would leave behind besides its
/// processes: its compose stack, taken down first (asked, in the same
/// question; its volumes only when ticked) through the shared compose path
/// (`ComposePortStore.arguments`), then the ports of its own forgotten and
/// its Kubernetes binding removed, once the folder is gone.
extension TerminalWindowController {
    /// What `worktree` has besides its processes, from the models the app
    /// already has: Docker's projects (nothing when Docker is off), the
    /// port overrides kept for folders in it, its binding.
    package func worktreeLeftovers(_ worktree: Worktree) -> WorktreeLeftovers {
        let real = FileTreeModel.realPath(worktree.path)
        let stacks =
            Settings.shared.dockerEnabled
            ? DockerModel.shared.projects(in: worktree.path).filter { !$0.planned }.map {
                WorktreeLeftovers.Stack(name: $0.name, containers: $0.containers.count, running: $0.running)
            } : []
        return WorktreeLeftovers(
            stacks: stacks, portFolders: WorktreeLeftovers.within(real, ComposePortStore.shared.overrides.keys),
            binding: KubeBindingStore.shared.binding(for: worktree.path)?.said, containers: looseContainers(mounting: [worktree.path.path, real]),
            engine: DockerModel.shared.endpoint?.identity)
    }

    /// DOCK-N9: containers of no stack listed above that bind-mount a folder
    /// in the checkout — from the list Docker's model already has. Only
    /// where a removal needs no more asking: an engine that isn't
    /// production or read-only.
    private func looseContainers(mounting paths: [String]) -> [WorktreeLeftovers.Loose] {
        let docker = DockerModel.shared
        guard Settings.shared.dockerEnabled, docker.engineGuard.map({ $0.gate(.remove) == .none }) ?? true else { return [] }
        let stacks = Set(docker.projects(in: URL(fileURLWithPath: paths[0])).map(\.name))
        return docker.containers.filter { container in
            guard container.composeProject.map({ !stacks.contains($0) }) ?? true else { return false }
            return (container.Mounts ?? []).contains { $0.`Type` == "bind" && $0.Source.map { WorktreeLeftovers.mounts($0, in: paths) } == true }
        }
        .map { WorktreeLeftovers.Loose(id: $0.Id, name: $0.name, running: $0.state.isUp) }
    }

    /// The question's checkboxes, as `WorktreeLeftovers.boxes` says them,
    /// and what reads them at the button; nil when there are none.
    package static func leftoverBoxes(_ leftovers: WorktreeLeftovers) -> (view: NSView, choice: @MainActor () -> WorktreeLeftovers.Choice)? {
        let boxes = leftovers.boxes
        guard !boxes.isEmpty else { return nil }
        let stack = NSStackView()
        stack.orientation = .vertical
        stack.alignment = .leading
        stack.spacing = 4
        var buttons: [(WorktreeLeftovers.Box, NSButton)] = []
        for (box, title, ticked) in boxes {
            let button = NSButton(checkboxWithTitle: title, target: nil, action: nil)
            button.state = ticked ? .on : .off
            button.setAccessibilityIdentifier("worktree.leftover.\(box.rawValue)")
            stack.addArrangedSubview(button)
            buttons.append((box, button))
        }
        stack.frame = NSRect(x: 0, y: 0, width: 420, height: stack.fittingSize.height)
        return (stack, { leftovers.choice(ticked: Set(buttons.filter { $0.1.state == .on }.map(\.0))) })
    }

    /// The removal with what was ticked: each stack down first (a failure
    /// removes nothing), `git worktree remove`, then the records.
    package func removeWorktree(_ worktree: Worktree, force: Bool, repo: URL, leftovers choice: WorktreeLeftovers.Choice) async {
        // A dirty worktree is asked about again before anything is taken down.
        if !force, !(choice.takeDown.isEmpty && choice.removeContainers.isEmpty), await Self.worktreeHasChanges(worktree.path) {
            return removeWorktree(worktree, force: true)
        }
        let endpoint = DockerModel.shared.endpoint
        // Its containers only on the engine they were listed on, still asking nothing more.
        if let why = choice.containerRefusal(
            engineNow: endpoint?.identity, asksNothing: DockerModel.shared.engineGuard.map { $0.gate(.remove) == .none } ?? true)
        {
            return tell("The worktree wasn’t removed", why)
        }
        // Its key now, while the folder resolves to its real path.
        let bound = KubeBindingStore.shared.binding(for: worktree.path)?.checkout
        do {
            try await WorktreeRemoval.run(
                choice,
                down: { name, verb in try await self.takeStackDown(name, verb, endpoint: endpoint, in: repo) },
                remove: { _ = try await Git.run(["worktree", "remove"] + (force ? ["--force"] : []) + [worktree.path.path], in: repo) },
                forget: { ComposePortStore.shared.forget($0) },
                unbind: { if let bound { KubeBindingStore.shared.remove(URL(fileURLWithPath: bound)) } },
                removeContainer: { container in
                    guard DockerModel.shared.endpoint?.identity == choice.engine, let engine = DockerModel.shared.engine else {
                        throw DockerError.unreachable("Docker isn’t answering on the engine its containers were listed on.")
                    }
                    try await engine.remove(container: container.id, force: true)
                })
            // Its checkpoints go with it.
            Checkpoints.shared.pruneGone()
            TaskPortReservations.shared.pruneGone()
            await pruneAgentContainers()
            await worktrees.refresh()
        } catch {
            switch error {
            case .stack(let name, let why):
                tell("“\(name)” wasn’t taken down", "\(why)\n\nThe worktree wasn’t removed.")
            case .container(let name, let why):
                tell("The container “\(name)” wasn’t removed", "\(why)\n\nThe worktree wasn’t removed.")
            case .worktree(let error):
                // git refuses a dirty worktree without --force; offer it.
                if !force, (error as? GitError)?.stderr.contains("--force") == true {
                    removeWorktree(worktree, force: true)
                } else {
                    tell("Couldn’t remove the worktree", error.localizedDescription)
                }
            }
        }
    }

    /// `docker compose -p <name> down`, run here and waited for — not in a
    /// tab, which would sit in the folder about to go. A project already
    /// gone is done. An isolated run or a unit test runs only a scenario's
    /// stand-in `docker`, never the user's.
    private func takeStackDown(_ name: String, _ verb: [String], endpoint: DockerEndpoint?, in folder: URL) async throws {
        guard let project = DockerModel.shared.projects.first(where: { $0.name == name && !$0.planned }) else { return }
        guard !AppEnvironment.isIsolated || DockerCLI.override != nil, let cli = DockerCLI(endpoint: endpoint) else {
            throw DockerError.unreachable("Docker’s command-line tool isn’t there.")
        }
        _ = try await cli.run(ComposePortStore.shared.arguments(project, verb), in: folder, timeout: 120)
        await DockerModel.shared.reload()
    }

    package static func worktreeHasChanges(_ path: URL) async -> Bool {
        let status = try? await Git.run(["status", "--porcelain"], in: path)
        // Unreadable counts as changed: never delete what we couldn't check.
        return status.map { !$0.isEmpty } ?? true
    }
}

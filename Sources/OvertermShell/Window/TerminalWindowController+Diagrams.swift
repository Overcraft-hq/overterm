import AppKit

/// A compose stack as a diagram (NOTE-N9): its services, their images and
/// ports, an arrow for each depends_on — each box linked to the service's
/// line in the compose file. Pure.
package enum ComposeDiagram {
    package static func diagram(_ project: ComposeProject, composeText: String?, composePath: String?) -> DrawingDiagram {
        let services = project.services.filter { !$0.name.isEmpty }
        let nodes = services.map { service -> DrawingDiagram.Node in
            var lines = [service.name]
            if let image = service.spec?.image ?? service.containers.first?.Image, !image.isEmpty {
                lines.append(image)
            } else if let context = service.spec?.buildContext {
                lines.append("built from " + context)
            }
            let ports = self.ports(of: service)
            if !ports.isEmpty { lines.append(ports.prefix(4).joined(separator: ", ") + (ports.count > 4 ? " …" : "")) }
            if !service.containers.isEmpty {
                let running = service.containers.filter { $0.state == .running }.count
                lines.append("\(running) of \(service.containers.count) running")
            }
            let link = composePath.map { path in line(of: service.name, in: composeText).map { "\(path):\($0)" } ?? path }
            return DrawingDiagram.Node(id: "service-" + service.name, lines: lines, link: link)
        }
        let edges = services.flatMap { service in
            Set(service.dependsOn + (service.spec?.dependsOn ?? [])).sorted().map {
                DrawingDiagram.Edge(from: "service-" + service.name, to: "service-" + $0, label: "depends on")
            }
        }
        return DrawingDiagram(title: "Compose: " + project.name, nodes: nodes, edges: edges)
    }

    /// Its ports as the files say them, else as its containers publish them.
    private static func ports(of service: ComposeService) -> [String] {
        if let spec = service.spec, !spec.ports.isEmpty { return spec.ports.map(\.label) }
        var seen: [String] = []
        for port in service.containers.flatMap({ $0.Ports ?? [] }) {
            let label = (port.PublicPort.map { "\($0)→" } ?? "") + "\(port.PrivatePort)" + (port.Type == "tcp" ? "" : "/\(port.Type)")
            if !seen.contains(label) { seen.append(label) }
        }
        return seen
    }

    /// The 1-based line naming `service` under the file's `services:` — the
    /// first key at the services' own indent that is its name.
    package static func line(of service: String, in text: String?) -> Int? {
        guard let text else { return nil }
        let lines = text.components(separatedBy: "\n")
        guard let start = lines.firstIndex(where: { $0.hasPrefix("services:") }) else { return nil }
        var indent: Int?
        for index in (start + 1)..<lines.count {
            let line = lines[index]
            let trimmed = line.trimmingCharacters(in: .whitespaces)
            guard !trimmed.isEmpty, !trimmed.hasPrefix("#") else { continue }
            let depth = line.prefix { $0 == " " }.count
            if depth == 0 { return nil }
            if indent == nil { indent = depth }
            guard depth == indent else { continue }
            var key = String(trimmed.prefix { $0 != ":" })
            if key.count >= 2, let first = key.first, first == "\"" || first == "'", key.last == first { key = String(key.dropFirst().dropLast()) }
            if key == service { return index + 1 }
        }
        return nil
    }
}

extension TerminalWindowController {
    /// View ▸ Notes ▸ Draw This Compose Stack: the checkout's stack Overterm
    /// already read (its running project, else the files' own) as a new
    /// drawing in the vault, opened — nothing asked of Docker for it.
    @objc package func drawComposeStack(_ sender: Any?) {
        guard Settings.shared.notesEnabled else { return }
        let project = (Settings.shared.dockerEnabled ? dockerPanelStack().first : nil) ?? dockerPanel.currentPlan
        guard let project, !project.services.isEmpty else {
            return sayNotes("Overterm hasn't read a compose stack for this checkout yet — show the Docker panel on it first.")
        }
        let file = dockerPanel.composeFile
        let text = file.flatMap { try? String(contentsOf: $0, encoding: .utf8) }
        let path = file.flatMap { NoteCodeReference.relativePath(of: $0, in: diff.root) }
        drawDiagram(ComposeDiagram.diagram(project, composeText: text, composePath: path))
    }

    /// View ▸ Notes ▸ Draw This Terraform Plan: the plan the right slot
    /// shows — its masked model, held in memory — as a new drawing.
    @objc package func drawTerraformPlan(_ sender: Any?) {
        guard Settings.shared.notesEnabled else { return }
        guard let run = terraformPlanPane.run, let plan = run.plan else {
            return sayNotes("No Terraform plan is open — plan a root first, and draw it while its plan shows.")
        }
        let diagram = TerraformDiagram.diagram(plan, root: run.card.path, workspace: run.workspace)
        guard !diagram.nodes.isEmpty else { return sayNotes("This plan changes nothing — there is nothing to draw.") }
        drawDiagram(diagram)
    }

    /// View ▸ Notes ▸ Draw This Kubernetes Tree: the tree the Kubernetes
    /// page's detail read for its Tree tab — nothing asked of the cluster
    /// for it — as a new drawing.
    @objc package func drawKubernetesTree(_ sender: Any?) {
        guard Settings.shared.notesEnabled else { return }
        guard let tree = kubernetesPage.detail?.tree?.tree else {
            return sayNotes("No Kubernetes tree is read yet — open an object's Tree tab on the Kubernetes page first.")
        }
        drawDiagram(KubeDiagram.diagram(tree))
    }

    /// A new drawing of `diagram`, masked, where Obsidian Excalidraw puts
    /// drawings — never over a file that is there — opened in the editor.
    package func drawDiagram(_ diagram: DrawingDiagram) {
        let masked = diagram.masked()
        let notes = self.notes
        Task { @MainActor [weak self] in
            do {
                let url = try await NotesMCP.draw(title: masked.title, elements: masked.skeletons(), folder: nil, notes: notes)
                self?.openNote(url)
            } catch {
                self?.sayNotes("The drawing wasn't made — \((error as? BrowserMCP.ToolError)?.message ?? error.localizedDescription)")
            }
        }
    }
}

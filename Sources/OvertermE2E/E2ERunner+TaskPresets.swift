#if E2E
import AppKit
import Foundation

/// New Task's presets (GIT-N10): kept in Overterm's folder for the
/// repository, never in it; ⌘K offers New Task: <name>, which opens the
/// sheet filled in; a preset's arguments go after Settings ▸ Agents'.
extension E2ERunner {
    func taskPresetChecks(repo: URL) async {
        let preset = TaskPreset(
            name: "E2E fix", base: "main", agent: nil, copy: [".env"], setupCommand: "echo preset-setup", task: "Fix it on {{branch}}")
        let saved: [TaskPreset]
        do {
            saved = try TaskPresetStore.save(preset, for: repo)
        } catch {
            return check("a preset is saved", false, error.localizedDescription)
        }
        check("a preset is saved for the repository", saved.map(\.name) == ["E2E fix"], "\(saved.map(\.name))")
        check(
            "in this run's own support folder",
            AppEnvironment.taskPresetsFile.path.hasPrefix(AppEnvironment.supportDirectory.path)
                && FileManager.default.fileExists(atPath: AppEnvironment.taskPresetsFile.path))
        let status = (try? await Git.run(["status", "--porcelain", "--untracked-files=all"], in: repo)) ?? "unread"
        check("and nothing of it in the repository", status.trimmingCharacters(in: .whitespacesAndNewlines) == "?? .env", status)

        // ⌘K: a row for it, made as the palette opens.
        app.showPalette(nil)
        app.palette.query = "New Task: E2E"
        let row = await eventually(2) { self.app.palette.results.contains { $0.id == "a.newTask.preset.E2E fix" } }
        let found = app.palette.results.first { $0.id == "a.newTask.preset.E2E fix" }
        check("⌘K offers New Task: E2E fix", row && found?.title == "New Task: E2E fix", app.palette.results.map(\.title).joined(separator: ", "))
        check("saying what it starts", found?.subtitle?.contains("runs echo preset-setup") == true, found?.subtitle ?? "nil")
        app.hidePalette()

        // The row's sheet: the preset picked, its fields filled in.
        app.newTask(base: nil, preset: "E2E fix")
        let opened = await eventually(3) { self.window.attachedSheet != nil }
        check("New Task: <name> opens the sheet", opened)
        if let sheet = window.attachedSheet, let content = sheet.contentView {
            let filled = await eventually(3) { Self.accessibilityElementTexts(content).contains { $0.contains("echo preset-setup") } }
            check(
                "with the preset's fields filled in", filled,
                Self.accessibilityElementTexts(content).prefix(40).joined(separator: " | "))
            window.endSheet(sheet)
            check("the sheet closes", await eventually(2) { self.window.attachedSheet == nil })
        }

        // Its arguments after Settings ▸ Agents': the line the tab types.
        let line = app.agentCommand(.claude, in: repo, arguments: "--model e2e\n --verbose").command
        check("a preset's arguments go on the agent's line, as one line", line.contains("claude") && line.contains("--model e2e --verbose"), line)

        do {
            try TaskPresetStore.delete("E2E fix", for: repo)
        } catch {
            check("a preset is forgotten", false, error.localizedDescription)
        }
        check("a preset is forgotten", TaskPresetStore.presets(for: repo).isEmpty)
    }
}
#endif

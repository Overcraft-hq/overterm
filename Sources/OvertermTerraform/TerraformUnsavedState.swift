import Darwin
import Foundation

/// A state Terraform couldn't save. It then writes it to `errored.tfstate`
/// in the folder it ran in, and says itself that another apply "will
/// create a forked state"; where it can't write that file either, it prints
/// the whole state on one line, and that is the only copy there is.
/// The words are Terraform's own (internal/backend/local/backend_apply.go at
/// v1.17.3, the same in OpenTofu's at v1.10.0).
package enum TerraformUnsavedState: Equatable, Sendable {
    /// All of it in `errored.tfstate`, in the root's folder.
    case file
    /// Only in what the apply printed: kept at this path.
    case printed(URL)
    /// Nowhere: it couldn't be serialized.
    case lost
    /// Terraform says it isn't saved, and it isn't to be found: `piece`
    /// where an `errored.tfstate` lies there that isn't a whole state.
    case notFound(piece: Bool)

    /// Where the state belongs that wasn't saved, for what to do about it.
    package struct Place: Equatable, Sendable {
        /// The `http` backend has no workspaces, and refuses to select even `default`.
        package var hasWorkspaces = true
        /// The file that is the state, a local backend's: on the disk that
        /// had no room for `errored.tfstate` it may be cut short too, and
        /// terraform pushes nothing into a state it can't read.
        package var stateFile: String?

        package init(hasWorkspaces: Bool = true, stateFile: String? = nil) {
            self.hasWorkspaces = hasWorkspaces
            self.stateFile = stateFile
        }

        package init(_ backend: TerraformConfigFacts.Backend, workspace: String, root: URL) {
            hasWorkspaces = backend.type != "http"
            stateFile = backend.type == "local" ? TerraformStateIdentity.localStatePath(backend: backend, workspace: workspace, root: root).path : nil
        }

        fileprivate func isCut(_ tool: String) -> String {
            stateFile.map { " If \(tool) can't read the state that is there, \($0) was cut short too: move it aside first, and delete nothing." } ?? ""
        }
    }

    package static let name = "errored.tfstate"
    /// Of its diagnostics, in the order it says them.
    package static let notSaved = "Failed to save state"
    package static let noFile = "Failed to create local state file"
    package static let noDump = "Failed to serialize state"
    package static let notPersisted = "Failed to persist state to backend"
    /// Of the line that is the state (internal/command/views/json_view.go).
    package static let dump = "Emergency state dump"

    /// What lies in `root`, whoever left it: nothing is applied before it
    /// is pushed. A disk that was full leaves a file that is only a piece.
    package static func lying(in root: URL) -> TerraformUnsavedState? {
        let file = root.appendingPathComponent(name)
        var info = stat()
        guard lstat(file.path, &info) == 0 else { return nil }
        let isWhole = (try? Data(contentsOf: file, options: .mappedIfSafe)).map(isWholeState) ?? false
        return isWhole ? .file : .notFound(piece: true)
    }

    /// Whether `json` is a state to its end, as Terraform saves one.
    package static func isWholeState(_ json: Data) -> Bool {
        isState(try? JSONSerialization.jsonObject(with: json))
    }

    private static func isState(_ value: Any?) -> Bool {
        guard let state = value as? [String: Any], let lineage = state["lineage"] as? String else { return false }
        return !lineage.isEmpty && state["serial"] is NSNumber && state["version"] is NSNumber
    }

    /// Whether what an apply printed has all of a state on one of its lines.
    package static func isPrinted(in log: URL) -> Bool {
        guard let log = try? Data(contentsOf: log, options: .mappedIfSafe) else { return false }
        return log.split(separator: UInt8(ascii: "\n")).contains { line in
            guard line.range(of: Data(dump.utf8)) != nil,
                let said = try? JSONSerialization.jsonObject(with: Data(line)) as? [String: Any]
            else { return false }
            return said["@message"] as? String == dump && isState(said["state"])
        }
    }

    /// Why nothing is applied while it lies there.
    package func refusal(tool: String, workspace: String, place: Place = Place()) -> String {
        self == .file
            ? "Terraform couldn't save this root's state: it is in \(Self.name), in the root's folder, and nowhere else. Run \(push(tool, workspace, place)) there and delete the file once that went well, then plan again — another apply before that forks the state.\(place.isCut(tool))"
            : "An \(Self.name) lies in the root's folder that isn't a whole state: don't push it. Terraform couldn't save the state there, so what it made may be in none. Compare \u{201C}\(tool) state list\u{201D} with what is there, import what is missing and delete the file only after that, then plan again."
    }

    /// What an ended apply says of it, in place of "state saved".
    package func sentence(applied: Int, tool: String, workspace: String, place: Place = Place()) -> String {
        switch self {
        case .file:
            "State NOT saved — \(applied) applied. It is in \(Self.name), in the root's folder, and nowhere else: run \(push(tool, workspace, place)) there before planning or applying again, which would fork the state.\(place.isCut(tool)) Every secret of the state is in that file."
        case .printed(let url):
            "State NOT saved — \(applied) applied. Terraform couldn't write \(Self.name) either: the state is only in what it printed, kept at \(url.path) (the line with \u{201C}\(Self.dump)\u{201D}). Save what is under \u{201C}state\u{201D} there as \(Self.name) in the root's folder and run \(push(tool, workspace, place)) before planning or applying again.\(place.isCut(tool)) Every secret of the state is in it."
        case .lost:
            "State NOT saved anywhere — \(applied) applied: what was made is there and in no state, to be imported one by one."
        case .notFound(let piece):
            "State NOT saved — \(applied) applied. Terraform says so, and the state isn't to be found: \(piece ? "the \(Self.name) in the root's folder isn't a whole one, don't push it" : "there is no \(Self.name) in the root's folder"). What was made may be in no state: compare \u{201C}\(tool) state list\u{201D} with what is there, and import what is missing.\(place.isCut(tool))"
        }
    }

    private func push(_ tool: String, _ workspace: String, _ place: Place) -> String {
        // Another may be selected by now, and an empty one takes any state.
        (place.hasWorkspaces ? "\u{201C}\(tool) workspace select \(workspace)\u{201D} and then " : "")
            + "\u{201C}\(tool) state push \(Self.name)\u{201D}"
    }

    /// What an apply that didn't end well has left. `printed`: its stdout
    /// file, copied to `keep` where it holds the only copy — the run's own
    /// folder is deleted, and the next launch's sweep would. That goes
    /// before the file: Terraform prints the state where it couldn't write
    /// that, and a piece of it may lie there all the same.
    package static func found(root: URL, diagnostics: [TerraformDiagnostic], printed: URL, keep: URL) -> TerraformUnsavedState? {
        let summaries = Set(diagnostics.map(\.summary))
        let isSaid = !summaries.isDisjoint(with: [notSaved, noFile, noDump, notPersisted])
        let lying = lying(in: root)
        guard isSaid || lying != nil else { return nil }
        if isPrinted(in: printed) { return .printed(kept(printed, in: keep) ?? printed) }
        if summaries.contains(noDump) { return .lost }
        return lying ?? .notFound(piece: false)
    }

    private static func kept(_ log: URL, in folder: URL) -> URL? {
        do {
            try FileManager.default.createDirectory(at: folder, withIntermediateDirectories: true, attributes: [.posixPermissions: 0o700])
            let kept = folder.appendingPathComponent("unsaved-\(UUID().uuidString.prefix(8).lowercased()).log")
            try FileManager.default.copyItem(at: log, to: kept)
            try FileManager.default.setAttributes([.posixPermissions: 0o600], ofItemAtPath: kept.path)
            return kept
        } catch {
            return nil
        }
    }
}

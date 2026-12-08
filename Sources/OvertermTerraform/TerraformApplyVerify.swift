import Foundation

/// The Verify row under an apply that went through (FLOW-N4): the state
/// read on the person's press, never by itself, and the outputs that lead
/// somewhere — an address, a database's host, a cluster — offered where
/// the apply is. Pure: what the row says from what the read has.
package enum TerraformApplyVerify {
    /// An output with somewhere to go: a sensitive one never is.
    package struct Link: Equatable, Identifiable, Sendable {
        package var output: TerraformState.Output
        package var offers: [TerraformOutputLinks.Offer]

        package var id: String { output.name }
    }

    /// The outputs that offer something, by name; never a sensitive one's.
    package static func links(_ state: TerraformState?) -> [Link] {
        (state?.outputs ?? []).filter { !$0.sensitive }
            .compactMap { output in
                let offers = TerraformOutputLinks.offers(for: output)
                return offers.isEmpty ? nil : Link(output: output, offers: offers)
            }
            .sorted { $0.output.name < $1.output.name }
    }

    /// The row's line: none before the press.
    package static func summary(phase: TerraformStateRead.Phase, resources: Int, outputs: Int, links: Int, workspace: String) -> String {
        switch phase {
        case .preparing, .listing, .reading:
            return "Reading the state of workspace \(workspace)…"
        case .read:
            let found = "\(resources) resource\(resources == 1 ? "" : "s") in workspace \(workspace)"
            let offered: String
            switch (outputs, links) {
            case (0, _): offered = "no outputs"
            case (_, 0): offered = "\(outputs) output\(outputs == 1 ? "" : "s"), none to open"
            default: offered = "\(links) output\(links == 1 ? "" : "s") to open"
            }
            return found + " · " + offered
        case .failed(let why):
            return "Couldn't read the state: " + why
        case .refused(let why):
            return why
        }
    }
}

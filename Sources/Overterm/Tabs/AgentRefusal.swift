import Foundation

/// An agent that isn't started, and why: the file that holds what
/// Overterm denies it couldn't be written. Gemini CLI alone takes its
/// denials from a file (`--admin-policy`); Claude Code's are on its line,
/// opencode's in its variable, and Codex and pi have none, said on the pane.
package struct AgentRefusal: Error, Equatable, Sendable {
    package let agent: Agent
    package let file: String
    /// The system's words.
    package let why: String

    package init(agent: Agent, file: String, why: String) {
        self.agent = agent
        self.file = file
        self.why = why
    }

    /// The pane's words, beside Try Again.
    package var text: String { "\(agent.name) not started: what it is denied couldn't be written" }

    package var help: String {
        "\(agent.productName) takes the commands Overterm denies it from a file, and \((file as NSString).abbreviatingWithTildeInPath) couldn't be written: \(why) Without it, \(agent.productName) could run them. Try Again writes the file and starts it here; what is denied is picked in Settings ▸ Agents."
    }

    /// Try Again with something running in the pane: nothing is typed into it.
    package static let paneBusy = "Something runs in this pane: Try Again once it has ended"
    /// Try Again, and the file couldn't be written once more.
    package static let again = "It still couldn't be written"
    /// Copy for the line of an agent that Overterm wouldn't start itself.
    package static let notCopied = "Not copied: what it is denied couldn't be written"
}

import Foundation

extension AgentLaunchFiles {
    /// Gemini's Terraform deny policy (`TerraformAgentGuard.geminiPolicy`).
    package static func geminiPolicy() -> String? { geminiPolicy(TerraformAgentGuard.denials) }
}

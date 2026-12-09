import Foundation

/// Terraform's part in the shell under it, set once (`OvertermFeatures`).
package enum TerraformFeature {
    package static func install() {
        TerraformEditor.install()
        SettingsSchema.entryFieldsStorage["terraform.roots"] = TerraformRootSettings.fields
        // Settings ▸ Agents' table: the guard's own decision (AGT-N7).
        AgentCapabilities.terraformGuardStorage = { agent in
            let (state, note) = TerraformAgentGuard.support(for: agent, geminiAdminPolicies: AgentLaunchFiles.geminiAdminPoliciesDefined())
            return (state, Settings.shared.terraformAgentWriteGuard ? note : note + " (off now: Settings ▸ Terraform)")
        }
        // The Disk page's Tools: Overterm's own plugin cache, Reveal only —
        // nothing Disk's stage 2 offers removes what stages 0–1 didn't.
        DiskSource.storage.append(
            DiskSource(
                id: "terraform", name: "Terraform", roots: { [AppEnvironment.terraformDirectory.path] },
                isAvailable: { FileManager.default.fileExists(atPath: AppEnvironment.terraformCacheDirectory.path) },
                read: {
                    let path = AppEnvironment.terraformCacheDirectory.path
                    let size = DiskCensus.sized([path], key: "terraform-plugins", seconds: 60)
                    return [
                        DiskSourceRow(
                            id: "plugins", name: "Terraform providers (Overterm's plugin cache)", bytes: size?.bytes, partial: size?.partial ?? false,
                            note: "the providers Overterm's own runs cached — init downloads them again", path: path,
                            why: "Nothing to do here: Reveal it — terraform keeps what a root's lock file names")
                    ]
                }))
        BrowserMCP.featuresStorage.append(
            BrowserMCP.Provider(
                handles: { $0.hasPrefix(TerraformMCP.prefix) }, enabled: { $0.terraformAgentAccess },
                unavailable: "Terraform isn't available to agents — Settings ▸ Terraform.",
                tools: { TerraformMCP.tools }, instructions: { _ in TerraformMCP.instructions },
                call: { name, arguments, context in try await TerraformMCP.call(name, arguments, pane: context.pane) },
                said: { error in TerraformMCP.scrubbed(error.localizedDescription) }))
    }
}

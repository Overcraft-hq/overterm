import Foundation

/// Sets each feature's hooks into the shell under it (`FeatureHooks`):
/// looked up by its Objective-C name the first time a hook is read. In the
/// order the shell lists them (an agent's tools: the API client's, the notes',
/// the databases', Docker's, Kubernetes', Terraform's, Activity's, git's). Sets storage only — reading a hook from here
/// would wait on itself.
@objc(OvertermFeatures)
package final class OvertermFeatures: NSObject {
    @objc package static func install() {
        APIFeature.install()
        NotesFeature.install()
        DatabaseFeature.install()
        DockerFeature.install()
        KubernetesFeature.install()
        TerraformFeature.install()
        ActivityFeature.install()
        DiskFeature.install()
        SimulatorDiskSource.install()
        SimulatorMCP.install(
            scene: { tag in TerminalWindowController.simulatorAgentScene(pane: tag) },
            screens: { TerminalWindowController.simulatorScreens() })
        SettingsPageFeature.install()
        GitMCP.install()
        AgentCoordinationMCP.install()
        AgentHandBackMCP.install()
        AgentShowMCP.install()
        AgentTaskMCP.install()
        MCPAsker.paneCheckoutStorage = { tag in await TerminalWindowController.paneCheckout(tag) }
    }
}

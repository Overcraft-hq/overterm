import Foundation

/// A page that covers the window's body in place of the selected terminal
/// tab, and sits in the strip after the terminal tabs while open
/// (`TabStore.openOverlays`). Not a `Tab`: no terminal, no group, no ⌘1–9.
/// The window wires each from its declaration (`WorkspacePage`).
package enum WorkspaceOverlay: String, Equatable, CaseIterable {
    case settings, docker, kubernetes, terraform, activity, disk, setup, browser, pullRequests

    package var title: String {
        switch self {
        case .settings: "Settings"
        case .docker: "Docker"
        case .kubernetes: "Kubernetes"
        case .terraform: "Terraform"
        case .activity: "Activity"
        case .disk: "Disk"
        case .setup: "Setup"
        case .browser: "Browser"
        case .pullRequests: "Pull Requests"
        }
    }

    /// The SF Symbol in front of its name in the strip.
    package var symbol: String {
        switch self {
        case .settings: "gearshape"
        case .docker: "shippingbox"
        case .kubernetes: "steeringwheel"
        case .terraform: "square.stack.3d.up"
        case .activity: "cpu"
        case .disk: "internaldrive"
        case .setup: "wrench.and.screwdriver"
        case .browser: "globe"
        case .pullRequests: "arrow.triangle.pull"
        }
    }
}

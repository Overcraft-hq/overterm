import XCTest

@testable import Overterm

/// Ghostty's ssh features in Overterm's panes: the setting's line in the
/// overrides, and which launches are the shell integration's `ghostty`.
final class GhosttySSHTests: XCTestCase {
    func testNeitherSetWritesNoLine() {
        XCTAssertNil(ShellIntegrationFeatures.line(base: nil, sshEnv: nil, sshTerminfo: nil))
        XCTAssertFalse(Settings.ghosttyOverrides(values: [:]).contains("shell-integration-features"))
    }

    func testTheLineNamesEveryFeatureOverGhosttysDefaults() {
        XCTAssertEqual(
            ShellIntegrationFeatures.line(base: nil, sshEnv: true, sshTerminfo: true),
            "shell-integration-features = cursor,no-sudo,title,ssh-env,ssh-terminfo,path")
        XCTAssertEqual(
            ShellIntegrationFeatures.line(base: nil, sshEnv: true, sshTerminfo: nil),
            "shell-integration-features = cursor,no-sudo,title,ssh-env,no-ssh-terminfo,path")
    }

    /// A line resets every feature it doesn't name, so the user's own are
    /// written back: their `no-cursor` and `sudo` survive, and an ssh
    /// feature their config turned on stays on unless the setting says off.
    func testTheUsersOwnFeaturesAreKept() {
        let users: ShellIntegrationFeatures = [.sudo, .title, .path, .sshTerminfo]
        XCTAssertEqual(
            ShellIntegrationFeatures.line(base: users, sshEnv: true, sshTerminfo: nil),
            "shell-integration-features = no-cursor,sudo,title,ssh-env,ssh-terminfo,path")
        XCTAssertEqual(
            ShellIntegrationFeatures.line(base: users, sshEnv: nil, sshTerminfo: false),
            "shell-integration-features = no-cursor,sudo,title,no-ssh-env,no-ssh-terminfo,path")
    }

    /// The bits are Ghostty v1.4.0's packed struct, in declaration order.
    func testBitsAreGhosttysOrder() {
        XCTAssertEqual(ShellIntegrationFeatures.ghosttyDefaults.rawValue, 0b100101)
        XCTAssertEqual(ShellIntegrationFeatures.sshEnv.rawValue, 8)
        XCTAssertEqual(ShellIntegrationFeatures.sshTerminfo.rawValue, 16)
    }

    func testTheSettingsReachTheOverrides() {
        let text = Settings.ghosttyOverrides(
            values: [ShellIntegrationFeatures.sshEnvKey: .bool(true), ShellIntegrationFeatures.sshTerminfoKey: .bool(true)],
            shellFeatures: [.cursor, .title])
        XCTAssertTrue(text.contains("shell-integration-features = cursor,no-sudo,title,ssh-env,ssh-terminfo,no-path\n"), text)
        XCTAssertEqual(text.components(separatedBy: "shell-integration-features").count, 2, "one line for both settings")
        let keys = SettingsSchema.all.filter { $0.ghostty == Settings.shellFeaturesOption }.map(\.key)
        XCTAssertEqual(Set(keys), [ShellIntegrationFeatures.sshEnvKey, ShellIntegrationFeatures.sshTerminfoKey])
        let terminfo = SettingsSchema.all.first { $0.key == ShellIntegrationFeatures.sshTerminfoKey }
        XCTAssertTrue(terminfo?.help?.contains("on that host") == true, "says it writes on the remote host")
        XCTAssertNil(terminfo?.defaultValue, "Ghostty's default: the user's config decides")
    }

    func testTheShimRunsOnlySSHActions() {
        let shim = "/Applications/Overterm.app/Contents/MacOS/ghostty"
        XCTAssertEqual(GhosttyCLI.decide(arguments: [shim, "+ssh", "--terminfo=false", "--", "host"]), .run("ssh"))
        XCTAssertEqual(GhosttyCLI.decide(arguments: [shim, "+ssh-cache", "--remove=user@host"]), .run("ssh-cache"))
        XCTAssertEqual(GhosttyCLI.decide(arguments: [shim, "+ssh", "-p", "22", "host", "-h"]), .run("ssh"), "an action wins over -h")
        XCTAssertNotNil(GhosttyCLI.decide(arguments: [shim]).refusal, "a bare ghostty never starts a second app")
        XCTAssertNotNil(GhosttyCLI.decide(arguments: [shim, "+edit-config"]).refusal)
        XCTAssertNotNil(GhosttyCLI.decide(arguments: [shim, "+ssh", "host", "--version"]).refusal, "libghostty reads --version first")
        XCTAssertNotNil(GhosttyCLI.decide(arguments: [shim, "+ssh", "host", "+x"]).refusal, "two actions")
    }

    func testTheAppStartsAsItAlwaysDid() {
        let app = "/Applications/Overterm.app/Contents/MacOS/Overterm"
        XCTAssertEqual(GhosttyCLI.decide(arguments: [app]), .app)
        XCTAssertEqual(GhosttyCLI.decide(arguments: [app, "-NSDocumentRevisionsDebugMode", "YES"]), .app)
        XCTAssertEqual(GhosttyCLI.decide(arguments: [app, "+edit-config"]), .app)
        XCTAssertEqual(GhosttyCLI.decide(arguments: [app, "+ssh", "host"]), .run("ssh"))
        XCTAssertEqual(GhosttyCLI.decide(arguments: [app, "-e", "+ssh"]), .app, "-e ends the search, as libghostty's")
    }
}

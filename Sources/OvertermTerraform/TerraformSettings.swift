import Foundation

/// Where terraform has its own settings from (`TerraformEnvironment.settings`).
/// What they name is read by `TerraformChosen`, which keeps nothing else of them.
package enum TerraformSettings: Hashable, Sendable {
    /// A file that a variable names. Nothing else is read then.
    case named(String)
    /// The person's own, in their home; OpenTofu's too, and its place in `XDG_CONFIG_HOME`.
    case own(home: String, config: String?)

    /// Holds tokens alone (`terraform login` writes it), so it is never opened.
    static let credentials = "credentials.tfrc.json"

    /// The files, those that aren't there among them; nil where a folder of
    /// them can't be read. Blocking.
    func files() -> [String]? {
        switch self {
        case .named(let file): return [file]
        case .own(let home, let config):
            var files = [home + "/.terraformrc", home + "/.tofurc"]
            var folders = [home + "/.terraform.d"]
            if let config {
                files.append(config + "/opentofu/tofurc")
                folders.append(config + "/opentofu")
            }
            for folder in folders {
                do {
                    let names = try FileManager.default.contentsOfDirectory(atPath: folder)
                    files += names.filter { ($0.hasSuffix(".tfrc") || $0.hasSuffix(".tfrc.json")) && $0 != Self.credentials }.sorted().map { folder + "/" + $0 }
                } catch CocoaError.fileReadNoSuchFile {
                    continue
                } catch {
                    return nil
                }
            }
            return files
        }
    }
}

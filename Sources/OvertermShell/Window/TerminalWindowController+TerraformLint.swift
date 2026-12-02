import AppKit

/// Lint (TF-N2): a root's installed scanners — tflint, trivy, checkov —
/// over its files, only on a person's press (the card, the editor's bar,
/// the plan view), never by itself; the findings on the card, in the plan
/// view beside the resources they belong to, and in the editor.
extension TerminalWindowController {
    @discardableResult
    package func lintTerraformRoot(_ card: TerraformRootCard, checkout: URL? = nil) -> TerraformScan? {
        guard let checkout = checkout ?? terraformPanel.checkout else {
            NSSound.beep()
            return nil
        }
        return TerraformScanResults.shared.begin(card: card, checkout: checkout, settingPaths: TerraformScanResults.settingPaths)
    }

    package func lintFromEditor(_ card: TerraformRootCard, checkout: URL) {
        lintTerraformRoot(card, checkout: checkout)
    }
}

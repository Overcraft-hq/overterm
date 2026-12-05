#if E2E
import AppKit
import Foundation

/// The request view's words before and after a send (issue-tracker#82):
/// what Copy as cURL and Prettify say when they can't, the environment in
/// the address bar and the response's summary, asked of the model
/// the view draws from — never a keystroke. Each check puts the request
/// back as it found it.
extension E2ERunner {
    package func apiRequestViewChecks(_ model: APIRequestModel) async {
        let original = model.file.text
        defer { model.update { $0 = BruFile(parsing: original) } }

        // API-U3: the environment beside the URL, and the one a response went to.
        if let workspace = model.workspace, let collection = model.collection {
            let picked = workspace.pickedEnvironment(for: collection)
            check("the address bar names the environment Send uses", model.environmentName == "Local", model.environmentName ?? "none")
            check("…the menu offers its collection's environments", workspace.actions != nil && collection.environments.count == 2)
            check("the response says where it went", model.result?.environmentName == "Local", model.result?.environmentName ?? "none")
            workspace.pickEnvironment("A very long staging environment name", for: collection)
            check(
                "a pick from the chip is the panel's pick too",
                workspace.environmentName == "A very long staging environment name" && model.environmentName == workspace.environmentName)
            check("…and the response still says where it went", model.result?.environmentName == "Local")
            workspace.pickEnvironment(picked, for: collection)
        } else {
            check("the request knows its collection", false)
        }

        // API-U9: said inline, never a beep alone.
        model.update { $0.authMode = .digest }
        model.copyCurl()
        check(
            "Copy as cURL says why it copied nothing", model.curlProblem?.contains(BruFile.AuthMode.digest.title) == true,
            model.curlProblem ?? "nothing said")
        model.update { $0.authMode = .none }
        check("…and the line goes once the request changes", model.curlProblem == nil)
        model.update { $0.setBody(.json, "{\"hello\": }") }
        model.prettifyBody()
        check("Prettify says the JSON's error", model.prettifyProblem?.hasPrefix("Not JSON: ") == true, model.prettifyProblem ?? "nothing said")
        check("…and leaves the body as it was", model.file.body(.json) == "{\"hello\": }")
    }
}
#endif

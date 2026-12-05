#if E2E
import AppKit
import Foundation

/// The request view's words before and after a send (issue-tracker#82):
/// what Copy as cURL and Prettify say when they can't, asked of the model
/// the view draws from — never a keystroke. Each check puts the request
/// back as it found it.
extension E2ERunner {
    package func apiRequestViewChecks(_ model: APIRequestModel) async {
        let original = model.file.text
        defer { model.update { $0 = BruFile(parsing: original) } }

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

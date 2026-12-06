#if E2E
import AppKit
import Foundation

/// The request view's words before and after a send (issue-tracker#82):
/// what Copy as cURL and Prettify say when they can't, the environment in
/// the address bar and the response's summary, the undefined variables
/// under it, a token typed into the file moved to the keychain, a
/// request's own timeout and redirects and a host's certificate, asked of
/// the model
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
            // Its collection's pick, whichever collection the panel shows: the
            // window's checkout may have moved the panel meanwhile.
            check(
                "a pick from the chip is its collection's pick",
                workspace.pickedEnvironment(for: collection) == "A very long staging environment name"
                    && model.environmentName == "A very long staging environment name",
                "\(workspace.pickedEnvironment(for: collection) ?? "none"), \(model.environmentName ?? "none")")
            check("…and the response still says where it went", model.result?.environmentName == "Local")
            workspace.pickEnvironment(picked, for: collection)
        } else {
            check("the request knows its collection", false)
        }

        // API-U4: what isn't defined, said before Send — after a pause in typing.
        check("nothing is undefined with Local picked", await eventually(3) { model.undefinedVariables.isEmpty }, "\(model.undefinedVariables)")
        model.setURL("{{baseUrl}}/echo/{{orderId}}")
        check("a variable nothing defines is named under the address bar", await eventually(3) { model.undefinedVariables == ["orderId"] }, "\(model.undefinedVariables)")
        if let workspace = model.workspace, let collection = model.collection {
            let picked = workspace.pickedEnvironment(for: collection)
            workspace.pickEnvironment(nil, for: collection)
            check(
                "…and with no environment, the environment's too", await eventually(3) { model.undefinedVariables == ["baseUrl", "orderId"] },
                "\(model.undefinedVariables)")
            workspace.pickEnvironment(picked, for: collection)
        }
        model.setURL("{{baseUrl}}/echo")
        check("…and none once it is gone", await eventually(3) { model.undefinedVariables.isEmpty }, "\(model.undefinedVariables)")

        // API-U8: a credential typed into the file, offered to the keychain.
        model.update { file in
            file.authMode = .bearer
            file.setValue("sk_test_e2eTokenValue123", for: "token", in: "auth:bearer")
        }
        if let offer = model.secretOffer(.bearer), let workspace = model.workspace, let collection = model.collection {
            check("a token typed as it is is offered a secret of the environment", offer.environment == "Local", "\(offer)")
            model.moveToSecret(offer)
            check(
                "…moved, the file holds {{token}} and not the value",
                model.file.value("token", in: "auth:bearer") == "{{token}}" && !model.file.text.contains("sk_test_e2eTokenValue123"),
                model.secretNote ?? "")
            check(
                "…and the keychain store holds the value",
                workspace.secrets.value(collection: collection.root, environment: "Local", name: "token") == "sk_test_e2eTokenValue123")
            check("…so it is still sent", (try? model.plan().header("Authorization")) == "Bearer sk_test_e2eTokenValue123")
            check("…and nothing is offered any more", model.secretOffer(.bearer) == nil)
            workspace.secrets.set(nil, collection: collection.root, environment: "Local", name: "token")
            model.secretNote = nil
        } else {
            check("a token typed as it is is offered a secret of the environment", false)
        }
        model.update { $0.authMode = .none }
        model.update { $0.remove("auth:bearer") }

        // API-U7: the request's own timeout and redirects, in Bruno's settings block.
        if let workspace = model.workspace {
            model.update { file in
                file.requestTimeout = 4000
                file.followsRedirects = false
            }
            check(
                "a request's timeout and redirects are Bruno's settings keys",
                model.file.text.contains("  timeout: 4000\n") && model.file.text.contains("  followRedirects: false\n"), model.file.text)
            let options = workspace.setup(for: model.url, file: model.file).options
            check("…and Send uses them over the app's", options.timeout == 4 && !options.followRedirects, "\(options)")
            model.update { file in
                file.requestTimeout = nil
                file.followsRedirects = nil
            }
            check("…back to the app's, the keys go", !model.file.text.contains("timeout:") && !model.file.text.contains("followRedirects"))

            // A host's certificate let through for this collection, said beside the URL.
            model.setURL("https://dev.overterm.test/echo")
            check("the HTTPS host is known before Send", await eventually(3) { model.secureHost == "dev.overterm.test" }, "\(model.resolvedURL?.absoluteString ?? "none")")
            check("its certificate is checked by default", !model.hostExcepted && model.certificateUnchecked == !Settings.shared.apiVerifyTLS)
            model.setHostExcepted(true)
            check("let through, it is said beside the URL", model.hostExcepted && model.certificateUnchecked)
            check(
                "…kept in Overterm's folder, not the collection's",
                FileManager.default.fileExists(atPath: workspace.tls.file.path) && workspace.tls.file.path.hasPrefix(AppEnvironment.supportDirectory.path),
                workspace.tls.file.path)
            check("…and Send takes it unchecked", workspace.setup(for: model.url, file: model.file).options.trusts("dev.overterm.test"))
            model.setHostExcepted(false)
            check("checked again", !model.hostExcepted)
            model.setURL("{{baseUrl}}/echo")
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

import AppKit
import SwiftUI

extension EditorBuffer {
    /// A Bruno request (`.bru`): its form, kept beside the text.
    package var request: APIRequestModel? {
        get { requestPart as? APIRequestModel }
        set { requestPart = newValue }
    }

    /// The file a request's or an environment's form was made for.
    package var apiPartURL: URL? {
        (requestPart as? APIRequestModel)?.url ?? (requestPart as? APIEnvironmentModel)?.url
    }
}

extension EditorViewController {
    /// The window's API client: where a new request's draft lives, and the
    /// collection a saved one goes into.
    package var apiWorkspace: APIWorkspace? {
        get { apiWorkspaceStorage as? APIWorkspace }
        set { apiWorkspaceStorage = newValue }
    }
}

extension APIRequestModel: EditorRequestPart {}

/// The API client's part in the shell under it, set once (`OvertermFeatures`).
package enum APIFeature {
    package static func install() {
        EditorViewController.hooksStorage.attach.append { editor, buffer in editor.attachRequest(buffer) }
        EditorViewController.hooksStorage.requestView.append { editor, buffer in
            if let environment = buffer.requestPart as? APIEnvironmentModel {
                return AnyView(APIEnvironmentView(model: environment, theme: editor.chrome))
            }
            return buffer.request.map { AnyView(APIRequestView(model: $0, theme: editor.chrome)) }
        }
        EditorViewController.hooksStorage.draft.append { editor, buffer, done in
            guard editor.isDraft(buffer) else { return false }
            editor.saveDraft(buffer, then: done)
            return true
        }
        // An environment saved: the secrets it stopped naming leave the keychain now, not before.
        EditorViewController.hooksStorage.didSave.append { _, buffer in
            (buffer.requestPart as? APIEnvironmentModel)?.saved(buffer.storage.string)
        }
        // A new request not saved yet is no file the session reopens.
        EditorViewController.hooksStorage.ephemeral.append { editor, buffer in editor.isDraft(buffer) }
        // A new request closed unsaved is gone, as Postman's tab is.
        EditorViewController.hooksStorage.closed.append { editor, buffer in
            if let url = buffer.url { editor.apiWorkspace?.discardDraft(url) }
            // A WebSocket's tab closed closes the socket — unless another
            // tab here still shows the request.
            // A gRPC request's open stream likewise.
            if let request = buffer.request, request.file.isWebSocket || request.file.isGRPC,
                !editor.buffers.contains(where: { $0 !== buffer && $0.request.map { APIWorkspace.key($0.url) == APIWorkspace.key(request.url) } == true })
            {
                if request.file.isWebSocket { editor.apiWorkspace?.closeWebSocket(request.url) } else { editor.apiWorkspace?.closeGRPCStream(request.url) }
            }
        }
        BrowserMCP.featuresStorage.append(
            BrowserMCP.Provider(
                handles: { $0.hasPrefix("api_") }, enabled: { $0.apiAgentControl },
                unavailable: "The API client isn't available to agents — Settings ▸ API Client.",
                tools: { APIMCP.tools },
                instructions: { _ in
                    "The API client of your checkout's Bruno collection: api_collections lists its requests, api_send runs one with its tests (a gRPC one as gRPC), api_request sends a one-off, api_run runs the collection, api_schema reads a GraphQL or gRPC request's schema, api_compare checks a response against its baseline — use it to check an endpoint you changed."
                },
                call: { name, arguments, context in
                    guard let api = context.api as? AgentAPI else {
                        return BrowserMCP.errorResult("The API client isn't available to agents — Settings ▸ API Client.")
                    }
                    return try await APIMCP.call(name, arguments, api: api)
                }))
    }
}

import Foundation

/// What ✦ hands an agent to write requests or tests (API-N3): where the
/// API is described, the collection to write into, and Bruno's format —
/// the agent writes `.bru` files in the checkout and the person reviews
/// them in Changes. Never a secret: a request is named by its path and
/// its response as agents' tools are told it (`APIMCP.forAgent`). Pure.
package enum APIAgentPrompts {
    /// Bruno's format as the agent needs it: one example request, the
    /// environments and secrets, the variables.
    package static let brunoRules = """
        Bruno's format, as Overterm and Bruno read it:
        - A collection is a folder with bruno.json. Each request is one .bru file; a folder may have a folder.bru (meta { name, seq }).
        - A request file:
          meta {
            name: List users
            type: http
            seq: 1
          }

          get {
            url: {{baseUrl}}/users
            body: none
            auth: inherit
          }

          headers {
            Accept: application/json
          }

          assert {
            res.status: eq 200
          }

          tests {
            test("lists users", function() {
              expect(res.status).to.equal(200);
              expect(res.body).to.be.an("array");
            });
          }
        - A body is a block such as body:json { … } with `body: json` in the method block; `seq` orders requests in their folder.
        - Environments are environments/<Name>.bru with vars { baseUrl: http://localhost:3000 }. A secret is only named, under vars:secret [ token ], and used as {{token}} — never write a credential's value into a file.
        - Use {{baseUrl}} and other {{variables}}, never a literal host.
        """

    /// Writing requests for the checkout's API: the descriptions found,
    /// the collection (or where to make one), what it holds already.
    package static func writeRequests(checkout: URL, collection: BrunoCollection?, sources: [APIDiscovery.Source]) -> String {
        var lines = ["Write Bruno requests (.bru files) for this checkout's API, so they can be sent from Overterm's API client and run with its Runner."]
        if let collection {
            lines.append("Write them into the collection “\(collection.name)” at \(collection.root.path), in folders by resource, with a few tests each.")
            let requests = collection.requests
            if !requests.isEmpty {
                lines.append("It already has \(requests.count == 1 ? "1 request" : "\(requests.count) requests") — don't write those again:")
                lines += requests.prefix(40).map { "- \($0.method ?? "GET") \($0.name)" }
                if requests.count > 40 { lines.append("- … and \(requests.count - 40) more") }
            }
        } else {
            lines.append(
                "The checkout has no collection yet: make one in \(checkout.appendingPathComponent("bruno").path) — a bruno.json ({\"version\": \"1\", \"name\": \"…\", \"type\": \"collection\"}) and environments/Local.bru with baseUrl."
            )
        }
        if sources.isEmpty {
            lines.append("No OpenAPI document was found: read the routes in the code (the router, the controllers) and write a request for each endpoint.")
        } else {
            lines.append("The API is described here — follow it:")
            for source in sources {
                switch source {
                case .file(let url, let kind): lines.append("- \(kind.title): \(url.path)")
                case .server(let base, let spec, let title): lines.append("- \(title), served at \(base.absoluteString): its document is \(spec.absoluteString)")
                }
            }
        }
        lines.append("")
        lines.append(brunoRules)
        lines.append("")
        lines.append("When you are done, say which files you wrote: the user reviews them in Overterm's Changes before committing.")
        return lines.joined(separator: "\n")
    }

    /// Writing tests for one request: its file, and what it answered last,
    /// masked (`report`, as `APIMCP.forAgent` makes it).
    package static func writeTests(name: String, file: URL, report: String?) -> String {
        var lines = [
            "Write tests for the Bruno request “\(name)” in \(file.path): add an assert { } block and a tests { } block to that file — the status, the shape of the body, the fields that matter — and change nothing else in it."
        ]
        if let report {
            lines.append("What it answered last (secrets masked):")
            lines.append("```")
            lines.append(report)
            lines.append("```")
        } else {
            lines.append("It hasn't been sent yet: send it with api_send first to see what it answers.")
        }
        lines.append("Test what should stay true, not values that change each time (ids, timestamps). Then run it with api_send to see the tests pass.")
        lines.append("")
        lines.append(brunoRules)
        return lines.joined(separator: "\n")
    }
}

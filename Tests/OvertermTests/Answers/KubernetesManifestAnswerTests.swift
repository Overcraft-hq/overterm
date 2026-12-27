import Foundation
import XCTest

@testable import OvertermKubernetes

/// Where a text from a cluster quotes a manifest, and so ends, for the Rust
/// side (`SharedAnswers`, docs/rust-answers.md): a message
/// (`KubeHealth.cutAtManifest`) and a list's cell (`cellCutAtManifest`; null,
/// one that stays). What is quoted may be a Secret, whose values under names
/// of their own no masking knows. Every one here is made up.
final class KubernetesManifestAnswerTests: XCTestCase {
    /// As errors quote one: YAML, a list's item, a string's inside, JSON, as Go
    /// prints it, a decoder's piece.
    private let manifests: [String] = [
        "\napiVersion: v1\nkind: Secret\nstringData:\n  pin: hunter22", "\n  apiVersion: v1\n  kind: Secret\n  data:\n    pin: hunter22",
        "\nkind: Secret\nstringData: # its pin\n  pin: hunter22", "\nstringData: \t\n  pin: hunter22", "\nstringData: {pin: hunter22}",
        "\nmetadata:\n  annotations: {pin: hunter22}", "\n- apiVersion: v1\n  stringData: {pin: hunter22}", "\n -\tkind: Secret\n  binaryData:\n   pin: hunter22",
        "\n---\nkind: Secret\nstringData:\n  pin: hunter22", "\n--- # shop\npin: hunter22", "\ndata:{ pin: hunter22}", "\nkind: Shop\nspec: {}\ndata: 3 keys",
        "\n{\"stringData\":{\"pin\":\"hunter22\"}}\nto:", #" {"apiVersion":"v1","data":{"pin":"hunter22"}}"#, #" {"spec":1, "stringData" : { "pin":"hunter22"}}"#,
        #" "{\"data\":{\"pin\":\"hunter22\"}}""#, #" "{\\\"data\\\":{\\\"pin\\\":\\\"hunter22\\\"}}""#, " {\n  \"metadata\": {\n    \"name\": \"shop\"\n  }\n}",
        #" {"kind":"Secret","apiVersion":"v1"}"#, #" "data" "metadata""#, #" &{map["apiVersion":"v1" "data":map["pin":"hunter22"] "kind":"Secret"]}"#,
        " map[apiVersion:v1 data:map[pin:hunter22] kind:Secret]", " Object:map[stringData:map[pin:hunter22]]", " map[data:map[] kind:Shop]",
        #" error found in #10 byte of ...|{"pin":"hunter22"},"kind|..., bigger"#, " error found in #9 byte of ...|=hunter22|...", " error found in # byte of ...|x|...",
    ]

    /// Those that a line's end or a field's place decides.
    private var lines: [String] {
        let ends = ["\n", "\r\n", "\r", "\u{85}", "\u{2028}", "\u{2029}", "\u{0B}", "\u{0C}", #"\n"#, #"\r\n"#, #"\r"#, #"\t"#, " ", ""]
        return ends.flatMap { end -> [String] in
            [
                "it failed\(end)kind: Secret\(end)stringData:\(end)  pin: hunter22", "it failed:\(end)stringData:\(end)pin: hunter22", "ready\(end)data: 3 keys",
                "\(end)kind: Shop\(end)metadata: x", "it failed\(end)---\(end)pin: hunter22",
            ]
        }
    }

    /// What only names a field: a message may lose words over it, a cell none.
    private let named: [String] = [
        "", " ", "sync failed", "data: 3 keys", "kind:x", "kind: Secret", " kind: Secret", "data:", "data: {}", "data: { }", "data: {\n}", "metadata: ok, kind: ok",
        "metadata: x", "bad metadata: x", "the data: none", "kind: Role\nkind: ClusterRole", "kind: Role\nkind: ClusterRole\ndata: x", "---", "--- \nnone", "a -- b", "a --- b", "-- data: x",
        "first\nsecond\n--- \nkind: ConfigMap", "first \n\n \t kind: ConfigMap", "Kind: Secret\nData:\n  pin: x", "kinds: 3, data: 7", "4 (2m ago)", "no matches for kind \"Shop\"",
        "no matches for kind \"Shop\" in version \"acme.example/v1\"", "registry.acme.example:5000/acme/data:1.2", "https://acme.example/kind:\n/data", "https://acme.example/#kind:x",
        "Secret.data of type map[string][]uint8", "mydata:map[pin:x]", "my_data:map[pin:x]", "my-data:map[pin:x]", "édata:map[pin:x]", "data:map[]", "data: map[pin:x]",
        #"{"apiVersion":"apps/v1","kind":"Deployment","name":"web"}"#, #"{"data":[{"secretKey":"pin"}],"metadata":{}}"#, #"{"data":"3 keys"}"#, #"{"data":{}}"#, #"{"data": { } }"#,
        #"{"data":{"a":1}}"#, #"{"data":map[a:1]}"#, #"{"mydata":{"a":1}}"#, #"["kind: Secret","data: {a: b}"]"#, #"["ready\ndata:\n a: b"]"#, "data:\u{A0}{a: b}", "data: |\n  a: b", "data: >-",
        "- data: x", "-data: {a: b}", "* data: {a: b}", "\u{200B}\nkind: Secret", "é\ndata: {ü: ö}", "e\u{301}\ndata:\n a: b", "👩‍👩‍👧\ndata:\n a: b",
    ]

    private var texts: [String] {
        let quoted = manifests.flatMap { manifest in ["", "it failed", "it failed: ", "first\nsecond"].map { $0 + manifest } }
        var seen: Set<[UInt8]> = []
        return (quoted + lines + named).filter { seen.insert(Array($0.utf8)).inserted }
    }

    func testMessages() {
        SharedAnswers.check("kubernetes", "manifest-message", texts.map { SharedAnswers.Case($0, KubeHealth.cutAtManifest($0)) })
    }

    func testCells() {
        SharedAnswers.check("kubernetes", "manifest-cell", texts.map { SharedAnswers.Case($0, (KubeHealth.cellCutAtManifest($0) as Any?) ?? NSNull()) })
    }
}

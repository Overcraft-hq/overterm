import XCTest

@testable import OvertermCore
@testable import OvertermTerraform

/// A type's docs from its provider's schema (TF-N7): `providers schema
/// -json` decoded by allow-list — pure —, the registry's link, the block
/// the caret is in, and the cache: read once, only where the providers may
/// start, again when the lock file changes, bounded.
final class TerraformSchemaDocsTests: XCTestCase {
    static let schema = #"""
        {"format_version":"1.0","provider_schemas":{
          "registry.terraform.io/hashicorp/aws":{
            "provider":{"version":0,"block":{"attributes":{"region":{"type":"string","optional":true}}}},
            "resource_schemas":{"aws_s3_bucket":{"version":0,"block":{
              "description":"Provides an S3 bucket.",
              "attributes":{
                "bucket":{"type":"string","description":"Name of the bucket.","optional":true,"computed":true},
                "arn":{"type":"string","computed":true},
                "tags":{"type":["map","string"],"optional":true},
                "policy":{"type":"string","optional":true,"deprecated":true},
                "acl":{"type":"string","required":true,"sensitive":true},
                "rules":{"nested_type":{"nesting_mode":"list","attributes":{"id":{"type":"string"}}},"optional":true},
                "grant":{"type":["set",["object",{"id":"string","permissions":["set","string"]}]],"optional":true}
              },
              "block_types":{"website":{"nesting_mode":"list","max_items":1,"block":{
                "attributes":{"index_document":{"type":"string","optional":true}},
                "block_types":{"routing":{"nesting_mode":"set","min_items":1,"block":{"attributes":{"prefix":{"type":"string","required":true}}}}}
              }}}
            }}},
            "data_source_schemas":{"aws_s3_bucket":{"version":0,"block":{"attributes":{"bucket":{"type":"string","required":true}}}}}
          },
          "terraform.io/builtin/terraform":{
            "resource_schemas":{"terraform_data":{"version":0,"block":{"attributes":{"input":{"type":"dynamic","optional":true}}}}}
          }
        }}
        """#

    func testSchemaIsDecodedByAllowList() throws {
        let schemas = try TerraformProviderSchemas.decode(Data(Self.schema.utf8))
        XCTAssertEqual(schemas.count, 3)
        let bucket = try XCTUnwrap(schemas.doc(.resource, "aws_s3_bucket"))
        XCTAssertEqual(bucket.provider, "registry.terraform.io/hashicorp/aws")
        XCTAssertEqual(bucket.description, "Provides an S3 bucket.")
        XCTAssertEqual(bucket.arguments.map(\.name), ["acl", "arn", "bucket", "grant", "policy", "rules", "tags"])
        let byName = Dictionary(uniqueKeysWithValues: bucket.arguments.map { ($0.name, $0) })
        XCTAssertEqual(byName["tags"]?.type, "map(string)")
        XCTAssertEqual(byName["grant"]?.type, "set(object({ id = string, permissions = set(string) }))")
        XCTAssertEqual(byName["rules"]?.type, "list(object({ id = string }))")
        XCTAssertTrue(byName["acl"]?.required == true && byName["acl"]?.sensitive == true)
        XCTAssertTrue(byName["arn"]?.isAttributeOnly == true)
        XCTAssertFalse(byName["bucket"]?.isAttributeOnly == true, "optional and computed: may be set")
        XCTAssertEqual(bucket.blocks.map(\.name), ["website"])
        XCTAssertEqual(bucket.blocks.first?.maxItems, 1)
        XCTAssertEqual(bucket.blocks.first?.blocks.first?.arguments.map(\.name), ["prefix"])
        XCTAssertEqual(schemas.doc(.dataSource, "aws_s3_bucket")?.arguments.map(\.name), ["bucket"])
        XCTAssertEqual(schemas.doc(.resource, "terraform_data")?.arguments.first?.type, "dynamic")
        XCTAssertNil(schemas.doc(.resource, "aws_instance"))
    }

    func testNotJSONOrNoSchemasIsSaid() {
        XCTAssertThrowsError(try TerraformProviderSchemas.decode(Data("Error: no".utf8)))
        XCTAssertThrowsError(try TerraformProviderSchemas.decode(Data(#"{"format_version":"1.0"}"#.utf8)))
    }

    func testDescriptionsAreCut() throws {
        let long = String(repeating: "a", count: 5_000)
        let json = #"{"provider_schemas":{"p/q/r":{"resource_schemas":{"r_x":{"block":{"description":"\#(long)"}}}}}}"#
        let doc = try XCTUnwrap(TerraformProviderSchemas.decode(Data(json.utf8)).doc(.resource, "r_x"))
        XCTAssertEqual(doc.description.count, TerraformSchemaDoc.maxDescription + 1)
    }

    func testRegistryLinkOnlyForTheRegistrysProviders() throws {
        let schemas = try TerraformProviderSchemas.decode(Data(Self.schema.utf8))
        XCTAssertEqual(
            schemas.doc(.resource, "aws_s3_bucket")?.registryURL(version: "5.80.0")?.absoluteString,
            "https://registry.terraform.io/providers/hashicorp/aws/5.80.0/docs/resources/s3_bucket")
        XCTAssertEqual(
            schemas.doc(.dataSource, "aws_s3_bucket")?.registryURL(version: nil)?.absoluteString,
            "https://registry.terraform.io/providers/hashicorp/aws/latest/docs/data-sources/s3_bucket")
        XCTAssertNil(schemas.doc(.resource, "terraform_data")?.registryURL(version: nil), "built in: no page")
        let other = TerraformSchemaDoc(kind: .resource, type: "x_y", provider: "registry.opentofu.org/acme/x")
        XCTAssertNil(other.registryURL(version: "1.0.0"))
        let odd = TerraformSchemaDoc(kind: .resource, type: "x_y?a=b", provider: "registry.terraform.io/acme/x")
        XCTAssertNil(odd.registryURL(version: "1.0.0"))
    }

    func testTheBlockTheCaretIsIn() {
        let text = "variable \"a\" {}\n\nresource \"aws_s3_bucket\" \"logs\" {\n  bucket = \"x\"\n}\n\ndata \"aws_s3_bucket\" \"b\" {\n}\n"
        let resource = (text as NSString).range(of: "bucket =").location
        XCTAssertEqual(TerraformSchemaDocs.target(at: resource, in: text)?.kind, .resource)
        XCTAssertEqual(TerraformSchemaDocs.target(at: resource, in: text)?.type, "aws_s3_bucket")
        let data = (text as NSString).range(of: "data").location + 2
        XCTAssertEqual(TerraformSchemaDocs.target(at: data, in: text)?.kind, .dataSource)
        XCTAssertNil(TerraformSchemaDocs.target(at: 3, in: text), "a variable has no docs")
        XCTAssertNil(TerraformSchemaDocs.target(at: (text as NSString).range(of: "\n\n").location + 1, in: text))
    }

    func testWords() throws {
        let schemas = try TerraformProviderSchemas.decode(Data(Self.schema.utf8))
        let bucket = try XCTUnwrap(schemas.doc(.resource, "aws_s3_bucket"))
        XCTAssertEqual(TerraformSchemaDocText.settable(bucket.arguments).map(\.name), ["acl", "bucket", "grant", "policy", "rules", "tags"])
        let acl = try XCTUnwrap(bucket.arguments.first { $0.name == "acl" })
        XCTAssertEqual(TerraformSchemaDocText.flags(acl), "required · sensitive")
        XCTAssertEqual(TerraformSchemaDocText.blockFlags(bucket.blocks[0]), "list · at most one")
        XCTAssertEqual(
            TerraformSchemaDocText.source(.init(doc: bucket, version: "5.80.0")), "hashicorp/aws 5.80.0 · from the installed provider's schema")
    }

    // MARK: The cache

    private final class Calls: @unchecked Sendable {
        private let lock = NSLock()
        private var value = 0
        func add() { lock.withLock { value += 1 } }
        var count: Int { lock.withLock { value } }
    }

    private func root(_ lock: String?) throws -> URL {
        let url = FileManager.default.temporaryDirectory.appendingPathComponent("tf-docs-\(UUID().uuidString)")
        try FileManager.default.createDirectory(at: url, withIntermediateDirectories: true)
        if let lock { try lock.write(to: url.appendingPathComponent(".terraform.lock.hcl"), atomically: true, encoding: .utf8) }
        addTeardownBlock { try? FileManager.default.removeItem(at: url) }
        return url
    }

    @MainActor
    func testReadOnceAgainWhenTheLockFileChangesAndNeverWhereRefused() async throws {
        let docs = TerraformSchemaDocs()
        let calls = Calls()
        docs.read = { _ in
            calls.add()
            return .success(Data(TerraformSchemaDocsTests.schema.utf8))
        }
        docs.refusal = { root, _ in FileManager.default.fileExists(atPath: root.appendingPathComponent(".terraform.lock.hcl").path) ? nil : "it has no .terraform.lock.hcl" }
        let lock = "provider \"registry.terraform.io/hashicorp/aws\" {\n  version = \"5.80.0\"\n}\n"
        let folder = try root(lock)

        guard case .success(let answer) = await docs.doc(.resource, "aws_s3_bucket", root: folder, checkout: folder) else { return XCTFail("no docs") }
        XCTAssertEqual(answer.version, "5.80.0")
        XCTAssertEqual(answer.registryURL?.absoluteString, "https://registry.terraform.io/providers/hashicorp/aws/5.80.0/docs/resources/s3_bucket")
        _ = await docs.doc(.dataSource, "aws_s3_bucket", root: folder, checkout: folder)
        XCTAssertEqual(calls.count, 1, "the schema is read once a root")
        guard case .failure(.unknown) = await docs.doc(.resource, "aws_instance", root: folder, checkout: folder) else { return XCTFail("known?") }
        XCTAssertEqual(calls.count, 1)

        try lock.replacingOccurrences(of: "5.80.0", with: "6.2.0").write(to: folder.appendingPathComponent(".terraform.lock.hcl"), atomically: true, encoding: .utf8)
        guard case .success(let again) = await docs.doc(.resource, "aws_s3_bucket", root: folder, checkout: folder) else { return XCTFail("no docs") }
        XCTAssertEqual(again.version, "6.2.0")
        XCTAssertEqual(calls.count, 2, "a new lock file, read again")

        let bare = try root(nil)
        guard case .failure(.refused(let why)) = await docs.doc(.resource, "aws_s3_bucket", root: bare, checkout: bare) else { return XCTFail("not refused") }
        XCTAssertTrue(why.contains("lock"))
        XCTAssertEqual(calls.count, 2, "the providers never started there")
    }

    @MainActor
    func testAFailureIsKeptAMinuteAndRootsAreBounded() async throws {
        let docs = TerraformSchemaDocs()
        var clock = Date(timeIntervalSince1970: 1_000)
        docs.now = { clock }
        let calls = Calls()
        let fail = Calls()
        docs.refusal = { _, _ in nil }
        docs.read = { _ in
            calls.add()
            if fail.count > 0 { return .failure(.failed("terraform providers schema failed: boom")) }
            return .success(Data(TerraformSchemaDocsTests.schema.utf8))
        }
        fail.add()
        let broken = try root("")
        _ = await docs.doc(.resource, "aws_s3_bucket", root: broken, checkout: broken)
        guard case .failure(.failed) = await docs.doc(.resource, "aws_s3_bucket", root: broken, checkout: broken) else { return XCTFail() }
        XCTAssertEqual(calls.count, 1, "a failure isn't asked again at once")
        clock = clock.addingTimeInterval(TerraformSchemaDocs.failureAge + 1)
        _ = await docs.doc(.resource, "aws_s3_bucket", root: broken, checkout: broken)
        XCTAssertEqual(calls.count, 2)

        let healthy = Calls()
        docs.read = { _ in
            healthy.add()
            return .success(Data(TerraformSchemaDocsTests.schema.utf8))
        }
        var roots: [URL] = []
        for _ in 0..<(TerraformSchemaDocs.maxRoots + 2) {
            let folder = try root("")
            roots.append(folder)
            clock = clock.addingTimeInterval(1)
            _ = await docs.doc(.resource, "aws_s3_bucket", root: folder, checkout: folder)
        }
        XCTAssertEqual(docs.cachedRoots.count, TerraformSchemaDocs.maxRoots)
        XCTAssertFalse(docs.cachedRoots.contains(roots[0].standardizedFileURL.path), "the least recently used goes first")
    }

    @MainActor
    func testFailuresAreBoundedAndAnOversizedSchemaIsNotKept() async throws {
        let docs = TerraformSchemaDocs()
        docs.refusal = { _, _ in "it has no .terraform.lock.hcl" }
        for _ in 0..<(TerraformSchemaDocs.maxFailures + 4) {
            let folder = try root(nil)
            _ = await docs.doc(.resource, "aws_s3_bucket", root: folder, checkout: folder)
        }
        XCTAssertEqual(docs.keptFailures, TerraformSchemaDocs.maxFailures)

        docs.refusal = { _, _ in nil }
        docs.read = { _ in .success(Data(TerraformSchemaDocsTests.schema.utf8)) }
        docs.maxBytes = 10
        let big = try root("")
        guard case .success = await docs.doc(.resource, "aws_s3_bucket", root: big, checkout: big) else { return XCTFail("the press is answered") }
        XCTAssertTrue(docs.cachedRoots.isEmpty, "larger than the whole bound: not kept")
    }
}

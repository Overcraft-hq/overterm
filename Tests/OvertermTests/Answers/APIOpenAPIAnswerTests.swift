import XCTest

@testable import OvertermAPI
@testable import OvertermCore

/// An OpenAPI 3 or Swagger 2 document (JSON) made into requests
/// (`OpenAPIImporter`), for the Rust side (`SharedAnswers`,
/// docs/rust-answers.md).
final class APIOpenAPIAnswerTests: XCTestCase {
    static let petstore = #"""
        {"openapi": "3.0.3", "info": {"title": "Pet Store", "description": "Pets, sold."},
         "servers": [{"url": "https://{env}.pets.test:{port}/v1/", "variables": {"env": {"default": "api"}, "port": {"default": 8443}}}],
         "security": [{"bearer": []}],
         "tags": [{"name": "pets"}, {"name": "store"}, {"name": "unused"}],
         "components": {
           "securitySchemes": {"bearer": {"type": "http", "scheme": "bearer"}, "key": {"type": "apiKey", "in": "query", "name": "api_key"},
                               "basic": {"type": "http", "scheme": "Basic"}, "oauth": {"type": "oauth2"}, "cookie": {"type": "apiKey", "in": "cookie", "name": "sid"},
                               "ref": {"$ref": "#/components/securitySchemes/key"}, "odd": {"type": "mutualTLS"}},
           "parameters": {"Limit": {"name": "limit", "in": "query", "required": true, "schema": {"type": "integer", "default": 20}}},
           "schemas": {
             "Pet": {"type": "object", "required": ["name"], "properties": {"id": {"type": "integer", "readOnly": true}, "name": {"type": "string", "example": "Rex"},
                     "tag": {"$ref": "#/components/schemas/Tag"}, "born": {"type": "string", "format": "date"}, "photos": {"type": "array", "items": {"type": "string", "format": "uri"}},
                     "owner": {"allOf": [{"$ref": "#/components/schemas/Person"}, {"properties": {"vip": {"type": "boolean"}}}]},
                     "kind": {"oneOf": [{"type": "string", "enum": ["dog", "cat"]}, {"type": "integer"}]}, "weight": {"type": "number"}, "nothing": {}}},
             "Tag": {"properties": {"label": {"type": "string", "default": "new"}, "uuid": {"type": "string", "format": "uuid"}}},
             "Person": {"type": "object", "properties": {"email": {"type": "string", "format": "email"}, "seen": {"type": "string", "format": "date-time"}, "url": {"type": "string", "format": "url"}}},
             "Loop": {"type": "object", "properties": {"next": {"$ref": "#/components/schemas/Loop"}}},
             "a/b~c": {"type": "string", "example": "escaped"}}},
         "paths": {
           "/pets": {
             "parameters": [{"$ref": "#/components/parameters/Limit"}, {"name": "X-Trace", "in": "header", "schema": {"type": "string", "example": "t-1"}}],
             "get": {"summary": "List pets", "tags": ["pets"], "parameters": [{"name": "limit", "in": "query", "schema": {"type": "integer", "enum": [5, 10]}},
                     {"name": "sort", "in": "query", "required": true, "example": "name asc&x"}, {"name": "Accept", "in": "header", "schema": {"type": "string"}},
                     {"name": "sid", "in": "cookie"}, {"name": "flag", "in": "query", "required": true, "schema": {"type": "boolean", "example": true}},
                     {"name": "ratio", "in": "query", "schema": {"default": 0.25}}]},
             "post": {"operationId": "createPet", "tags": ["pets", "store"], "security": [{"key": []}],
                      "requestBody": {"content": {"application/json": {"schema": {"$ref": "#/components/schemas/Pet"}}, "application/xml": {"example": "<pet/>"}}},
                      "description": "Adds one.", "deprecated": true}},
           "/pets/{petId}": {
             "get": {"tags": ["pets"], "parameters": [{"name": "petId", "in": "path", "required": true, "schema": {"type": "string", "example": "p 1"}}], "security": []},
             "put": {"summary": "", "operationId": "", "tags": ["pets"], "security": [{}],
                     "requestBody": {"content": {"application/merge-patch+json": {"examples": {"z": {"value": {"z": 1}}, "a": {"value": {"name": "Ann", "tags": ["x"]}}}}}}},
             "delete": {"tags": ["zoo"], "security": [{"oauth": []}, {"bearer": []}]}},
           "/store/{storeId}/orders/{orderId}": {
             "post": {"tags": ["store"], "security": [{"basic": []}],
                      "requestBody": {"content": {"multipart/form-data": {"schema": {"type": "object", "properties": {"file": {"type": "string", "format": "binary"}, "note": {"type": "string"}, "count": {"type": "integer", "default": 3}}}}}}},
             "patch": {"tags": ["store"], "security": [{"cookie": []}],
                       "requestBody": {"content": {"application/x-www-form-urlencoded": {"schema": {"properties": {"a": {"enum": [false]}, "b": {"example": {"k": "v"}}, "c": {"example": [1, "two"]}}}}}}},
             "put": {"security": [{"ref": []}], "requestBody": {"$ref": "#/components/requestBodies/Missing"}},
             "options": {"security": [{"odd": []}], "requestBody": {"content": {"text/plain": {"example": "hello"}}}},
             "trace": {"requestBody": {"content": {"application/octet-stream": {}}}},
             "head": {"requestBody": {"content": {"application/json": {"example": "just a string"}}}}},
           "/loop": {"get": {"requestBody": {"content": {"application/json": {"schema": {"$ref": "#/components/schemas/Loop"}}}}}},
           "/escaped": {"get": {"requestBody": {"content": {"application/json": {"schema": {"$ref": "#/components/schemas/a~1b~0c"}}}}}},
           "/ref": {"$ref": "#/paths/~1loop"},
           "/missing": {"$ref": "#/paths/nowhere"},
           "/external": {"$ref": "other.json#/x"}}}
        """#

    static let documents: [String] = [
        petstore,
        #"""
        {"swagger": "2.0", "info": {"title": "Old"}, "host": "old.test", "basePath": "/api", "schemes": ["http", "https"],
         "consumes": ["application/x-www-form-urlencoded"],
         "securityDefinitions": {"basic": {"type": "basic"}, "key": {"type": "apiKey", "name": "X-Key"}},
         "security": [{"key": []}],
         "paths": {
           "/users/{id}": {"post": {"parameters": [{"name": "id", "in": "path", "type": "integer", "default": 7}, {"name": "body", "in": "body", "schema": {"type": "object", "properties": {"n": {"type": "number", "example": 1.5}}}}]},
                           "put": {"parameters": [{"name": "name", "in": "formData", "type": "string", "required": true}, {"name": "age", "in": "formData", "type": "integer", "default": 3}]},
                           "patch": {"consumes": ["multipart/form-data"], "parameters": [{"name": "name", "in": "formData", "type": "string"}]},
                           "delete": {"parameters": [{"name": "pic", "in": "formData", "type": "file"}], "security": [{"basic": []}]},
                           "get": {"parameters": [{"name": "q", "in": "query", "type": "string", "required": true, "enum": ["a", "b"]}, {"name": "x", "in": "body"}]}}}}
        """#,
        #"{"openapi": "3.1.0", "info": {}, "servers": [{"url": "/relative/"}], "paths": {"/a": {"get": {"responses": {}}}}}"#,
        #"{"openapi": "3.0.0", "paths": {"/": {"get": {"summary": "Root"}}}}"#,
        #"{"openapi": "3.0.0", "info": {"title": "Slash"}, "servers": [{"url": "/"}], "paths": {}}"#,
        #"{"swagger": "2.0", "basePath": "/v2", "paths": {"/x": {"get": {"summary": "\#(String(repeating: "Long title ", count: 15))"}}}}"#,
        #"{"openapi": "3.0.0", "info": {"title": "Types"}, "paths": {"/t": {"post": {"requestBody": {"content": {"application/json": {"schema": {"type": ["object", "null"], "properties": {"a": {"type": "integer"}}, "items": {}}}}}}}}}"#,
        #"{"info": {"title": "Not one"}}"#,
    ]

    static let baseURLs: [(String, String)] = [
        (#"{"openapi": "3.0.0", "info": {"title": "Found"}, "servers": [{"url": "https://prod.test/api/v2"}], "paths": {}}"#, "http://localhost:8080/"),
        (#"{"openapi": "3.0.0", "info": {"title": "Found"}, "servers": [{"url": "/base"}], "paths": {}}"#, "http://localhost:8080"),
        (#"{"openapi": "3.0.0", "info": {"title": "Found"}, "paths": {}}"#, "http://127.0.0.1:3000//"),
        (#"{"openapi": "3.0.0", "info": {"title": "Found"}, "servers": [{"url": "https://h.test"}], "paths": {}}"#, "http://x"),
    ]

    static func folder(_ folder: APIImport.Folder) -> [String: Any] {
        [
            "name": folder.name, "settings": folder.settings?.text ?? NSNull(), "requests": folder.requests.map(\.file.text),
            "folders": folder.folders.map { Self.folder($0) },
        ]
    }

    static func imported(_ text: String, baseURL: String?) -> Any {
        guard let document = APIImport.parseDocument(Data(text.utf8)) else { return "unreadable" }
        guard let imported = try? OpenAPIImporter.make(document, baseURL: baseURL) else { return "refused" }
        return [
            "isOpenAPI": OpenAPIImporter.isOpenAPI(document), "name": imported.name, "root": folder(imported.root),
            "collection": imported.collectionFile?.text ?? NSNull(), "environments": imported.environments.map { [$0.name, $0.file.text] },
            "notes": imported.notes,
        ]
    }

    func testOpenAPIDocumentsMadeIntoRequests() {
        var cases = Self.documents.map { SharedAnswers.Case(["text": $0], Self.imported($0, baseURL: nil)) }
        cases += Self.baseURLs.map { SharedAnswers.Case(["text": $0.0, "baseURL": $0.1], Self.imported($0.0, baseURL: $0.1)) }
        SharedAnswers.check("api", "openapi", cases)
    }
}

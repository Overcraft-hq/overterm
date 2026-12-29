//! A mock's routes from a collection on disk, merged with an OpenAPI
//! document's; the variable Use Mock points; a response saved as an example.

use overterm_api::bru::BruFile;
use overterm_api::collection::Collection;
use overterm_api::example::Example;
use overterm_api::import::parse_json;
use overterm_api::mock::{self, server_variable};

fn write(root: &std::path::Path, path: &str, text: &str) {
    let path = root.join(path);
    std::fs::create_dir_all(path.parent().unwrap()).unwrap();
    std::fs::write(path, text).unwrap();
}

#[test]
fn a_collections_routes_then_an_openapi_documents() {
    let folder = tempfile::tempdir().unwrap();
    let root = folder.path();
    write(root, "bruno.json", r#"{"version": "1", "name": "Shop", "type": "collection"}"#);
    write(root, "users/folder.bru", "meta {\n  name: Users\n}\n");
    write(
        root,
        "users/List.bru",
        "meta {\n  name: List\n  seq: 1\n}\n\nget {\n  url: {{baseUrl}}/users\n}\n",
    );
    write(root, "Socket.bru", "meta {\n  name: Socket\n}\n\nws {\n  url: ws://x\n}\n");
    let collection = Collection::load(root).unwrap();
    let routes = mock::routes_in(&collection);
    let titles: Vec<String> = routes.iter().map(|it| it.title()).collect();
    assert_eq!(titles, ["GET /users"]);
    assert_eq!(routes[0].file.as_deref(), Some("users/List.bru"));
    assert!(routes[0].examples.is_empty());

    let document = parse_json(
        r#"{"openapi": "3.0.0", "paths": {
            "/users": {"get": {"responses": {"200": {"content": {"application/json": {"example": [1]}}}}}},
            "/pets": {"get": {"responses": {"200": {"content": {"application/json": {"example": {}}}}}}}}}"#,
    )
    .unwrap();
    let merged = mock::with_openapi(routes, &document);
    let titles: Vec<String> = merged.iter().map(|it| it.title()).collect();
    assert_eq!(titles, ["GET /users", "GET /pets"]);
    assert_eq!(merged[0].file.as_deref(), Some("users/List.bru"), "the collection's route kept");
    assert_eq!(merged[0].examples.len(), 1, "its examples the document's, having none");
}

#[test]
fn the_server_variable_is_the_one_most_urls_start_with() {
    let urls =
        ["{{host}}/a", "{{ baseUrl }}/b", "{{baseUrl}}/c", "https://x/d", "{{process.env.X}}/e"];
    assert_eq!(server_variable(urls), "baseUrl");
    assert_eq!(server_variable(["{{b}}/x", "{{a}}/y"]), "a", "a tie: the first by name");
    assert_eq!(server_variable(["https://x", "{{$guid}}"]), "baseUrl");
}

#[test]
fn a_response_saved_as_an_example() {
    let mut file = BruFile::parse(
        "meta {\n  name: Make\n}\n\npost {\n  url: {{baseUrl}}/users\n  body: json\n}\n\nheaders {\n  X-Tenant: {{tenant}}\n}\n\nbody:json {\n  {\"name\": \"Ada\"}\n}\n",
    );
    let headers = vec![
        ("Content-Type".to_owned(), "application/json; charset=utf-8".to_owned()),
        ("Set-Cookie".to_owned(), "s=1".to_owned()),
        ("Date".to_owned(), "today".to_owned()),
        ("X-Id".to_owned(), "7".to_owned()),
    ];
    let example =
        Example::of_response("201 Created", &file, 201, "Created", &headers, b"{\"id\":7}");
    assert_eq!(example.url, "{{baseUrl}}/users", "the variables, never their values");
    assert_eq!(example.method, "post");
    assert_eq!(example.mode.as_deref(), Some("json"));
    assert_eq!(example.request_headers[0].value, "{{tenant}}");
    assert_eq!(example.request_body.as_ref().map(|it| it.block.as_str()), Some("body:json"));
    let kept: Vec<&str> = example.response_headers.iter().map(|it| it.key.as_str()).collect();
    assert_eq!(kept, ["Content-Type", "X-Id"]);
    assert_eq!(
        (example.body_type.as_deref(), example.body.as_deref()),
        (Some("json"), Some("{\"id\":7}"))
    );
    let binary = Example::of_response("x", &file, 200, "OK", &[], &[0, 1, 2, 255]);
    assert_eq!(
        (binary.body_type.as_deref(), binary.body.as_deref()),
        (Some("binary"), Some("AAEC/w=="))
    );

    assert_eq!(Example::unique_name("201 Created", &file), "201 Created");
    file.add_example(&example);
    assert_eq!(Example::unique_name("201 Created", &file), "201 Created 2");
    assert_eq!(file.examples()[0].status, Some(201));
}

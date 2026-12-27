//! A cURL command and a `.http` file made into requests, against Swift's
//! `CurlParser` and `HTTPFileImporter` (`Tests/Answers/api`, `APIImportAnswerTests`).

use overterm_answers::{load, text};
use overterm_api::import::ApiImport;
use overterm_api::{curl, http_file, postman, url};
use serde_json::{Value, json};

fn imported(value: &ApiImport) -> Value {
    json!({
        "name": value.name, "root": value.root.name, "folders": value.root.folders.len(),
        "requests": value.root.requests.iter().map(|it| it.file.text()).collect::<Vec<_>>(),
        "collection": value.collection_file.as_ref().map(|it| it.text()),
        "environments": value.environments.iter().map(|it| json!([it.name, it.file.text()])).collect::<Vec<_>>(),
        "notes": value.notes,
    })
}

#[test]
fn curl_commands_made_into_requests() {
    load("api", "curl").check(|input| match curl::parse(text(input, "command")) {
        Ok(file) => json!({ "text": file.text() }),
        Err(problem) => json!({ "error": problem.to_string() }),
    });
}

#[test]
fn the_words_a_curl_command_is_split_into() {
    load("api", "curl-words").check(|input| json!(curl::tokenize(text(input, "command"))));
}

#[test]
fn http_files_made_into_requests() {
    load("api", "http-file")
        .check(|input| imported(&http_file::make(text(input, "text"), "requests")));
}

#[test]
fn the_small_pieces_importers_share() {
    load("api", "import-pieces").check(|input| {
        let pairs = |pairs: Vec<overterm_api::bru::Pair>| {
            pairs.into_iter().map(|it| json!([it.key, it.value])).collect::<Vec<_>>()
        };
        if let Some(it) = input["formPairs"].as_str() {
            json!(pairs(curl::form_pairs(it)))
        } else if let Some(it) = input["displayPath"].as_str() {
            json!(http_file::display_path(it))
        } else if let Some(it) = input["queryPairs"].as_str() {
            json!(pairs(url::query_pairs(it)))
        } else {
            json!(url::path_param_names(text(input, "pathParams")))
        }
    });
}

fn folder(folder: &overterm_api::import::Folder) -> Value {
    json!({
        "name": folder.name, "settings": folder.settings.as_ref().map(|it| it.text()),
        "requests": folder.requests.iter().map(|it| it.file.text()).collect::<Vec<_>>(),
        "folders": folder.folders.iter().map(self::folder).collect::<Vec<_>>(),
    })
}

#[test]
fn postman_collections_made_into_requests() {
    load("api", "postman").check(|input| {
        let Some(document) = overterm_api::import::parse_document(text(input, "text")) else {
            return json!("unreadable");
        };
        let imported = postman::make(&document);
        json!({
            "isPostman": postman::is_postman(&document), "name": imported.name, "root": folder(&imported.root),
            "collection": imported.collection_file.as_ref().map(|it| it.text()),
            "environments": imported.environments.len(), "notes": imported.notes,
        })
    });
    load("api", "postman-scripts").check(|input| json!(postman::translate(text(input, "script"))));
}

#[test]
fn openapi_documents_made_into_requests() {
    load("api", "openapi").check(|input| {
        let Some(document) = overterm_api::import::parse_document(text(input, "text")) else {
            return json!("unreadable");
        };
        let imported = overterm_api::openapi::make(&document, input["baseURL"].as_str());
        json!({
            "isOpenAPI": overterm_api::openapi::is_openapi(&document), "name": imported.name, "root": folder(&imported.root),
            "collection": imported.collection_file.as_ref().map(|it| it.text()),
            "environments": imported.environments.iter().map(|it| json!([it.name, it.file.text()])).collect::<Vec<_>>(),
            "notes": imported.notes,
        })
    });
}

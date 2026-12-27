//! `overterm_database::file_preview` against what Swift's `FilePreview`
//! answered (`Tests/Answers/database`, `DatabaseFilePreviewAnswerTests`).

use overterm_answers::text;
use overterm_database::file_preview::{self, Kind, Preview};
use serde_json::json;

#[test]
fn names() {
    overterm_answers::load("database", "file-preview-names").check(|input| {
        let name = text(input, "name");
        let kind = file_preview::kind(name);
        let said = match &kind {
            Kind::Table(Some(separator)) => format!("table {separator}"),
            Kind::Table(None) => "table lines".into(),
            Kind::Json => "json".into(),
            Kind::Text => "text".into(),
            Kind::Image => "image".into(),
            Kind::Pdf => "pdf".into(),
            Kind::Model(_) => "model".into(),
            Kind::Other => "other".into(),
        };
        json!({"kind": said, "whole": kind.is_whole(), "contentType": file_preview::content_type(name)})
    });
}

#[test]
fn previews() {
    overterm_answers::load("database", "file-previews").check(|input| {
        let bytes: Vec<u8> = input["bytes"]
            .as_array()
            .map(|it| it.iter().map(|b| b.as_u64().unwrap_or(0) as u8).collect())
            .unwrap_or_default();
        match file_preview::make(
            text(input, "name"),
            &bytes,
            input["truncated"].as_bool().unwrap_or(false),
        ) {
            Some(Preview::Text { text, truncated }) => {
                json!({"text": text, "truncated": truncated})
            }
            Some(Preview::Image) => json!("image"),
            Some(Preview::Pdf) => json!("pdf"),
            Some(Preview::Model(_)) => json!("model"),
            Some(Preview::None) => json!("none"),
            None => json!("table"),
        }
    });
}

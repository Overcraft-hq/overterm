//! An object as its server sent it, for somebody who asked to see it so: with who wrote what,
//! and with `kubectl`'s own copy of what was applied.

use overterm_masking::MASK;
use serde_json::Value;

use super::{masking, write};
use crate::object::{APPLIED, Object, Refused};

/// The text of the whole answer to a GET. What looks like a password in an environment is
/// masked in the copy as well. Of a Secret there is none.
pub fn as_served(answer: &[u8]) -> Result<String, Refused> {
    let json: Value = serde_json::from_slice(answer).map_err(|_| Refused::Malformed)?;
    // By the same rules as one that is shown without it.
    Object::of(json.clone())?;
    let mut json = masking(&json);
    if let Some(copy) = json.pointer_mut("/metadata/annotations").and_then(|it| it.get_mut(APPLIED))
    {
        *copy = copied(copy).into();
    }
    Ok(write(&json))
}

/// The copy as it is, unless there is something in it to mask, or nobody can tell.
fn copied(copy: &Value) -> String {
    let text = copy.as_str().unwrap_or("");
    match serde_json::from_str::<Value>(text) {
        Ok(it) if it["kind"] == "Secret" || !it.is_object() => MASK.into(),
        Ok(it) => {
            let masked = masking(&it);
            if masked == it { text.into() } else { masked.to_string() }
        }
        Err(_) => MASK.into(),
    }
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::*;

    fn object(copy: &str) -> Vec<u8> {
        let env = json!([{ "name": "DB_PASSWORD", "value": "hunter22" }]);
        json!({ "apiVersion": "v1", "kind": "Pod",
            "metadata": { "name": "web", "annotations": { (APPLIED): copy },
                "managedFields": [{ "manager": "kubectl" }] },
            "spec": { "containers": [{ "name": "app", "env": env }] } })
        .to_string()
        .into_bytes()
    }

    #[test]
    fn who_wrote_what_is_there_and_no_password() {
        let env =
            json!([{ "name": "DB_PASSWORD", "value": "hunter22" }, { "name": "A", "value": "b" }]);
        let copy = json!({ "kind": "Pod", "spec": { "containers": [{ "env": env }] } });
        let text = as_served(&object(&copy.to_string())).unwrap();
        assert!(text.contains("manager: kubectl") && text.contains("DB_PASSWORD"), "{text}");
        assert!(text.contains("last-applied") && text.contains(r#"\"value\":\"b\""#), "{text}");
        assert!(!text.contains("hunter22"), "{text}");
        // With nothing to mask it is to the letter.
        let text = as_served(&object("{ \"kind\":  \"Pod\" }")).unwrap();
        assert!(text.contains(r#"{ \"kind\":  \"Pod\" }"#), "{text}");
    }

    #[test]
    fn a_copy_that_cant_be_read_is_masked_whole() {
        for copy in
            ["{ \"env\": hunter22", "\"hunter22\"", r#"{"kind":"Secret","data":"hunter22"}"#]
        {
            let text = as_served(&object(copy)).unwrap();
            assert!(!text.contains("hunter22") && text.contains(MASK), "{text}");
        }
        let secret = json!({ "apiVersion": "v1", "kind": "Secret", "metadata": { "name": "a" } });
        assert_eq!(as_served(secret.to_string().as_bytes()), Err(Refused::Secret));
        assert_eq!(as_served(b"[]"), Err(Refused::Malformed));
    }
}

//! Made-up plans and a state, with something secret wherever a real one may have
//! it. The three files are the Mac app's own tests'.
#![allow(dead_code, reason = "each test takes what it needs")]

use overterm_terraform::plan::Plan;
use overterm_terraform::state::State;
use serde_json::{Value, json};

/// As Terraform 1.17.1 wrote it, of a plan of its own `terraform_data` alone.
pub const REAL: &[u8] = include_bytes!("sentinels.json");
/// One written by hand, a secret in each part a plan has.
pub const PLANTED: &[u8] = include_bytes!("plan.json");
pub const STATE: &[u8] = include_bytes!("state.json");

/// In every place of the three where a value stands that must not be shown.
pub const SECRETS: [&str; 3] = ["acme-hunter2-SECRET", "tok-acme-123", "globex-BKPW"];
/// The state's PIN, a number.
pub const PIN: &str = "4242";

pub fn plan(whole: &Value) -> Plan {
    Plan::read(whole.to_string().as_bytes()).unwrap_or_else(|error| panic!("{error}: {whole}"))
}

pub fn state(whole: &Value) -> State {
    State::read(whole.to_string().as_bytes()).unwrap_or_else(|error| panic!("{error}: {whole}"))
}

/// A plan of one resource with this change.
pub fn change(change: Value) -> Value {
    json!({ "format_version": "1.2", "resource_changes": [resource("terraform_data.acme", change)] })
}

pub fn resource(address: &str, change: Value) -> Value {
    let (kind, name) = address.split_once('.').unwrap();
    let name = name.split('[').next().unwrap();
    json!({
        "address": address, "mode": "managed", "type": kind, "name": name,
        "provider_name": "terraform.io/builtin/terraform", "change": change,
    })
}

/// `with`'s keys in `value`, whatever it had there.
pub fn with(mut value: Value, with: Value) -> Value {
    if let (Some(to), Value::Object(from)) = (value.as_object_mut(), with) {
        to.extend(from);
    }
    value
}

pub fn assert_kept_back(said: &str, secrets: &[&str]) {
    for secret in secrets {
        assert!(!said.contains(secret), "{secret} in {said}");
    }
}

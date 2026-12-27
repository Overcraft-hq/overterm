//! MCP authorization's pure parts, against Swift's `MCPAuthChallenge`,
//! `MCPOAuthServerMetadata`, `MCPOAuth` and `MCPOAuthStore`
//! (`Tests/Answers/api`, `APIMCPOAuthAnswerTests`).

use std::sync::Arc;

use overterm_answers::{load, text, texts};
use overterm_api::import::{Json, parse_json, parse_json_fragment};
use overterm_api::mcp_oauth::{
    self, AuthorizationRequest, Challenge, Client, ServerMetadata, Store, TokenContext, Tokens,
};
use overterm_platform::secrets::{MemorySecrets, SecretName, SecretStore};
use serde_json::{Value, json};

fn json(text: &str) -> Json {
    parse_json_fragment(text).expect("JSON")
}

#[test]
fn challenges_and_metadata() {
    load("api", "mcp-oauth-discovery").check(|input| {
        if input.get("challenge").is_some() {
            return Challenge::parse(input["challenge"].as_str()).map_or(Value::Null, |it| {
                json!({ "resourceMetadata": it.resource_metadata, "scope": it.scope, "error": it.error })
            });
        }
        if let Some(text) = input["metadata"].as_str() {
            return ServerMetadata::read(&json(text)).map_or(Value::Null, |it| {
                json!({
                    "issuer": it.issuer, "authorizationEndpoint": it.authorization_endpoint, "tokenEndpoint": it.token_endpoint,
                    "registrationEndpoint": it.registration_endpoint, "codeChallengeMethods": it.code_challenge_methods,
                    "issParameterSupported": it.iss_parameter_supported, "scopesSupported": it.scopes_supported,
                })
            });
        }
        let address = text(input, "url");
        let named = Challenge { resource_metadata: Some("https://named.test/rm".into()), ..Challenge::default() };
        json!({
            "canonical": mcp_oauth::canonical_resource(address),
            "resourceMetadata": mcp_oauth::resource_metadata_urls(address, None),
            "resourceMetadataNamed": mcp_oauth::resource_metadata_urls(address, Some(&named)),
            "serverMetadata": mcp_oauth::server_metadata_urls(address), "allowed": mcp_oauth::is_allowed(address),
            "loopback": mcp_oauth::is_loopback(address),
        })
    });
}

fn issuer_metadata() -> ServerMetadata {
    ServerMetadata {
        issuer: "https://auth.test".into(),
        authorization_endpoint: "https://auth.test/authorize".into(),
        token_endpoint: "https://auth.test/token".into(),
        registration_endpoint: None,
        code_challenge_methods: vec!["S256".into()],
        iss_parameter_supported: true,
        scopes_supported: Vec::new(),
    }
}

/// A double as JSONSerialization writes it: a whole one without its fraction.
fn number(value: f64) -> Value {
    if value.fract() == 0.0 && value.abs() < 1e15 { json!(value as i64) } else { json!(value) }
}

#[test]
fn the_sign_in() {
    let previous = Tokens {
        access_token: "old".into(),
        refresh_token: Some("r0".into()),
        expires_at: None,
        scope: Some("old scope".into()),
        issuer: "https://auth.test".into(),
        token_endpoint: "https://auth.test/token".into(),
        client_id: "c".into(),
        client_secret: None,
        resource: "https://mcp.test/mcp".into(),
    };
    let now = 800_000_000.0;
    load("api", "mcp-oauth-sign-in").check(|input| {
        if let Some(verifier) = input["challengeFor"].as_str() {
            return json!(mcp_oauth::challenge_for(verifier));
        }
        if let Some(bytes) = input["base64URL"].as_array() {
            let bytes: Vec<u8> = bytes.iter().map(|it| u8::try_from(it.as_u64().unwrap_or_default()).unwrap_or_default()).collect();
            return json!(mcp_oauth::base64_url(&bytes));
        }
        if input.get("supported").is_some() {
            let challenge = input["scope"].as_str().map(|scope| Challenge { scope: Some(scope.into()), ..Challenge::default() });
            return json!(mcp_oauth::scope(challenge.as_ref(), &texts(input, "supported")));
        }
        if let Some(endpoint) = input["authorize"].as_str() {
            return json!(mcp_oauth::authorization_url(&AuthorizationRequest {
                endpoint,
                client_id: "client id+1",
                redirect_uri: "http://127.0.0.1:5000/callback?x=1",
                challenge: "ch_al-lenge",
                state: "st=ate&1",
                scope: input["scope"].as_str(),
                resource: "https://mcp.test/mcp",
            }));
        }
        if input.get("advertised").is_some() {
            return json!(mcp_oauth::issuer_accepted(
                input["iss"].as_str(),
                "https://auth.test",
                input["advertised"].as_bool().unwrap_or_default()
            ));
        }
        if let Some(callback) = input["callback"].as_object() {
            let fields: Vec<(String, String)> =
                callback.iter().map(|(k, v)| (k.clone(), v.as_str().unwrap_or_default().to_owned())).collect();
            return match mcp_oauth::code(&fields, "s", &issuer_metadata()) {
                Ok(code) => json!({ "code": code }),
                Err(failure) => json!({ "error": failure.message }),
            };
        }
        if let Some(text) = input["tokens"].as_str() {
            let context = TokenContext {
                now,
                previous: Some(&previous),
                issuer: "https://auth.test",
                token_endpoint: "https://auth.test/token",
                client_id: "c",
                client_secret: Some("secret"),
                resource: "https://mcp.test/mcp",
            };
            return match mcp_oauth::tokens(&json(text), &context) {
                Ok(tokens) => json!({
                    "accessToken": tokens.access_token, "refreshToken": tokens.refresh_token, "expiresAt": tokens.expires_at.map(number),
                    "scope": tokens.scope, "expiringNow": tokens.expiring(now, 60.0),
                    "expiringLater": tokens.expiring(now + 3_590.0, 60.0),
                }),
                Err(failure) => json!({ "error": failure.message }),
            };
        }
        let fields: Vec<(String, String)> = input["form"]
            .as_array()
            .map(|items| {
                items.iter().map(|it| (it[0].as_str().unwrap_or_default().to_owned(), it[1].as_str().unwrap_or_default().to_owned())).collect()
            })
            .unwrap_or_default();
        let borrowed: Vec<(&str, &str)> = fields.iter().map(|(k, v)| (k.as_str(), v.as_str())).collect();
        json!(mcp_oauth::form(&borrowed))
    });
}

#[test]
fn what_the_store_keeps() {
    let memory = Arc::new(MemorySecrets::new());
    let store = Store { secrets: memory.clone() };
    let tokens = Tokens {
        access_token: "acc/ess".into(),
        refresh_token: Some("ref".into()),
        expires_at: Some(800_003_600.25),
        scope: Some("a b".into()),
        issuer: "https://auth.test".into(),
        token_endpoint: "https://auth.test/token".into(),
        client_id: "client".into(),
        client_secret: None,
        resource: "https://mcp.test/mcp".into(),
    };
    store.set_tokens(Some(&tokens), "overterm:remote");
    let bare = Tokens {
        access_token: "a".into(),
        refresh_token: None,
        expires_at: None,
        scope: None,
        issuer: "i".into(),
        token_endpoint: "https://t".into(),
        client_id: "c".into(),
        client_secret: Some("s".into()),
        resource: "r".into(),
    };
    store.set_tokens(Some(&bare), "overterm:bare");
    let client = Client {
        issuer: "https://auth.test".into(),
        client_id: "dyn-1".into(),
        client_secret: Some("sec".into()),
        redirect_uri: Some("http://127.0.0.1:5000/callback".into()),
    };
    store.set_client(Some(&client), "overterm:remote", "https://auth.test");
    let typed = Client {
        issuer: "i".into(),
        client_id: "typed".into(),
        client_secret: None,
        redirect_uri: None,
    };
    store.set_client(Some(&typed), "overterm:remote", "i");
    // Each kept text reads back as what was kept.
    assert_eq!(store.tokens("overterm:remote"), Some(tokens));
    assert_eq!(store.tokens("overterm:bare"), Some(bare));
    assert_eq!(store.client("overterm:remote", "https://auth.test"), Some(client));
    assert_eq!(store.client("overterm:remote", "i"), Some(typed));
    let kept = |server: &str, name: &str| -> Value {
        let key = SecretName::new("Overterm MCP", format!("{server}|{name}"));
        let Ok(Some(secret)) = memory.read(&key) else { return Value::Null };
        serde_json::from_str(secret.expose_text().unwrap_or_default()).unwrap_or(Value::Null)
    };
    load("api", "mcp-oauth-store").check(|input| match text(input, "kept") {
        "tokens" => kept("overterm:remote", "oauth.tokens"),
        "bare tokens" => kept("overterm:bare", "oauth.tokens"),
        "client" => kept("overterm:remote", "oauth.client|https://auth.test"),
        _ => kept("overterm:remote", "oauth.client|i"),
    });
    // What the Swift app kept is read too, its keys in any order.
    let answers = load("api", "mcp-oauth-store");
    let swift = serde_json::to_string(&answers.cases()[0].answer).expect("JSON");
    assert!(parse_json(&swift).is_some());
    assert_eq!(Tokens::from_json(&swift).map(|it| it.access_token), Some("acc/ess".into()));
}

//! How long `scrub` takes over a big text, as a Terraform plan's or a log's:
//!
//! ```sh
//! cargo run --release -p overterm-masking --example measure
//! ```

use std::time::Instant;

fn main() {
    let lines = [
        r#"  "password": "correct horse battery", "user": "jane","#,
        r#"invalid: "{\"token\":\"hunter22\",\"name\":\"web\"}""#,
        "2026-12-27T10:00:00Z GET /api/v1/pods?limit=500 200 12ms",
        "Authorization: Bearer abc.def-fake-token-value",
        "  resource \"aws_instance\" \"web\" { ami = \"ami-0abcdef1234567890\" }",
        "Deployment/acme-storefront-web-7d9f8c6b5d-x2x4z ready",
        "value=Ab3dEfGhIjKlMnOpQrStUvWxYz012345+/AbCdEfGhIjKlMn==",
        "nothing to see here, just a line of words and numbers 12345",
    ];
    let mut text = String::new();
    while text.len() < 8 << 20 {
        for line in lines {
            text.push_str(line);
            text.push('\n');
        }
    }
    let started = Instant::now();
    let rounds = 5;
    let mut kept = 0;
    for _ in 0..rounds {
        kept += overterm_masking::scrub(&text).len();
    }
    let each = started.elapsed() / rounds;
    println!(
        "{} MB scrubbed in {:.1} ms ({:.0} MB/s); {kept} bytes kept",
        text.len() >> 20,
        each.as_secs_f64() * 1000.0,
        (text.len() as f64 / 1_048_576.0) / each.as_secs_f64()
    );
}

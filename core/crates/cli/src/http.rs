//! HTTP to the pane's bridge on this computer, over `overterm-net`.

use std::time::Duration;

use overterm_net::{Address, Cancel, Limits, Net, Request};

use crate::bridge::{Bridge, Transport, Unanswered};

/// Long enough for a call the person is asked about (ten minutes and more).
const TIMEOUT: Duration = Duration::from_secs(15 * 60);

/// HTTP to the bridge on this computer.
pub struct Http(pub Net);

impl Transport for Http {
    fn post(&self, body: &[u8], bridge: &Bridge) -> Result<(u16, Vec<u8>), Unanswered> {
        let address = Address::Tcp {
            host: bridge.address.host.clone(),
            port: bridge.address.port.unwrap_or(80),
        };
        let host = match bridge.address.host.contains(':') {
            true => format!("[{}]", bridge.address.host),
            false => bridge.address.host.clone(),
        };
        let host = bridge.address.port.map_or(host.clone(), |port| format!("{host}:{port}"));
        let path = if bridge.address.path.is_empty() {
            "/".to_owned()
        } else {
            bridge.address.path.clone()
        };
        let request = Request::new(overterm_net::Method::POST, path)
            .header("Content-Type", "application/json")
            .header("Accept", "application/json, text/event-stream")
            .header("User-Agent", "overterm-cli")
            .header("Authorization", format!("Bearer {}", bridge.token))
            .body(body.to_vec());
        let transport =
            self.0.transport(address, host).limits(Limits { body: 64 << 20, timeout: TIMEOUT });
        let response = transport.send_blocking(request, &Cancel::new()).map_err(|_| Unanswered)?;
        Ok((response.status, response.body))
    }
}

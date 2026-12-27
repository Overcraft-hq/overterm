//! What Kafka Connect's and ksqlDB's drivers share (Swift's `KafkaREST`):
//! their REST API over [`Http`] (TLS as the connection's mode, a proxy's
//! path), Basic auth when a user or a password is set — the password from the
//! keychain, never kept anywhere else — and a broker's port said as one.

use std::time::Duration;

use overterm_database::connection::Connection;
use overterm_database::result::DatabaseError;
use overterm_net::{Cancel, Method, Net, Request, Stream};
use serde_json::Value;
use zeroize::Zeroizing;

use crate::http::{Http, Place};

/// A Kafka broker's usual ports: they answer HTTP with Kafka's protocol, then
/// close.
const BROKER_PORTS: [u16; 4] = [9092, 9093, 9094, 29092];

pub struct KafkaRest {
    config: Connection,
    password: Zeroizing<String>,
    pub(crate) http: Http,
}

impl KafkaRest {
    pub fn new(
        net: &Net,
        connection: Connection,
        password: Option<Zeroizing<String>>,
        server_name: Option<&str>,
        timeout: Duration,
    ) -> Result<KafkaRest, DatabaseError> {
        let place = Place::of(&connection);
        let http = Http::new(net, &connection, place, server_name, timeout)?;
        Ok(KafkaRest { config: connection, password: password.unwrap_or_default(), http })
    }

    pub fn config(&self) -> &Connection {
        &self.config
    }

    pub fn request(
        &self,
        method: Method,
        path: &str,
        query: &[(&str, &str)],
        body: Option<&Value>,
        accept: &str,
    ) -> Request {
        let mut request =
            Request::new(method, self.http.path(path, query)).header("Accept", accept);
        if let Some(basic) = Http::basic(&self.config.user, &self.password) {
            request = request.header("Authorization", basic);
        }
        if let Some(body) = body {
            request = request
                .header("Content-Type", "application/json")
                .body(body.to_string().into_bytes());
        }
        request
    }

    /// The answer and its status; a failure to reach the server said as one.
    pub async fn send(&self, request: Request) -> Result<(Vec<u8>, u16), DatabaseError> {
        let response = self.http.send(request).await.map_err(|error| self.broker(error))?;
        if response.status == 401 {
            return Err(self.refused());
        }
        Ok((response.body, response.status))
    }

    /// The answer as it comes.
    pub async fn stream(&self, request: Request, cancel: &Cancel) -> Result<Stream, DatabaseError> {
        self.http.stream(request, cancel).await.map_err(|error| self.broker(error))
    }

    pub fn refused(&self) -> DatabaseError {
        let user = &self.config.user;
        DatabaseError::failed(format!(
            "{} refused {} (401).",
            self.config.kind.title(),
            if user.is_empty() { "the request — it wants a user and a password" } else { user }
        ))
    }

    fn broker(&self, error: DatabaseError) -> DatabaseError {
        let port = self.http.port();
        if BROKER_PORTS.contains(&port) {
            let kind = self.config.kind;
            return DatabaseError::failed(format!(
                "{port} is a Kafka broker's port — {}'s REST API is on {} unless it was moved.",
                kind.title(),
                kind.default_port().unwrap_or(0)
            ));
        }
        error
    }

    pub fn close(&self) {
        self.http.close();
    }
}

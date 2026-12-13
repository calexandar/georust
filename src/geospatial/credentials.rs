use laravel::db;
use serde::{Deserialize, Serialize};

/// Connection details for a PostGIS datastore. The whole value is encrypted at
/// rest, so it never appears in serialized responses.
#[derive(Clone, Serialize, Deserialize, db::Json)]
pub struct PostgisCredentials {
    pub host: String,
    pub port: u16,
    pub database: String,
    pub username: String,
    pub password: String,
    #[serde(default)]
    pub ssl_mode: Option<String>,
}

impl std::fmt::Debug for PostgisCredentials {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        formatter
            .debug_struct("PostgisCredentials")
            .field("host", &self.host)
            .field("port", &self.port)
            .field("database", &self.database)
            .field("username", &self.username)
            .field("password", &"[redacted]")
            .field("ssl_mode", &self.ssl_mode)
            .finish()
    }
}

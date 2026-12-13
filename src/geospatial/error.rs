use std::borrow::Cow;

use crate::geospatial::credentials::PostgisCredentials;

/// A failure that is safe to show to the user. Messages describe the problem
/// and the next step without including passwords or raw connection strings.
#[derive(Debug, thiserror::Error)]
pub enum GeospatialError {
    #[error(
        "Could not reach PostGIS at {host}:{port}. Check that the server is running and the host and port are correct."
    )]
    Connection { host: String, port: u16 },
    #[error("The database server rejected the credentials for user `{username}`.")]
    Authentication { username: String },
    #[error("The database `{database}` does not exist or is not accessible to user `{username}`.")]
    DatabaseMissing { username: String, database: String },
    #[error("The connection succeeded, but PostGIS is not installed in `{database}`.")]
    PostgisUnavailable { database: String },
    #[error("The PostGIS server did not respond in time. Check the server's load and try again.")]
    Timeout,
    #[error("The PostGIS server returned an error: {message}")]
    Database { message: String },
    #[error("The PostGIS connection is not configured correctly: {message}")]
    Configuration { message: String },
    #[error("Could not run {tool}. {message}")]
    Tool { tool: String, message: String },
    #[error("The file could not be inspected. {message}")]
    InvalidDataset { message: String },
    #[error("The source file is no longer available on disk.")]
    MissingFile,
}

impl GeospatialError {
    /// Converts a SQLx failure into a safe message. Callers pass the
    /// credentials so the error can name the host, user, and database it
    /// already knows about without exposing the password.
    pub fn from_sqlx(error: sqlx::Error, credentials: &PostgisCredentials) -> Self {
        if let Some(database) = error.as_database_error() {
            if let Some(code) = database.code() {
                match code.as_ref() {
                    "28P01" | "28000" => {
                        return Self::Authentication {
                            username: credentials.username.clone(),
                        };
                    }
                    "3D000" => {
                        return Self::DatabaseMissing {
                            username: credentials.username.clone(),
                            database: credentials.database.clone(),
                        };
                    }
                    "42501" => {
                        return Self::Configuration {
                            message: format!(
                                "user `{}` does not have permission to read the requested metadata",
                                credentials.username
                            ),
                        };
                    }
                    "42883" => {
                        return Self::PostgisUnavailable {
                            database: credentials.database.clone(),
                        };
                    }
                    _ => {}
                }
            }

            return Self::Database {
                message: safe_text(database.message()),
            };
        }

        match error {
            sqlx::Error::Io(_) | sqlx::Error::Tls(_) => Self::Connection {
                host: credentials.host.clone(),
                port: credentials.port,
            },
            sqlx::Error::PoolTimedOut => Self::Timeout,
            sqlx::Error::Configuration(source) => Self::Configuration {
                message: safe_text(&source.to_string()),
            },
            sqlx::Error::InvalidArgument(message) => Self::Configuration {
                message: safe_text(&message),
            },
            other => Self::Database {
                message: safe_text(&other.to_string()),
            },
        }
    }

    pub fn from_tool(tool: &str, message: impl AsRef<str>) -> Self {
        Self::Tool {
            tool: tool.to_owned(),
            message: safe_text(message.as_ref()),
        }
    }
}

/// Keeps database and tool output short enough for a flash message and strips
/// control characters that would make logs or pages hard to read.
pub fn safe_text(message: &str) -> String {
    let cleaned: Cow<'_, str> = message
        .chars()
        .map(|character| {
            if character.is_control() && character != '\n' && character != '\t' {
                ' '
            } else {
                character
            }
        })
        .collect::<String>()
        .into();

    let trimmed = cleaned.trim();
    if trimmed.chars().count() <= 1_000 {
        trimmed.to_owned()
    } else {
        let mut limited: String = trimmed.chars().take(997).collect();
        limited.push_str("...");
        limited
    }
}

use sha2::{Digest, Sha256};

pub const SCOPES: [&str; 17] = [
    "organizations:read",
    "workspaces:read",
    "workspaces:write",
    "datastores:read",
    "datastores:write",
    "datasets:read",
    "imports:read",
    "imports:write",
    "layers:read",
    "layers:write",
    "styles:read",
    "styles:write",
    "tiles:read",
    "tiles:write",
    "tokens:read",
    "tokens:write",
    "audit:read",
];

pub fn hash(token: &str) -> String {
    hex::encode(Sha256::digest(token.as_bytes()))
}

pub fn generate() -> (String, String) {
    let plain_text = format!("gr_{}", laravel::str::random(40));
    let hashed = hash(&plain_text);

    (plain_text, hashed)
}

pub fn is_known_scope(scope: &str) -> bool {
    scope == "*" || SCOPES.contains(&scope)
}

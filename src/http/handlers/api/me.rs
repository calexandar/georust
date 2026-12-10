use laravel::http::Json;
use laravel::prelude::*;

use crate::http::api::Data;
use crate::http::guards;
use crate::models::User;

pub async fn show(Authenticated(user): Authenticated<User>) -> laravel::Result<Json<Data<serde_json::Value>>> {
    Ok(Json(Data::new(serde_json::json!({
        "user": user,
        "token": {
            "id": guards::token_id()?,
            "organization_id": guards::token_organization_id()?,
            "scopes": guards::token_scopes(),
        },
    }))))
}

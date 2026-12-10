use laravel::auth::{Auth, Authenticated};
use laravel::hash::Password;
use laravel::inertia::{self, Page, props};
use laravel::model::update;
use laravel::prelude::*;

use crate::domain::audit;
use crate::models::User;

pub async fn show(Authenticated(user): Authenticated<User>) -> Page {
    inertia::render("settings/Index", props! { user })
}

#[laravel::input]
#[validate(authenticated)]
pub struct UpdateProfile {
    #[validate(required, max_length(255))]
    pub name: String,
    #[transform(lowercase)]
    #[validate(required, email, unique(User::email, ignore = user))]
    pub email: String,
}

pub async fn update_profile(
    Authenticated(mut user): Authenticated<User>,
    Valid(form): Valid<UpdateProfile>,
) -> laravel::Result<Redirect> {
    let old_email = user.email.clone();

    update!(user {
        name: form.name,
        email: form.email,
    })
    .await?;

    audit::record(
        user.id,
        None,
        "account.profile_updated",
        "user",
        Some(user.id.to_string()),
        serde_json::json!({ "email_from": old_email, "email_to": user.email }),
    )
    .await?;

    inertia::flash("toast", "Profile updated.")?;

    Ok(Redirect::back())
}

#[laravel::input]
#[validate(authenticated)]
pub struct UpdatePassword {
    #[validate(required, current_password)]
    pub current_password: Password,
    #[validate(required, password, confirmed)]
    pub password: Password,
}

pub async fn update_password(
    user: Authenticated<User>,
    auth: Auth<User>,
    Valid(form): Valid<UpdatePassword>,
) -> laravel::Result<Redirect> {
    auth.update_password(&form.password).await?;

    audit::record(
        user.id,
        None,
        "account.password_updated",
        "user",
        Some(user.id.to_string()),
        serde_json::json!({}),
    )
    .await?;

    inertia::flash("toast", "Password updated. Other sessions were signed out.")?;

    Ok(Redirect::back())
}

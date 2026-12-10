use laravel::model::create;

use crate::models::AuditLog;

/// Records a sensitive management action. Audit rows live in the same
/// transaction as the change they describe, so a rolled-back change leaves no
/// misleading history behind.
pub async fn record(
    actor_user_id: u64,
    organization_id: Option<u64>,
    action: &str,
    resource_type: &str,
    resource_id: Option<String>,
    details: serde_json::Value,
) -> laravel::Result<()> {
    create!(AuditLog {
        actor_user_id: Some(actor_user_id),
        organization_id,
        action: action.to_owned(),
        resource_type: resource_type.to_owned(),
        resource_id,
        details,
        ip_address: None,
    })
    .await?;

    Ok(())
}

pub mod audit_logs;
pub mod datasets;
pub mod datastores;
pub mod imports;
pub mod layer_styles;
pub mod layers;
pub mod me;
pub mod organizations;
pub mod styles;
pub mod tile_seeds;
pub mod tokens;
pub mod workspaces;

use crate::http::guards;

/// A token is scoped to one organization. A request for another organization
/// is treated as missing so the API does not reveal whether it exists.
pub fn ensure_token_organization(organization_id: u64) -> laravel::Result<()> {
    if guards::token_organization_id()? == organization_id {
        Ok(())
    } else {
        Err(laravel::abort(404))
    }
}

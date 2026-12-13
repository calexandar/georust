use laravel::model::{create, update};
use laravel::validation::invalid;

use crate::domain::audit;
use crate::geospatial::{DatasetKind, DatasetSource};
use crate::jobs::RunImport;
use crate::models::{Dataset, Datastore, DatastoreKind, Import, ImportStatus};

/// Creates an import after checking that the dataset and target are compatible
/// and that no other import is already active for the dataset. The target
/// names are normalized to safe PostgreSQL identifiers.
pub async fn create(
    actor_user_id: u64,
    organization_id: u64,
    dataset: &Dataset,
    target: &Datastore,
    target_schema: Option<&str>,
    target_table: Option<&str>,
) -> laravel::Result<Import> {
    if dataset.kind != DatasetKind::Vector {
        invalid!(target_datastore_id => "Only vector datasets can be imported into PostGIS.");
    }

    if !matches!(dataset.source.0, DatasetSource::File { .. }) {
        invalid!(target_datastore_id => "Only file-backed datasets can be imported in this phase.");
    }

    if target.kind != DatastoreKind::Postgis {
        invalid!(target_datastore_id => "Choose a PostGIS datastore as the import target.");
    }

    if target.organization_id != organization_id {
        invalid!(target_datastore_id => "The target datastore belongs to another organization.");
    }

    if has_active_import(dataset.id).await? {
        invalid!(target_datastore_id => "An import is already queued or running for this dataset.");
    }

    let schema = sanitize_identifier(target_schema.unwrap_or("public"), "public");
    let table = sanitize_identifier(target_table.unwrap_or(&dataset.name), "import");

    let import = create!(Import {
        dataset_id: dataset.id,
        target_datastore_id: target.id,
        status: ImportStatus::Pending,
        target_schema: schema,
        target_table: table,
        progress: 0,
    })
    .await?;

    audit::record(
        actor_user_id,
        Some(organization_id),
        "import.created",
        "import",
        Some(import.id.to_string()),
        serde_json::json!({
            "dataset_id": dataset.id,
            "target_datastore_id": target.id,
            "target_schema": import.target_schema,
            "target_table": import.target_table,
        }),
    )
    .await?;

    RunImport { import_id: import.id }.dispatch().await?;

    Ok(import)
}

pub async fn cancel(actor_user_id: u64, organization_id: u64, import: &Import) -> laravel::Result<Import> {
    let changed = update!(Import::query()
        .filter(Import::id.eq(import.id))
        .filter(Import::status.eq(ImportStatus::Pending) | Import::status.eq(ImportStatus::Running))
    {
        status: ImportStatus::Cancelled,
        finished_at: Some(laravel::now().timestamp()),
    })
    .await?;

    if changed == 0 {
        invalid!(import => "This import has already finished and cannot be cancelled.");
    }

    audit::record(
        actor_user_id,
        Some(organization_id),
        "import.cancelled",
        "import",
        Some(import.id.to_string()),
        serde_json::json!({ "dataset_id": import.dataset_id }),
    )
    .await?;

    Import::find_or_fail(import.id).await
}

pub async fn has_active_import(dataset_id: u64) -> laravel::Result<bool> {
    Import::query()
        .filter(Import::dataset_id.eq(dataset_id))
        .filter(Import::status.eq(ImportStatus::Pending) | Import::status.eq(ImportStatus::Running))
        .exists()
        .await
}

/// Normalizes a user-provided schema or table name so it can be safely quoted
/// when passed to `ogr2ogr`, even though the value never becomes raw SQL in
/// this application.
pub fn sanitize_identifier(value: &str, fallback: &str) -> String {
    let source = if value.trim().is_empty() {
        fallback
    } else {
        value.trim()
    };
    let mut identifier = String::with_capacity(source.len());

    for character in source.chars() {
        if character.is_ascii_alphanumeric() || character == '_' {
            identifier.push(character.to_ascii_lowercase());
        } else {
            identifier.push('_');
        }
    }

    if identifier.is_empty() {
        identifier.push_str("import");
    }

    if identifier
        .chars()
        .next()
        .is_some_and(|character| character.is_ascii_digit())
    {
        identifier.insert(0, '_');
    }

    identifier.truncate(63);
    identifier
}

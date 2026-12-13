use std::ffi::OsString;

use georust_formats::tool_path;
use laravel::model::update;
use laravel::prelude::*;
use laravel::process::Process;
use laravel::queue::{Queueable, job};
use laravel::stream::StreamExt;

use crate::domain::datasets;
use crate::geospatial::error::safe_text;
use crate::geospatial::{DatasetSource, PostgisCredentials};
use crate::models::{Dataset, Datastore, Import, ImportStatus};

#[derive(Queueable)]
pub struct RunImport {
    pub import_id: u64,
}

#[job(tries = 1, timeout = 3.hours())]
impl RunImport {
    async fn handle(self) -> laravel::Result<()> {
        let Some(import) = Import::find(self.import_id).await? else {
            return Ok(());
        };

        if import.status != ImportStatus::Pending {
            return Ok(());
        }

        let claimed = update!(Import::query()
            .filter(Import::id.eq(self.import_id))
            .filter(Import::status.eq(ImportStatus::Pending))
        {
            status: ImportStatus::Running,
            progress: 0,
            error: None::<String>,
            started_at: Some(laravel::now().timestamp()),
        })
        .await?;

        if claimed == 0 {
            return Ok(());
        }

        let import = Import::find_or_fail(self.import_id).await?;
        let Some(dataset) = Dataset::find(import.dataset_id).await? else {
            return fail_import(self.import_id, "The dataset no longer exists.").await;
        };
        let Some(source) = Datastore::find(dataset.datastore_id).await? else {
            return fail_import(self.import_id, "The source datastore no longer exists.").await;
        };
        let Some(target) = Datastore::find(import.target_datastore_id).await? else {
            return fail_import(self.import_id, "The target datastore no longer exists.").await;
        };
        let Some(credentials) = target.postgis_credentials() else {
            return fail_import(self.import_id, "The target datastore has no PostGIS credentials.").await;
        };
        let Some(file_path) = source.file_path.as_deref() else {
            return fail_import(self.import_id, "The source datastore has no file to import.").await;
        };

        let path = datasets::absolute_file_path(file_path);
        if !path.exists() {
            return fail_import(self.import_id, "The source file is no longer available.").await;
        }

        let arguments = arguments(&import, &dataset, credentials, &path);
        let mut process = match Process::new(arguments)
            .env("PGPASSWORD", &credentials.password)
            .timeout(2.hours())
            .start()
        {
            Ok(process) => process,
            Err(error) => {
                return fail_import(
                    self.import_id,
                    &format!("Could not start the importer: {}", safe_text(&error.to_string())),
                )
                .await;
            }
        };

        let mut chunks = process.chunks();
        let mut progress = import.progress;

        loop {
            match laravel::task::timeout(2.seconds(), chunks.next()).await {
                Ok(Some(output)) => {
                    if let Some(value) = progress_from(&output.text()) {
                        let value = value.min(99);
                        if value > progress {
                            progress = value;
                            set_progress(self.import_id, progress).await?;
                        }
                    }
                }
                Ok(None) => break,
                Err(_) => {
                    if should_stop(self.import_id).await? {
                        drop(chunks);
                        let _ = process.stop(5.seconds()).await;
                        return Ok(());
                    }
                }
            }
        }

        drop(chunks);

        let result = match process.wait().await {
            Ok(result) => result,
            Err(error) => {
                return fail_import(
                    self.import_id,
                    &format!("The importer stopped unexpectedly: {}", safe_text(&error.to_string())),
                )
                .await;
            }
        };

        if should_stop(self.import_id).await? {
            return Ok(());
        }

        if result.successful() {
            update!(Import::query()
                .filter(Import::id.eq(self.import_id))
                .filter(Import::status.eq(ImportStatus::Running))
            {
                status: ImportStatus::Succeeded,
                progress: 100,
                error: None::<String>,
                finished_at: Some(laravel::now().timestamp()),
            })
            .await?;

            return Ok(());
        }

        let stderr = result.error_output();
        let message = if stderr.trim().is_empty() {
            result.output().into_owned()
        } else {
            stderr.into_owned()
        };
        let message = if credentials.password.is_empty() {
            message
        } else {
            message.replace(&credentials.password, "[redacted]")
        };

        fail_import(self.import_id, &format!("Import failed: {}", safe_text(&message))).await
    }
}

fn arguments(
    import: &Import,
    dataset: &Dataset,
    credentials: &PostgisCredentials,
    path: &std::path::Path,
) -> Vec<OsString> {
    let mut arguments = vec![
        tool_path("ogr2ogr").into_os_string(),
        OsString::from("-f"),
        OsString::from("PostgreSQL"),
        OsString::from("-nln"),
        OsString::from(format!("{}.{}", import.target_schema, import.target_table)),
        OsString::from("-overwrite"),
        OsString::from("-progress"),
        OsString::from(connection_string(credentials, &import.target_schema)),
        path.as_os_str().to_owned(),
    ];

    if let DatasetSource::File { layer: Some(layer) } = &dataset.source.0 {
        arguments.push(OsString::from(layer));
    }

    arguments
}

fn connection_string(credentials: &PostgisCredentials, schema: &str) -> String {
    let mut connection = format!(
        "PG:host={} port={} dbname={} user={} active_schema={}",
        quoted(&credentials.host),
        credentials.port,
        quoted(&credentials.database),
        quoted(&credentials.username),
        quoted(schema),
    );

    if let Some(ssl_mode) = credentials.ssl_mode.as_deref().filter(|mode| !mode.is_empty()) {
        connection.push_str(&format!(" sslmode={}", quoted(ssl_mode)));
    }

    connection
}

fn quoted(value: &str) -> String {
    format!("'{}'", value.replace('\\', "\\\\").replace('\'', "\\'"))
}

fn progress_from(text: &str) -> Option<i32> {
    text.split(|character: char| !character.is_ascii_digit())
        .filter(|part| !part.is_empty())
        .filter_map(|part| part.parse::<i32>().ok())
        .rfind(|value| (0..=100).contains(value))
}

async fn set_progress(import_id: u64, progress: i32) -> laravel::Result<()> {
    update!(Import::query()
        .filter(Import::id.eq(import_id))
        .filter(Import::status.eq(ImportStatus::Running))
    {
        progress: progress,
    })
    .await?;

    Ok(())
}

async fn fail_import(import_id: u64, message: &str) -> laravel::Result<()> {
    update!(Import::query()
        .filter(Import::id.eq(import_id))
        .filter(Import::status.eq(ImportStatus::Running))
    {
        status: ImportStatus::Failed,
        error: Some(message.to_owned()),
        finished_at: Some(laravel::now().timestamp()),
    })
    .await?;

    Ok(())
}

async fn should_stop(import_id: u64) -> laravel::Result<bool> {
    Ok(Import::find(import_id)
        .await?
        .is_none_or(|import| import.status == ImportStatus::Cancelled))
}

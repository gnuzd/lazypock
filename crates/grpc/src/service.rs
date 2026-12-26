use std::collections::HashSet;
use std::io::Write;
use std::pin::Pin;
use std::sync::Arc;

use lazypock_api::auth::password;
use lazypock_api::crons;
use lazypock_api::sql;
use lazypock_api::storage;
use lazypock_api::{AppState, files};
use lazypock_core::Error;
use lazypock_core::id::new_id;
use lazypock_db::api_keys;
use lazypock_db::logs;
use lazypock_db::plugins as plugin_store;
use lazypock_db::records::ListParams;
use lazypock_db::settings;
use lazypock_db::{
    Collection, Field, Ident, RequestContext, Rules, normalize_collection_input,
    normalize_field_input, records,
};
use serde_json::{Map, Value, json};
use tokio::io::AsyncWriteExt;
use tokio_stream::wrappers::{BroadcastStream, UnboundedReceiverStream};
use tokio_stream::{Stream, StreamExt};
use tonic::{Code, Request, Response, Status};

use crate::pb;
use crate::pb::studio_server::Studio;

/// Bytes per streamed message: large enough that an archive is not thousands of tiny
/// messages, small enough that the first one leaves at once.
const CHUNK: usize = 64 * 1024;

/// The largest archive an import accepts.
const MAX_IMPORT_BYTES: u64 = 512 * 1024 * 1024;

/// `Write` into a channel: the zip writer streams to the client with no temp file
/// and no `Seek`, and the buffer is flushed on drop so the tail is not lost.
struct ChunkSink {
    tx: tokio::sync::mpsc::UnboundedSender<Result<Vec<u8>, String>>,
    buf: Vec<u8>,
}

impl ChunkSink {
    fn flush_buf(&mut self) -> std::io::Result<()> {
        if self.buf.is_empty() {
            return Ok(());
        }
        let chunk = std::mem::take(&mut self.buf);
        self.tx.send(Ok(chunk)).map_err(|_| {
            std::io::Error::new(std::io::ErrorKind::BrokenPipe, "the client went away")
        })
    }
}

impl Write for ChunkSink {
    fn write(&mut self, data: &[u8]) -> std::io::Result<usize> {
        self.buf.extend_from_slice(data);
        if self.buf.len() >= CHUNK {
            self.flush_buf()?;
        }
        Ok(data.len())
    }

    fn flush(&mut self) -> std::io::Result<()> {
        self.flush_buf()
    }
}

impl Drop for ChunkSink {
    fn drop(&mut self) {
        let _ = self.flush_buf();
    }
}

/// The deployed event hooks as the studio sees them.
fn hooks_to_pb(setting: &settings::HookSettings) -> pb::HooksSetting {
    pb::HooksSetting {
        source: setting.source.clone(),
        compiled: setting.compiled.clone(),
        enabled: setting.enabled,
    }
}

/// The two library-file rules as the studio sees them.
fn file_rules(read: Option<String>, write: Option<String>) -> pb::FileRules {
    pb::FileRules { read, write }
}

/// Outgoing mail as the studio sees it: the password only as a flag.
fn mail_settings(settings: settings::MailSettings) -> pb::MailSettings {
    pb::MailSettings {
        sender_name: settings.sender_name,
        sender_address: settings.sender_address,
        smtp_enabled: settings.smtp_enabled,
        host: settings.host,
        port: settings.port as i32,
        username: settings.username,
        has_password: !settings.password.is_empty(),
    }
}

/// Sign-in providers as the studio sees them: the secret only as a flag.
fn oauth2_settings(settings: settings::Oauth2Settings) -> pb::Oauth2Settings {
    pb::Oauth2Settings {
        providers: settings
            .providers
            .into_iter()
            .map(|(name, provider)| pb::Oauth2Provider {
                name,
                client_id: provider.client_id,
                client_secret: String::new(),
                has_client_secret: !provider.client_secret.is_empty(),
                issuer: provider.issuer,
                scope: provider.scope,
            })
            .collect(),
    }
}

/// A `_files` row as the studio sees it.
fn file_item(row: &lazypock_db::files::FileRow) -> pb::FileItem {
    pb::FileItem {
        id: row.id.clone(),
        name: row.filename.clone(),
        mime_type: row.mime_type.clone(),
        size: row.size.max(0) as u64,
        width: row.width.unwrap_or(0).max(0) as u32,
        height: row.height.unwrap_or(0).max(0) as u32,
        url: files::url("", "", "", &row.filename),
    }
}

/// A stored key as the studio sees it: no digest, no raw value.
fn api_key_to_pb(key: &api_keys::ApiKey) -> pb::ApiKey {
    pb::ApiKey {
        id: key.id.clone(),
        created: key.created.clone(),
        expires_at: key.expires_at.clone().unwrap_or_default(),
        revoked: key.revoked,
    }
}

/// The secret never goes back to a client; `has_secret` says one is stored.
fn storage_to_pb(config: &storage::StorageConfig) -> pb::StorageSetting {
    pb::StorageSetting {
        backend: config.backend.as_str().to_string(),
        dir: config.dir.clone(),
        endpoint: config.endpoint.clone(),
        region: config.region.clone(),
        bucket: config.bucket.clone(),
        access_key_id: config.access_key_id.clone(),
        secret_access_key: String::new(),
        prefix: config.prefix.clone(),
        public_base_url: config.public_base_url.clone(),
        force_path_style: config.force_path_style,
        presign_ttl: config.presign_ttl,
        has_secret: !config.secret_access_key.is_empty(),
    }
}

fn storage_from_pb(setting: pb::StorageSetting) -> Result<storage::StorageConfig, Error> {
    Ok(storage::StorageConfig {
        backend: storage::Backend::parse(&setting.backend)?,
        dir: setting.dir,
        endpoint: setting.endpoint,
        region: setting.region,
        bucket: setting.bucket,
        access_key_id: setting.access_key_id,
        secret_access_key: setting.secret_access_key,
        prefix: setting.prefix,
        public_base_url: setting.public_base_url,
        force_path_style: setting.force_path_style,
        presign_ttl: setting.presign_ttl,
    })
}

fn plugin_to_pb(plugin: &plugin_store::PluginSummary) -> pb::PluginItem {
    pb::PluginItem {
        id: plugin.id.clone(),
        name: plugin.name.clone(),
        version: plugin.version.clone(),
        api: plugin.api.max(0) as u32,
        sha256: plugin.sha256.clone(),
        enabled: plugin.enabled,
        manifest: plugin.manifest.clone(),
    }
}

fn cron_to_pb(job: &lazypock_db::crons::Cron) -> pb::CronJob {
    pb::CronJob {
        id: job.id.clone(),
        name: job.name.clone(),
        expression: job.expression.clone(),
        timezone: job.timezone.clone(),
        enabled: job.enabled,
        action: job.action.clone(),
        config: serde_json::to_string(&job.config).unwrap_or_default(),
        last_status: job.last_status.clone().unwrap_or_default(),
        last_error: job.last_error.clone().unwrap_or_default(),
        last_duration_ms: job.last_duration_ms.unwrap_or_default(),
        last_run_at: job.last_run_at.clone().unwrap_or_default(),
        next_run_at: job.next_run_at.clone().unwrap_or_default(),
        created: job.created.clone(),
        updated: job.updated.clone(),
    }
}

/// The form's values as the server takes them; `config` is a JSON object string.
fn cron_input(job: Option<pb::CronInput>) -> Result<crons::Input, Status> {
    let job = job.unwrap_or_default();
    let config = if job.config.trim().is_empty() {
        Value::Object(Map::new())
    } else {
        serde_json::from_str(&job.config)
            .map_err(|e| Status::invalid_argument(format!("config: {e}")))?
    };
    Ok(crons::Input {
        name: job.name,
        expression: job.expression,
        timezone: job.timezone,
        enabled: job.enabled,
        action: job.action,
        config,
    })
}

/// The whole Studio API. Auth and schema work live in `lazypock-api` / `lazypock-db`;
/// this is the thin gRPC shell around them.
pub struct StudioSvc {
    state: AppState,
    /// One sampler kept across calls: CPU usage is the delta between refreshes.
    sys: std::sync::Mutex<sysinfo::System>,
}

impl StudioSvc {
    pub fn new(state: AppState) -> Self {
        StudioSvc {
            state,
            sys: std::sync::Mutex::new(
                sysinfo::System::new().expect("the host metrics sampler is supported"),
            ),
        }
    }

    /// The collection an RPC names, or `NotFound`.
    fn schema(&self, name: &str) -> Result<Arc<Collection>, Status> {
        self.state
            .schemas
            .get(name)
            .ok_or_else(|| Status::not_found(format!("collection {name:?} does not exist")))
    }

    fn authorize<T>(&self, request: &Request<T>) -> Result<(), Status> {
        let token = request
            .metadata()
            .get("authorization")
            .and_then(|v| v.to_str().ok())
            .and_then(|v| v.strip_prefix("Bearer "))
            .ok_or_else(|| {
                Status::unauthenticated("missing `authorization: Bearer <token>` metadata")
            })?;
        self.state
            .auth
            .verify_session(token)
            .map(|_| ())
            .map_err(map_err)
    }
}

#[tonic::async_trait]
impl Studio for StudioSvc {
    async fn health(
        &self,
        _request: Request<pb::HealthRequest>,
    ) -> Result<Response<pb::HealthReply>, Status> {
        async {
            Ok(Response::new(pb::HealthReply {
                version: env!("CARGO_PKG_VERSION").into(),
                configured: self.state.auth.device_count() > 0,
                api_port: self.state.config.client_addr().port().into(),
            }))
        }
        .await
    }

    async fn overview(
        &self,
        request: Request<pb::OverviewRequest>,
    ) -> Result<Response<pb::OverviewReply>, Status> {
        async {
            self.authorize(&request)?;
            let (cpu, memory_used, memory_total) = {
                let mut sys = self
                    .sys
                    .lock()
                    .map_err(|_| Status::internal("the host metrics sampler panicked"))?;
                // CPU usage is the delta between two refreshes: the very first
                // sample after boot reads 0, every later one is real.
                sys.refresh_cpu_usage();
                sys.refresh_memory();
                (
                    sys.global_cpu_usage(),
                    sys.used_memory(),
                    sys.total_memory(),
                )
            };
            let (disk_used, disk_total) = disk_usage(&self.state.config.files_dir);
            Ok(Response::new(pb::OverviewReply {
                cpu,
                memory_used,
                memory_total,
                disk_used,
                disk_total,
                uptime_secs: sysinfo::System::uptime().unwrap_or(0),
            }))
        }
        .await
    }

    async fn enroll(
        &self,
        request: Request<pb::EnrollRequest>,
    ) -> Result<Response<pb::EnrollReply>, Status> {
        async {
            let req = request.into_inner();
            let device = self
                .state
                .auth
                .enroll(&req.setup_token, &req.public_key, &req.device_name)
                .map_err(map_err)?;
            Ok(Response::new(pb::EnrollReply {
                device_id: device.id,
                device_name: device.name,
            }))
        }
        .await
    }

    async fn nonce(
        &self,
        request: Request<pb::NonceRequest>,
    ) -> Result<Response<pb::NonceReply>, Status> {
        async {
            let (nonce, expires_at) = self
                .state
                .auth
                .issue_nonce(&request.into_inner().device_id)
                .map_err(map_err)?;
            Ok(Response::new(pb::NonceReply { nonce, expires_at }))
        }
        .await
    }

    async fn session(
        &self,
        request: Request<pb::SessionRequest>,
    ) -> Result<Response<pb::SessionReply>, Status> {
        async {
            let req = request.into_inner();
            let (token, expires_at) = self
                .state
                .auth
                .issue_session(
                    &req.device_id,
                    &req.nonce,
                    &req.url,
                    req.timestamp,
                    &req.signature,
                )
                .map_err(map_err)?;
            Ok(Response::new(pb::SessionReply { token, expires_at }))
        }
        .await
    }

    async fn list_collections(
        &self,
        request: Request<pb::ListCollectionsRequest>,
    ) -> Result<Response<pb::ListCollectionsReply>, Status> {
        async {
            self.authorize(&request)?;
            let mut items: Vec<Collection> = self
                .state
                .schemas
                .cache()
                .snapshot()
                .iter()
                .map(|c| c.as_ref().clone())
                .collect();
            items.sort_by_key(|a| a.name.to_string());
            Ok(Response::new(pb::ListCollectionsReply {
                items: items.iter().map(collection_to_pb).collect(),
            }))
        }
        .await
    }

    async fn list_system_tables(
        &self,
        request: Request<pb::ListSystemTablesRequest>,
    ) -> Result<Response<pb::ListSystemTablesReply>, Status> {
        async {
            self.authorize(&request)?;
            let conn = self.state.db.conn().await.map_err(map_err)?;
            // One pass for the columns, then a count per table: there are about
            // twenty of them and the pane is opened by hand.
            let rows = conn
                .query_typed(
                    "select c.table_name, c.column_name, c.data_type \
                     from information_schema.columns c \
                     join information_schema.tables t \
                       on t.table_schema = c.table_schema and t.table_name = c.table_name \
                     where c.table_schema = 'public' and t.table_type = 'BASE TABLE' \
                       and c.table_name like '\\_%' \
                     order by c.table_name, c.ordinal_position",
                    &[],
                )
                .await
                .map_err(|e| map_err(lazypock_db::error::pg_error(e)))?;

            let mut tables: Vec<pb::SystemTable> = Vec::new();
            for row in rows {
                let name: String = row.get(0);
                if tables.last().map(|t| t.name.as_str()) != Some(name.as_str()) {
                    tables.push(pb::SystemTable {
                        name: name.clone(),
                        rows: 0,
                        columns: Vec::new(),
                    });
                }
                if let Some(table) = tables.last_mut() {
                    table.columns.push(pb::SystemColumn {
                        name: row.get(1),
                        r#type: row.get(2),
                    });
                }
            }

            for table in &mut tables {
                // `count(*)` takes the name inline; it comes from
                // `information_schema` and is quoted anyway.
                let sql = format!(
                    "select count(*) from \"{}\"",
                    table.name.replace('"', "\"\"")
                );
                if let Ok(rows) = conn.query_typed(&sql, &[]).await
                    && let Some(row) = rows.first()
                {
                    table.rows = row.get::<_, i64>(0).max(0) as u64;
                }
            }

            Ok(Response::new(pb::ListSystemTablesReply { tables }))
        }
        .await
    }

    async fn sql_schema(
        &self,
        request: Request<pb::SqlSchemaRequest>,
    ) -> Result<Response<pb::SqlSchemaReply>, Status> {
        async {
            self.authorize(&request)?;
            let tables = sql::schema(&self.state.db).await.map_err(map_err)?;
            Ok(Response::new(pb::SqlSchemaReply {
                tables: tables
                    .into_iter()
                    .map(|table| pb::SqlTable {
                        name: table.name,
                        columns: table
                            .columns
                            .into_iter()
                            .map(|column| pb::SystemColumn {
                                name: column.name,
                                r#type: column.ty,
                            })
                            .collect(),
                    })
                    .collect(),
            }))
        }
        .await
    }

    async fn run_sql(
        &self,
        request: Request<pb::RunSqlRequest>,
    ) -> Result<Response<pb::RunSqlReply>, Status> {
        async {
            self.authorize(&request)?;
            let outcome = sql::run(&self.state.db, &request.into_inner().statement)
                .await
                .map_err(map_err)?;
            Ok(Response::new(pb::RunSqlReply {
                results: outcome
                    .results
                    .into_iter()
                    .map(|result| pb::SqlResult {
                        // These rows are strings or nulls, so serializing cannot fail;
                        // an empty array keeps the reply shape if it ever did.
                        rows_json: serde_json::to_string(&result.rows)
                            .unwrap_or_else(|_| "[]".into()),
                        columns: result.columns,
                        affected: result.affected,
                        truncated: result.truncated,
                    })
                    .collect(),
                duration_ms: outcome.duration_ms,
            }))
        }
        .await
    }

    async fn create_collection(
        &self,
        request: Request<pb::CreateCollectionRequest>,
    ) -> Result<Response<pb::Collection>, Status> {
        async {
            self.authorize(&request)?;
            let input = request
                .into_inner()
                .collection
                .ok_or_else(|| Status::invalid_argument("`collection` is required"))?;
            let mut value = collection_json(&input)?;
            normalize_collection_input(&mut value).map_err(map_err)?;
            let collection: Collection = serde_json::from_value(value)
                .map_err(|e| Status::invalid_argument(format!("invalid collection: {e}")))?;
            let created = self
                .state
                .schemas
                .create(&collection)
                .await
                .map_err(map_err)?;
            Ok(Response::new(collection_to_pb(&created)))
        }
        .await
    }

    async fn update_collection(
        &self,
        request: Request<pb::UpdateCollectionRequest>,
    ) -> Result<Response<pb::Collection>, Status> {
        async {
            self.authorize(&request)?;
            let req = request.into_inner();
            let from = Ident::new(&req.name).map_err(map_err)?;

            // Fields first, then rules: rules are compiled against the new columns.
            if let Some(list) = &req.fields {
                sync_fields(&self.state, &from, &list.items).await?;
            }

            if let Some(json) = req.options_json.as_deref().filter(|o| !o.trim().is_empty()) {
                let options = Value::Object(options(json)?);
                self.state
                    .schemas
                    .set_options(&from, &options)
                    .await
                    .map_err(map_err)?;
            }

            if let Some(rules) = &req.rules {
                self.state
                    .schemas
                    .set_rules(&from, &rules_from(rules))
                    .await
                    .map_err(map_err)?;
            }

            let mut name = req.name;
            if let Some(new_name) = req.new_name.filter(|n| !n.is_empty()) {
                let to = Ident::new(&new_name).map_err(map_err)?;
                self.state
                    .schemas
                    .rename(&from, &to)
                    .await
                    .map_err(map_err)?;
                name = new_name;
            }

            let collection = self.schema(&name)?;
            Ok(Response::new(collection_to_pb(&collection)))
        }
        .await
    }

    async fn delete_collection(
        &self,
        request: Request<pb::DeleteCollectionRequest>,
    ) -> Result<Response<pb::DeleteCollectionReply>, Status> {
        async {
            self.authorize(&request)?;
            let name = Ident::new(&request.into_inner().name).map_err(map_err)?;
            self.state.schemas.delete(&name).await.map_err(map_err)?;
            Ok(Response::new(pb::DeleteCollectionReply { deleted: true }))
        }
        .await
    }

    async fn list_records(
        &self,
        request: Request<pb::ListRecordsRequest>,
    ) -> Result<Response<pb::RecordsPage>, Status> {
        async {
            self.authorize(&request)?;
            let req = request.into_inner();
            let collection = self.schema(&req.collection)?;
            let snapshot = self.state.schemas.cache().snapshot();
            // An enrolled studio device is the server owner, so its reads run as
            // the owner role and no collection rule can hide rows from it.
            let page = records::list_as(
                &self.state.db,
                &collection,
                &RequestContext::owner(),
                &ListParams {
                    schema: Some(&snapshot),
                    filter: Some(req.filter.as_str()).filter(|f| !f.trim().is_empty()),
                    sort: Some(req.sort.as_str()).filter(|s| !s.trim().is_empty()),
                    page: req.page,
                    per_page: if req.per_page == 0 { 30 } else { req.per_page },
                    fields: None,
                    expand: &[],
                },
            )
            .await
            .map_err(map_err)?;
            Ok(Response::new(pb::RecordsPage {
                page: page.page,
                per_page: page.per_page,
                total_items: page.total_items as u64,
                items: page.items.iter().map(Value::to_string).collect(),
            }))
        }
        .await
    }

    async fn get_record(
        &self,
        request: Request<pb::GetRecordRequest>,
    ) -> Result<Response<pb::RecordReply>, Status> {
        async {
            self.authorize(&request)?;
            let req = request.into_inner();
            let collection = self.schema(&req.collection)?;
            let record = records::view_as(
                &self.state.db,
                &collection,
                &RequestContext::owner(),
                &req.id,
                &[],
            )
            .await
            .map_err(map_err)?
            .ok_or_else(|| Status::not_found(format!("record {:?} does not exist", req.id)))?;
            Ok(Response::new(pb::RecordReply {
                json: record.to_string(),
            }))
        }
        .await
    }

    async fn create_record(
        &self,
        request: Request<pb::CreateRecordRequest>,
    ) -> Result<Response<pb::RecordReply>, Status> {
        async {
            self.authorize(&request)?;
            let req = request.into_inner();
            let collection = self.schema(&req.collection)?;
            let mut body = record_body(&req.body_json)?;
            // A password typed into the Studio becomes a hash here, by the same
            // `prepare` the HTTP sign-up uses: the column itself is never writable.
            let hash = password::prepare(&collection, &mut body)
                .await
                .map_err(map_err)?;
            let extra: Vec<records::Extra<'_>> = hash
                .as_deref()
                .map(|h| ("password_hash", h))
                .into_iter()
                .collect();
            let ctx = RequestContext::owner();
            self.state
                .hooks
                .before_create(&collection, &ctx, &mut body)
                .await
                .map_err(map_err)?;
            let stored = records::create_as(&self.state.db, &collection, &ctx, &body, &extra)
                .await
                .map_err(map_err)?;
            Ok(Response::new(pb::RecordReply {
                json: stored.to_string(),
            }))
        }
        .await
    }

    async fn update_record(
        &self,
        request: Request<pb::UpdateRecordRequest>,
    ) -> Result<Response<pb::RecordReply>, Status> {
        async {
            self.authorize(&request)?;
            let req = request.into_inner();
            let collection = self.schema(&req.collection)?;
            let mut body = record_body(&req.body_json)?;
            let hash = password::prepare(&collection, &mut body)
                .await
                .map_err(map_err)?;
            let extra: Vec<records::Extra<'_>> = hash
                .as_deref()
                .map(|h| ("password_hash", h))
                .into_iter()
                .collect();
            let ctx = RequestContext::owner();
            self.state
                .hooks
                .before_update(&collection, &ctx, &mut body)
                .await
                .map_err(map_err)?;
            let stored =
                records::update_as(&self.state.db, &collection, &ctx, &req.id, &body, &extra)
                    .await
                    .map_err(map_err)?
                    .ok_or_else(|| {
                        Status::not_found(format!("record {:?} does not exist", req.id))
                    })?;
            Ok(Response::new(pb::RecordReply {
                json: stored.to_string(),
            }))
        }
        .await
    }

    async fn delete_record(
        &self,
        request: Request<pb::DeleteRecordRequest>,
    ) -> Result<Response<pb::DeleteRecordReply>, Status> {
        async {
            self.authorize(&request)?;
            let req = request.into_inner();
            let collection = self.schema(&req.collection)?;
            let ctx = RequestContext::owner();
            self.state
                .hooks
                .before_delete(&collection, &ctx, &req.id)
                .await
                .map_err(map_err)?;
            let deleted = records::delete_as(&self.state.db, &collection, &ctx, &req.id)
                .await
                .map_err(map_err)?;
            Ok(Response::new(pb::DeleteRecordReply { deleted }))
        }
        .await
    }

    async fn list_files(
        &self,
        request: Request<pb::ListFilesRequest>,
    ) -> Result<Response<pb::FilesPage>, Status> {
        async {
            self.authorize(&request)?;
            let req = request.into_inner();
            let per_page = if req.per_page == 0 {
                60
            } else {
                req.per_page.clamp(1, 200)
            };
            let page = req.page.max(1);
            let (rows, total) = files::library(&self.state, per_page, (page - 1) * per_page)
                .await
                .map_err(map_err)?;
            Ok(Response::new(pb::FilesPage {
                page,
                per_page,
                total_items: total,
                items: rows.iter().map(file_item).collect(),
            }))
        }
        .await
    }

    async fn upload_file(
        &self,
        request: Request<pb::UploadFileRequest>,
    ) -> Result<Response<pb::FileItem>, Status> {
        async {
            self.authorize(&request)?;
            let req = request.into_inner();
            let row = files::store(
                &self.state,
                files::Upload {
                    bytes: &req.data,
                    filename: &req.filename,
                    mime_type: if req.mime_type.is_empty() {
                        "application/octet-stream"
                    } else {
                        &req.mime_type
                    },
                    collection: "",
                    record: "",
                    field: "",
                },
            )
            .await
            .map_err(map_err)?;
            Ok(Response::new(file_item(&row)))
        }
        .await
    }

    async fn read_file(
        &self,
        request: Request<pb::ReadFileRequest>,
    ) -> Result<Response<pb::ReadFileReply>, Status> {
        async {
            self.authorize(&request)?;
            let req = request.into_inner();
            // A caller may hand over the whole `/api/files/{name}` path it stored.
            let name = req
                .name
                .rsplit_once('/')
                .map(|(_, name)| name)
                .unwrap_or(&req.name)
                .to_owned();
            let row = files::by_name(&self.state, &name).await.map_err(map_err)?;
            let (mime_type, data) = files::read(&self.state, &row, Some(&req.size))
                .await
                .map_err(map_err)?;
            Ok(Response::new(pb::ReadFileReply { mime_type, data }))
        }
        .await
    }

    async fn delete_file(
        &self,
        request: Request<pb::DeleteFileRequest>,
    ) -> Result<Response<pb::DeleteFileReply>, Status> {
        async {
            self.authorize(&request)?;
            let req = request.into_inner();
            files::delete(&self.state, &req.name)
                .await
                .map_err(map_err)?;
            Ok(Response::new(pb::DeleteFileReply { deleted: true }))
        }
        .await
    }

    async fn get_file_rules(
        &self,
        request: Request<pb::GetFileRulesRequest>,
    ) -> Result<Response<pb::FileRules>, Status> {
        async {
            self.authorize(&request)?;
            let rules = settings::file_rules(&self.state.db)
                .await
                .map_err(map_err)?;
            Ok(Response::new(file_rules(rules.read, rules.write)))
        }
        .await
    }

    async fn set_file_rules(
        &self,
        request: Request<pb::SetFileRulesRequest>,
    ) -> Result<Response<pb::FileRules>, Status> {
        async {
            self.authorize(&request)?;
            let req = request.into_inner().rules.unwrap_or_default();
            let rules = settings::FileRules {
                read: req.read,
                write: req.write,
            };
            settings::set_file_rules(&self.state.db, &rules)
                .await
                .map_err(map_err)?;
            Ok(Response::new(file_rules(rules.read, rules.write)))
        }
        .await
    }

    async fn get_mail_settings(
        &self,
        request: Request<pb::GetMailSettingsRequest>,
    ) -> Result<Response<pb::MailSettings>, Status> {
        async {
            self.authorize(&request)?;
            let settings = settings::mail(&self.state.db).await.map_err(map_err)?;
            Ok(Response::new(mail_settings(settings)))
        }
        .await
    }

    async fn set_mail_settings(
        &self,
        request: Request<pb::SetMailSettingsRequest>,
    ) -> Result<Response<pb::MailSettings>, Status> {
        async {
            self.authorize(&request)?;
            let request = request.into_inner();
            let incoming = request.settings.unwrap_or_default();
            let mut settings = settings::mail(&self.state.db).await.map_err(map_err)?;
            settings.sender_name = incoming.sender_name;
            settings.sender_address = incoming.sender_address;
            settings.smtp_enabled = incoming.smtp_enabled;
            settings.host = incoming.host;
            settings.port = u16::try_from(incoming.port).unwrap_or(settings.port);
            settings.username = incoming.username;
            if !request.password.is_empty() {
                settings.password = request.password;
            }
            if settings.smtp_enabled
                && (settings.host.trim().is_empty() || settings.sender_address.trim().is_empty())
            {
                return Err(Status::invalid_argument(
                    "SMTP needs a host and a sender address",
                ));
            }
            settings::set_mail(&self.state.db, &settings)
                .await
                .map_err(map_err)?;
            Ok(Response::new(mail_settings(settings)))
        }
        .await
    }

    async fn get_oauth2(
        &self,
        request: Request<pb::GetOauth2Request>,
    ) -> Result<Response<pb::Oauth2Settings>, Status> {
        async {
            self.authorize(&request)?;
            let settings = settings::oauth2(&self.state.db).await.map_err(map_err)?;
            Ok(Response::new(oauth2_settings(settings)))
        }
        .await
    }

    async fn set_oauth2(
        &self,
        request: Request<pb::SetOauth2Request>,
    ) -> Result<Response<pb::Oauth2Settings>, Status> {
        async {
            self.authorize(&request)?;
            let stored = settings::oauth2(&self.state.db).await.map_err(map_err)?;
            // The list is the whole answer: a provider left out of it is removed, which
            // is what the studio's remove row does. A secret left blank is kept.
            let mut providers = std::collections::BTreeMap::new();
            for provider in request.into_inner().providers {
                let name = provider.name.trim().to_lowercase();
                if name.is_empty() {
                    return Err(Status::invalid_argument("a provider needs a name"));
                }
                // The name is a URL path segment (`auth-oauth2/{name}`), so a space or
                // a slash would make a provider nothing can reach.
                if !name
                    .chars()
                    .all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || c == '-' || c == '_')
                {
                    return Err(Status::invalid_argument(format!(
                        "{name:?} cannot name a provider: lowercase letters, digits, - and _ only"
                    )));
                }
                let issuer = provider.issuer.trim().to_string();
                // Apple and friends are reached by discovery at their issuer; the two
                // built-in providers need no issuer and cannot be spelled differently.
                if issuer.is_empty() && !settings::OAUTH2_PROVIDERS.contains(&name.as_str()) {
                    return Err(Status::invalid_argument(format!(
                        "{name:?} needs an issuer: only google and github have built-in endpoints"
                    )));
                }
                let secret = if provider.client_secret.is_empty() {
                    stored
                        .providers
                        .get(&name)
                        .map(|config| config.client_secret.clone())
                        .unwrap_or_default()
                } else {
                    provider.client_secret
                };
                providers.insert(
                    name,
                    settings::ProviderSettings {
                        client_id: provider.client_id.trim().to_string(),
                        client_secret: secret,
                        issuer,
                        scope: provider.scope.trim().to_string(),
                    },
                );
            }
            let settings = settings::Oauth2Settings { providers };
            settings::set_oauth2(&self.state.db, &settings)
                .await
                .map_err(map_err)?;
            Ok(Response::new(oauth2_settings(settings)))
        }
        .await
    }

    async fn list_logs(
        &self,
        request: Request<pb::ListLogsRequest>,
    ) -> Result<Response<pb::LogsPage>, Status> {
        async {
            self.authorize(&request)?;
            let req = request.into_inner();
            let filter = logs::LogFilter {
                method: Some(req.method).filter(|value| !value.is_empty()),
                status_class: Some(req.status_class as i32).filter(|class| (2..=5).contains(class)),
                collection: Some(req.collection).filter(|value| !value.is_empty()),
            };
            let page = logs::list(&self.state.db, req.page, req.per_page, &filter)
                .await
                .map_err(map_err)?;
            Ok(Response::new(pb::LogsPage {
                page: page.page,
                per_page: page.per_page,
                total_items: page.total_items.max(0) as u64,
                items: page.items.iter().map(log_item).collect(),
            }))
        }
        .await
    }

    async fn clear_logs(
        &self,
        request: Request<pb::ClearLogsRequest>,
    ) -> Result<Response<pb::ClearLogsReply>, Status> {
        async {
            self.authorize(&request)?;
            let deleted = logs::clear(&self.state.db).await.map_err(map_err)?;
            Ok(Response::new(pb::ClearLogsReply { deleted }))
        }
        .await
    }

    type WatchLogsStream = Pin<Box<dyn Stream<Item = Result<pb::RequestLog, Status>> + Send>>;

    /// Streams each recorded request as it lands. A watcher that falls behind
    /// only misses those rows; the following ones still arrive.
    async fn watch_logs(
        &self,
        request: Request<pb::WatchLogsRequest>,
    ) -> Result<Response<Self::WatchLogsStream>, Status> {
        self.authorize(&request)?;
        let receiver = self.state.log_feed.subscribe();
        let stream = BroadcastStream::new(receiver)
            .filter_map(|item| item.ok().map(|row| Ok(log_item(&row))));
        Ok(Response::new(Box::pin(stream)))
    }

    async fn get_log_retention(
        &self,
        request: Request<pb::GetLogRetentionRequest>,
    ) -> Result<Response<pb::LogRetention>, Status> {
        async {
            self.authorize(&request)?;
            let days = logs::retention(&self.state.db)
                .await
                .map_err(map_err)?
                .unwrap_or(0);
            Ok(Response::new(pb::LogRetention { days: days as i32 }))
        }
        .await
    }

    async fn set_log_retention(
        &self,
        request: Request<pb::SetLogRetentionRequest>,
    ) -> Result<Response<pb::LogRetention>, Status> {
        async {
            self.authorize(&request)?;
            let days = request.into_inner().days;
            logs::set_retention(&self.state.db, Some(days as i64))
                .await
                .map_err(map_err)?;
            let days = logs::retention(&self.state.db)
                .await
                .map_err(map_err)?
                .unwrap_or(0);
            Ok(Response::new(pb::LogRetention { days: days as i32 }))
        }
        .await
    }

    async fn get_realtime(
        &self,
        request: Request<pb::GetRealtimeRequest>,
    ) -> Result<Response<pb::RealtimeSetting>, Status> {
        async {
            self.authorize(&request)?;
            let enabled = settings::realtime_enabled(&self.state.db)
                .await
                .map_err(map_err)?;
            Ok(Response::new(pb::RealtimeSetting { enabled }))
        }
        .await
    }

    async fn set_realtime(
        &self,
        request: Request<pb::SetRealtimeRequest>,
    ) -> Result<Response<pb::RealtimeSetting>, Status> {
        async {
            self.authorize(&request)?;
            let enabled = request.into_inner().enabled;
            settings::set_realtime_enabled(&self.state.db, enabled)
                .await
                .map_err(map_err)?;
            // End this node's open streams now; other nodes pick it up on restart.
            self.state.realtime.set_enabled(enabled);
            Ok(Response::new(pb::RealtimeSetting { enabled }))
        }
        .await
    }

    async fn get_cors(
        &self,
        request: Request<pb::GetCorsRequest>,
    ) -> Result<Response<pb::CorsSetting>, Status> {
        async {
            self.authorize(&request)?;
            Ok(Response::new(pb::CorsSetting {
                origins: self.state.cors.origins(),
            }))
        }
        .await
    }

    async fn set_cors(
        &self,
        request: Request<pb::SetCorsRequest>,
    ) -> Result<Response<pb::CorsSetting>, Status> {
        async {
            self.authorize(&request)?;
            // The shared cell changes first, so the next request already sees it;
            // the row is written second so a reload after a restart agrees.
            let origins = self.state.cors.set(request.into_inner().origins);
            settings::put(&self.state.db, settings::CORS, &json!(origins))
                .await
                .map_err(map_err)?;
            tracing::info!(?origins, "cors allowlist changed");
            Ok(Response::new(pb::CorsSetting { origins }))
        }
        .await
    }

    async fn get_hooks(
        &self,
        request: Request<pb::GetHooksRequest>,
    ) -> Result<Response<pb::HooksSetting>, Status> {
        async {
            self.authorize(&request)?;
            Ok(Response::new(hooks_to_pb(&self.state.hooks.deployed())))
        }
        .await
    }

    async fn set_hooks(
        &self,
        request: Request<pb::SetHooksRequest>,
    ) -> Result<Response<pb::HooksSetting>, Status> {
        async {
            self.authorize(&request)?;
            let req = request.into_inner();
            let setting = settings::HookSettings {
                source: req.source,
                compiled: req.compiled,
                enabled: req.enabled,
            };
            // The running cell changes first, so the next write already runs the new
            // program; the row is written second so a reload after a restart agrees.
            // `store` refuses to enable a program that is empty.
            let stored = self.state.hooks.store(setting).map_err(map_err)?;
            settings::set_hooks(&self.state.db, &stored)
                .await
                .map_err(map_err)?;
            tracing::info!(enabled = stored.enabled, "event hooks deployed");
            Ok(Response::new(hooks_to_pb(&stored)))
        }
        .await
    }

    async fn test_hook(
        &self,
        request: Request<pb::TestHookRequest>,
    ) -> Result<Response<pb::TestHookReply>, Status> {
        async {
            self.authorize(&request)?;
            let req = request.into_inner();
            let record = record_body(&req.record_json)?;
            let run = lazypock_api::hooks::test(&req.program, &req.event, &req.collection, record)
                .await
                .map_err(map_err)?;
            Ok(Response::new(pb::TestHookReply {
                handled: run.handled,
                record_json: run.output.map(|out| out.to_string()).unwrap_or_default(),
                logs: run.logs,
            }))
        }
        .await
    }

    async fn get_storage(
        &self,
        request: Request<pb::GetStorageRequest>,
    ) -> Result<Response<pb::StorageSetting>, Status> {
        async {
            self.authorize(&request)?;
            let config = storage::read(&self.state.db).await.map_err(map_err)?;
            Ok(Response::new(storage_to_pb(&config)))
        }
        .await
    }

    async fn set_storage(
        &self,
        request: Request<pb::SetStorageRequest>,
    ) -> Result<Response<pb::StorageSetting>, Status> {
        async {
            self.authorize(&request)?;
            let setting = request
                .into_inner()
                .storage
                .ok_or_else(|| Error::Validation("no storage setting was sent".into()))
                .map_err(map_err)?;
            let config = storage_from_pb(setting).map_err(map_err)?;
            let config = storage::write(
                &self.state.db,
                &self.state.files,
                &self.state.config.files_dir,
                config,
            )
            .await
            .map_err(map_err)?;
            tracing::info!(backend = config.backend.as_str(), "storage changed");
            Ok(Response::new(storage_to_pb(&config)))
        }
        .await
    }

    async fn test_storage(
        &self,
        request: Request<pb::TestStorageRequest>,
    ) -> Result<Response<pb::TestStorageReply>, Status> {
        async {
            self.authorize(&request)?;
            let setting = request
                .into_inner()
                .storage
                .ok_or_else(|| Error::Validation("no storage setting was sent".into()))
                .map_err(map_err)?;
            let config = storage_from_pb(setting).map_err(map_err)?;
            let reply =
                match storage::test(&self.state.db, &self.state.config.files_dir, config).await {
                    Ok(()) => pb::TestStorageReply {
                        ok: true,
                        error: String::new(),
                    },
                    Err(e) => pb::TestStorageReply {
                        ok: false,
                        error: e.to_string(),
                    },
                };
            Ok(Response::new(reply))
        }
        .await
    }

    async fn list_api_keys(
        &self,
        request: Request<pb::ListApiKeysRequest>,
    ) -> Result<Response<pb::ListApiKeysReply>, Status> {
        async {
            self.authorize(&request)?;
            let keys = api_keys::list(&self.state.db).await.map_err(map_err)?;
            Ok(Response::new(pb::ListApiKeysReply {
                items: keys.iter().map(api_key_to_pb).collect(),
            }))
        }
        .await
    }

    async fn create_api_key(
        &self,
        request: Request<pb::CreateApiKeyRequest>,
    ) -> Result<Response<pb::CreatedApiKey>, Status> {
        async {
            self.authorize(&request)?;
            let days = request.into_inner().expires_in_days;
            let expires_in_days = (days > 0).then_some(days as i64);
            let (key, item) = api_keys::create(&self.state.db, expires_in_days)
                .await
                .map_err(map_err)?;
            Ok(Response::new(pb::CreatedApiKey {
                key,
                item: Some(api_key_to_pb(&item)),
            }))
        }
        .await
    }

    async fn revoke_api_key(
        &self,
        request: Request<pb::RevokeApiKeyRequest>,
    ) -> Result<Response<pb::RevokeApiKeyReply>, Status> {
        async {
            self.authorize(&request)?;
            let id = request.into_inner().id;
            let revoked = api_keys::revoke(&self.state.db, &id)
                .await
                .map_err(map_err)?;
            Ok(Response::new(pb::RevokeApiKeyReply { revoked }))
        }
        .await
    }

    async fn list_plugins(
        &self,
        request: Request<pb::ListPluginsRequest>,
    ) -> Result<Response<pb::ListPluginsReply>, Status> {
        async {
            self.authorize(&request)?;
            let plugins = plugin_store::list_plugins(&self.state.db)
                .await
                .map_err(map_err)?;
            Ok(Response::new(pb::ListPluginsReply {
                items: plugins.iter().map(plugin_to_pb).collect(),
            }))
        }
        .await
    }

    async fn install_plugin(
        &self,
        request: Request<pb::InstallPluginRequest>,
    ) -> Result<Response<pb::PluginItem>, Status> {
        async {
            self.authorize(&request)?;
            let request = request.into_inner();
            let signature = if request.signature.is_empty() {
                None
            } else {
                Some(request.signature)
            };
            let manifest = self
                .state
                .plugins
                .install(request.manifest, request.wasm, signature)
                .await
                .map_err(map_err)?;
            let summary = plugin_store::list_plugins(&self.state.db)
                .await
                .map_err(map_err)?
                .into_iter()
                .find(|item| item.id == manifest.id)
                .ok_or_else(|| Status::internal("installed plugin is missing"))?;
            Ok(Response::new(plugin_to_pb(&summary)))
        }
        .await
    }

    async fn set_plugin_enabled(
        &self,
        request: Request<pb::SetPluginEnabledRequest>,
    ) -> Result<Response<pb::PluginItem>, Status> {
        async {
            self.authorize(&request)?;
            let request = request.into_inner();
            self.state
                .plugins
                .set_enabled(&request.id, request.enabled)
                .await
                .map_err(map_err)?;
            let summary = plugin_store::list_plugins(&self.state.db)
                .await
                .map_err(map_err)?
                .into_iter()
                .find(|item| item.id == request.id)
                .ok_or_else(|| Status::not_found(format!("plugin {}", request.id)))?;
            Ok(Response::new(plugin_to_pb(&summary)))
        }
        .await
    }

    async fn delete_plugin(
        &self,
        request: Request<pb::DeletePluginRequest>,
    ) -> Result<Response<pb::DeletePluginReply>, Status> {
        async {
            self.authorize(&request)?;
            let request = request.into_inner();
            self.state
                .plugins
                .delete(&request.id, request.purge_collections)
                .await
                .map_err(map_err)?;
            Ok(Response::new(pb::DeletePluginReply { deleted: true }))
        }
        .await
    }

    async fn get_plugin_setting(
        &self,
        request: Request<pb::GetPluginSettingRequest>,
    ) -> Result<Response<pb::PluginSettingReply>, Status> {
        async {
            self.authorize(&request)?;
            let request = request.into_inner();
            if plugin_store::get_plugin(&self.state.db, &request.id)
                .await
                .map_err(map_err)?
                .is_none()
            {
                return Err(Status::not_found(format!("plugin {}", request.id)));
            }
            let value = plugin_store::setting_get(&self.state.db, &request.id, &request.key)
                .await
                .map_err(map_err)?;
            Ok(Response::new(pb::PluginSettingReply {
                id: request.id,
                key: request.key,
                has_value: value.is_some(),
                value: value.unwrap_or_default(),
            }))
        }
        .await
    }

    async fn set_plugin_setting(
        &self,
        request: Request<pb::SetPluginSettingRequest>,
    ) -> Result<Response<pb::PluginSettingReply>, Status> {
        async {
            self.authorize(&request)?;
            let request = request.into_inner();
            self.state
                .plugins
                .set_setting(&request.id, &request.key, &request.value)
                .await
                .map_err(map_err)?;
            Ok(Response::new(pb::PluginSettingReply {
                id: request.id,
                key: request.key,
                value: request.value,
                has_value: true,
            }))
        }
        .await
    }

    async fn set_plugin_secret(
        &self,
        request: Request<pb::SetPluginSecretRequest>,
    ) -> Result<Response<pb::PluginSecretReply>, Status> {
        async {
            self.authorize(&request)?;
            let request = request.into_inner();
            self.state
                .plugins
                .set_secret(&request.id, &request.key, &request.value)
                .await
                .map_err(map_err)?;
            Ok(Response::new(pb::PluginSecretReply {
                id: request.id,
                key: request.key,
                configured: true,
            }))
        }
        .await
    }

    async fn delete_plugin_secret(
        &self,
        request: Request<pb::DeletePluginSecretRequest>,
    ) -> Result<Response<pb::PluginSecretReply>, Status> {
        async {
            self.authorize(&request)?;
            let request = request.into_inner();
            self.state
                .plugins
                .delete_secret(&request.id, &request.key)
                .await
                .map_err(map_err)?;
            Ok(Response::new(pb::PluginSecretReply {
                id: request.id,
                key: request.key,
                configured: false,
            }))
        }
        .await
    }

    async fn list_crons(
        &self,
        request: Request<pb::ListCronsRequest>,
    ) -> Result<Response<pb::ListCronsReply>, Status> {
        async {
            self.authorize(&request)?;
            let jobs = crons::list(&self.state).await.map_err(map_err)?;
            Ok(Response::new(pb::ListCronsReply {
                items: jobs.iter().map(cron_to_pb).collect(),
            }))
        }
        .await
    }

    async fn get_cron(
        &self,
        request: Request<pb::GetCronRequest>,
    ) -> Result<Response<pb::CronJob>, Status> {
        async {
            self.authorize(&request)?;
            let id = request.into_inner().id;
            let job = crons::get(&self.state, &id).await.map_err(map_err)?;
            Ok(Response::new(cron_to_pb(&job)))
        }
        .await
    }

    async fn create_cron(
        &self,
        request: Request<pb::CreateCronRequest>,
    ) -> Result<Response<pb::CronJob>, Status> {
        async {
            self.authorize(&request)?;
            let input = cron_input(request.into_inner().job)?;
            let job = crons::create(&self.state, input).await.map_err(map_err)?;
            Ok(Response::new(cron_to_pb(&job)))
        }
        .await
    }

    async fn update_cron(
        &self,
        request: Request<pb::UpdateCronRequest>,
    ) -> Result<Response<pb::CronJob>, Status> {
        async {
            self.authorize(&request)?;
            let request = request.into_inner();
            let input = cron_input(request.job)?;
            let job = crons::update(&self.state, &request.id, input)
                .await
                .map_err(map_err)?;
            Ok(Response::new(cron_to_pb(&job)))
        }
        .await
    }

    async fn delete_cron(
        &self,
        request: Request<pb::DeleteCronRequest>,
    ) -> Result<Response<pb::DeleteCronReply>, Status> {
        async {
            self.authorize(&request)?;
            let id = request.into_inner().id;
            crons::delete(&self.state, &id).await.map_err(map_err)?;
            Ok(Response::new(pb::DeleteCronReply { deleted: true }))
        }
        .await
    }

    async fn run_cron(
        &self,
        request: Request<pb::RunCronRequest>,
    ) -> Result<Response<pb::CronJob>, Status> {
        async {
            self.authorize(&request)?;
            let id = request.into_inner().id;
            let job = crons::run_now(&self.state, &id).await.map_err(map_err)?;
            Ok(Response::new(cron_to_pb(&job)))
        }
        .await
    }

    async fn preview_cron(
        &self,
        request: Request<pb::PreviewCronRequest>,
    ) -> Result<Response<pb::PreviewCronReply>, Status> {
        async {
            self.authorize(&request)?;
            let request = request.into_inner();
            let runs =
                crons::next_runs(&request.expression, &request.timezone, 5).map_err(map_err)?;
            Ok(Response::new(pb::PreviewCronReply { runs }))
        }
        .await
    }

    type ExportBackupStream = Pin<Box<dyn Stream<Item = Result<pb::BackupChunk, Status>> + Send>>;

    async fn export_backup(
        &self,
        request: Request<pb::ExportBackupRequest>,
    ) -> Result<Response<Self::ExportBackupStream>, Status> {
        self.authorize(&request)?;
        let db = self.state.db.clone();
        let (tx, rx) = tokio::sync::mpsc::unbounded_channel::<Result<Vec<u8>, String>>();
        // The zip is written on the async runtime, but its `Write` side only moves
        // buffers into the channel, so nothing blocks and nothing is buffered whole.
        tokio::spawn(async move {
            let sink = ChunkSink {
                tx: tx.clone(),
                buf: Vec::with_capacity(CHUNK),
            };
            if let Err(e) = lazypock_db::backup::export(&db, sink).await {
                let _ = tx.send(Err(e.to_string()));
            }
        });
        let stream = UnboundedReceiverStream::new(rx).map(|item| {
            item.map(|data| pb::BackupChunk { data })
                .map_err(Status::internal)
        });
        Ok(Response::new(Box::pin(stream)))
    }

    async fn import_backup(
        &self,
        request: Request<tonic::Streaming<pb::ImportChunk>>,
    ) -> Result<Response<pb::ImportResult>, Status> {
        self.authorize(&request)?;
        let mut stream = request.into_inner();

        let path = std::env::temp_dir().join(format!("lazypock-import-{}.zip", new_id()));
        let mut file = tokio::fs::File::create(&path)
            .await
            .map_err(|e| Status::internal(format!("temp file: {e}")))?;
        let mut delete_missing = false;
        let mut total: u64 = 0;
        let mut first = true;
        while let Some(chunk) = stream.message().await? {
            if first {
                delete_missing = chunk.delete_missing;
                first = false;
            }
            total += chunk.data.len() as u64;
            if total > MAX_IMPORT_BYTES {
                tokio::fs::remove_file(&path).await.ok();
                return Err(Status::resource_exhausted(format!(
                    "an import is limited to {} MiB",
                    MAX_IMPORT_BYTES / (1024 * 1024)
                )));
            }
            file.write_all(&chunk.data)
                .await
                .map_err(|e| Status::internal(format!("temp file: {e}")))?;
        }
        file.flush().await.ok();
        drop(file);
        if total == 0 {
            tokio::fs::remove_file(&path).await.ok();
            return Err(Status::invalid_argument("the upload was empty"));
        }

        // `ZipArchive` wants a seekable reader, so the file is complete before the
        // parse starts. Reading it happens on this thread: one restore at a time,
        // and the local file is warm in the page cache.
        let result = match std::fs::File::open(&path) {
            Ok(f) => {
                let opts = lazypock_db::backup::ImportOptions { delete_missing };
                lazypock_db::backup::import(&self.state.db, &self.state.schemas, f, &opts)
                    .await
                    .map_err(map_err)
            }
            Err(e) => Err(Status::internal(format!("temp file: {e}"))),
        };
        tokio::fs::remove_file(&path).await.ok();
        let report = result?;
        Ok(Response::new(pb::ImportResult {
            collections_created: report.collections_created as u64,
            collections_updated: report.collections_updated as u64,
            records_created: report.records_created,
            records_updated: report.records_updated,
            files: report.files,
            notes: report.notes,
        }))
    }
}

/// Bring a collection's user fields in line with `items`.
///
/// Each db call is its own transaction, so a failure halfway leaves the fields
/// changed so far in place; the error names the field that failed.
async fn sync_fields(
    state: &AppState,
    collection: &Ident,
    items: &[pb::Field],
) -> Result<(), Status> {
    let current = state
        .schemas
        .get(collection.as_str())
        .ok_or_else(|| Status::not_found(format!("collection {collection:?} does not exist")))?;
    let existing: Vec<pb::Field> = collection_to_pb(&current)
        .fields
        .into_iter()
        .filter(|f| !f.system)
        .collect();

    let kept: HashSet<&str> = items
        .iter()
        .map(|f| f.id.as_str())
        .filter(|id| !id.is_empty())
        .collect();

    for field in &existing {
        if !kept.contains(field.id.as_str()) {
            let ident = Ident::new(&field.name).map_err(map_err)?;
            state
                .schemas
                .drop_field(collection, &ident)
                .await
                .map_err(map_err)?;
        }
    }

    for field in &existing {
        let Some(item) = items.iter().find(|i| i.id == field.id) else {
            continue;
        };
        if item.name != field.name {
            let from = Ident::new(&field.name).map_err(map_err)?;
            let to = Ident::new(&item.name).map_err(map_err)?;
            state
                .schemas
                .rename_field(collection, &from, &to)
                .await
                .map_err(map_err)?;
        }
    }

    // Flags and options are settings the studio can change on a field that
    // exists; the type is not (that would be a data migration).
    for item in items.iter().filter(|i| !i.id.is_empty()) {
        let Some(stored) = current.fields.iter().find(|f| f.id == item.id) else {
            continue;
        };
        let mut value = field_json(item)?;
        normalize_field_input(&mut value).map_err(map_err)?;
        let mut next: Field = serde_json::from_value(value)
            .map_err(|e| Status::invalid_argument(format!("invalid field: {e}")))?;
        next.id = stored.id.clone();
        next.position = stored.position;
        if next.required == stored.required
            && next.is_unique == stored.is_unique
            && next.options == stored.options
        {
            continue;
        }
        state
            .schemas
            .update_field(collection, &next)
            .await
            .map_err(map_err)?;
    }

    // The list order is the display order, so every id the client kept goes back
    // in the sequence it arrived in.
    let mut order: Vec<String> = Vec::with_capacity(items.len());
    for item in items {
        if item.id.is_empty() {
            let mut value = field_json(item)?;
            normalize_field_input(&mut value).map_err(map_err)?;
            let field: Field = serde_json::from_value(value)
                .map_err(|e| Status::invalid_argument(format!("invalid field: {e}")))?;
            order.push(
                state
                    .schemas
                    .add_field(collection, &field)
                    .await
                    .map_err(map_err)?
                    .id,
            );
        } else {
            order.push(item.id.clone());
        }
    }

    state
        .schemas
        .set_field_positions(collection, &order)
        .await
        .map_err(map_err)
}

fn map_err(err: Error) -> Status {
    let code = match err.status_code() {
        400 => Code::InvalidArgument,
        401 => Code::Unauthenticated,
        403 => Code::PermissionDenied,
        404 => Code::NotFound,
        409 => Code::AlreadyExists,
        _ => Code::Internal,
    };
    Status::new(code, err.to_string())
}

/// A record body as one JSON object; anything else is the caller's mistake.
/// The filesystem `dir` lives on: bytes used and total. Zeroes when unknown.
fn disk_usage(dir: &std::path::Path) -> (u64, u64) {
    let Ok(disks) = sysinfo::Disks::new_with_refreshed_list() else {
        return (0, 0);
    };
    // Relative paths never match a mount point; resolve them first.
    let dir = std::fs::canonicalize(dir)
        .or_else(|_| std::path::absolute(dir))
        .unwrap_or_else(|_| dir.to_path_buf());
    let disk = disks
        .iter()
        .filter(|disk| dir.starts_with(disk.mount_point()))
        .max_by_key(|disk| disk.mount_point().as_os_str().len());
    disk.map(|disk| {
        let total = disk.total_space();
        (total.saturating_sub(disk.available_space()), total)
    })
    .unwrap_or((0, 0))
}

fn record_body(json: &str) -> Result<Value, Status> {
    let value: Value = serde_json::from_str(json)
        .map_err(|e| Status::invalid_argument(format!("body_json is not valid JSON: {e}")))?;
    if !value.is_object() {
        return Err(Status::invalid_argument("body_json must be a JSON object"));
    }
    Ok(value)
}

fn log_item(row: &lazypock_db::logs::LogRow) -> pb::RequestLog {
    pb::RequestLog {
        id: row.id.max(0) as u64,
        method: row.method.clone(),
        path: row.path.clone(),
        status: row.status.max(0) as u32,
        duration_ms: row.duration_ms,
        ip: row.ip.clone().unwrap_or_default(),
        user_agent: row.user_agent.clone().unwrap_or_default(),
        referer: row.referer.clone().unwrap_or_default(),
        collection: row.collection.clone().unwrap_or_default(),
        created: row.created.clone(),
        updated: row.updated.clone(),
    }
}

fn options(json: &str) -> Result<Map<String, Value>, Status> {
    if json.trim().is_empty() {
        return Ok(Map::new());
    }
    serde_json::from_str::<Value>(json)
        .ok()
        .and_then(|v| v.as_object().cloned())
        .ok_or_else(|| Status::invalid_argument("options_json must be a JSON object"))
}

/// Request field → the JSON shape `lazypock-db` already understands.
fn field_json(field: &pb::Field) -> Result<Value, Status> {
    let mut value = json!({
        "name": field.name,
        "type": field.r#type,
        "required": field.required,
        "unique": field.unique,
        "position": field.position,
    });
    if !field.id.is_empty() {
        value["id"] = Value::String(field.id.clone());
    }
    if field.system {
        value["system"] = Value::Bool(true);
    }
    if field.hidden {
        value["hidden"] = Value::Bool(true);
    }
    if !field.options_json.trim().is_empty() {
        value["options"] = Value::Object(options(&field.options_json)?);
    }
    Ok(value)
}

fn collection_json(collection: &pb::Collection) -> Result<Value, Status> {
    let fields = collection
        .fields
        .iter()
        .map(field_json)
        .collect::<Result<Vec<_>, _>>()?;
    let mut value = json!({
        "name": collection.name,
        "type": if collection.r#type.is_empty() { "base" } else { &collection.r#type },
        "fields": fields,
    });
    if !collection.options_json.trim().is_empty() {
        value["options"] = Value::Object(options(&collection.options_json)?);
    }
    if let Some(rules) = &collection.rules {
        value["rules"] = serde_json::to_value(rules_from(rules))
            .map_err(|e| Status::internal(format!("cannot encode rules: {e}")))?;
    }
    Ok(value)
}

fn rules_from(rules: &pb::Rules) -> Rules {
    Rules {
        list_rule: rules.list_rule.clone(),
        view_rule: rules.view_rule.clone(),
        create_rule: rules.create_rule.clone(),
        update_rule: rules.update_rule.clone(),
        delete_rule: rules.delete_rule.clone(),
        manage_rule: None,
        extra: Map::new(),
    }
}

fn rules_to_pb(rules: &Rules) -> pb::Rules {
    pb::Rules {
        list_rule: rules.list_rule.clone(),
        view_rule: rules.view_rule.clone(),
        create_rule: rules.create_rule.clone(),
        update_rule: rules.update_rule.clone(),
        delete_rule: rules.delete_rule.clone(),
    }
}

fn collection_to_pb(collection: &Collection) -> pb::Collection {
    let admin = collection.to_admin_json();
    let fields = admin
        .get("fields")
        .and_then(Value::as_array)
        .map(|fields| fields.iter().filter_map(field_from_json).collect())
        .unwrap_or_default();
    pb::Collection {
        id: collection.id.clone(),
        name: collection.name.to_string(),
        r#type: collection.ty.as_str().to_owned(),
        options_json: json_text(&collection.options),
        rules: Some(rules_to_pb(&collection.rules)),
        fields,
    }
}

fn field_from_json(value: &Value) -> Option<pb::Field> {
    Some(pb::Field {
        id: value
            .get("id")
            .and_then(Value::as_str)
            .unwrap_or_default()
            .to_owned(),
        name: value.get("name")?.as_str()?.to_owned(),
        r#type: value.get("type")?.as_str()?.to_owned(),
        required: value
            .get("required")
            .and_then(Value::as_bool)
            .unwrap_or(false),
        unique: value
            .get("unique")
            .and_then(Value::as_bool)
            .unwrap_or(false),
        system: value
            .get("system")
            .and_then(Value::as_bool)
            .unwrap_or(false),
        hidden: value
            .get("hidden")
            .and_then(Value::as_bool)
            .unwrap_or(false),
        options_json: value.get("options").map(json_text).unwrap_or_default(),
        position: value.get("position").and_then(Value::as_i64).unwrap_or(0) as i32,
    })
}

fn json_text(value: &Value) -> String {
    if value.is_null() {
        String::new()
    } else {
        value.to_string()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_record_body_must_be_a_json_object() {
        assert!(record_body(r#"{"title":"hi"}"#).is_ok());
        assert!(record_body("[1,2]").is_err(), "a list is not a record");
        assert!(
            record_body("{").is_err(),
            "broken JSON is the caller's mistake"
        );
    }
}

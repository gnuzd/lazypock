use std::collections::HashSet;
use std::future::Future;
use std::pin::Pin;
use std::sync::Arc;
use std::time::{Instant, SystemTime, UNIX_EPOCH};

use lazypock_api::{files, AppState};
use lazypock_core::Error;
use lazypock_db::records::ListParams;
use lazypock_db::settings;
use lazypock_db::{
    normalize_collection_input, normalize_field_input, records, Collection, Field, Ident,
    RequestContext, Rules,
};
use serde_json::{json, Map, Value};
use tokio_stream::wrappers::BroadcastStream;
use tokio_stream::StreamExt;
use tonic::{Code, Request, Response, Status};

use crate::logs::Logs;
use crate::pb;
use crate::pb::studio_server::Studio;

/// The two library-file rules as the studio sees them.
fn file_rules(read: Option<String>, write: Option<String>) -> pb::FileRules {
    pb::FileRules { read, write }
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

type WatchLogsStream =
    Pin<Box<dyn tokio_stream::Stream<Item = Result<pb::LogEntry, Status>> + Send + 'static>>;

/// The whole Studio API. Auth and schema work live in `lazypock-api` / `lazypock-db`;
/// this is the thin gRPC shell around them.
pub struct StudioSvc {
    state: AppState,
    logs: Logs,
}

impl StudioSvc {
    pub fn new(state: AppState) -> Self {
        StudioSvc {
            state,
            logs: Logs::new(),
        }
    }

    pub fn with_logs(state: AppState, logs: Logs) -> Self {
        StudioSvc { state, logs }
    }

    /// The collection an RPC names, or `NotFound`.
    fn schema(&self, name: &str) -> Result<Arc<Collection>, Status> {
        self.state
            .schemas
            .get(name)
            .ok_or_else(|| Status::not_found(format!("collection {name:?} does not exist")))
    }

    /// Record one finished call in the log stream and pass the result through.
    async fn track<T>(
        &self,
        method: &'static str,
        call: impl Future<Output = Result<Response<T>, Status>>,
    ) -> Result<Response<T>, Status> {
        let started = Instant::now();
        let result = call.await;
        let status = result
            .as_ref()
            .map(|_| 0)
            .unwrap_or_else(|e| e.code() as i32);
        self.logs.record(pb::LogEntry {
            at_ms: now_ms(),
            level: if status == 0 { "info" } else { "error" }.into(),
            method: method.into(),
            path: format!("/lazypock.studio.v1.Studio/{method}"),
            status: status as u32,
            duration_ms: started.elapsed().as_millis() as u32,
            message: result
                .as_ref()
                .err()
                .map(|e| e.message().to_owned())
                .unwrap_or_default(),
        });
        result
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
        self.track("Health", async {
            Ok(Response::new(pb::HealthReply {
                version: env!("CARGO_PKG_VERSION").into(),
                configured: self.state.auth.device_count() > 0,
                api_port: self.state.config.client_addr().port().into(),
            }))
        })
        .await
    }

    async fn enroll(
        &self,
        request: Request<pb::EnrollRequest>,
    ) -> Result<Response<pb::EnrollReply>, Status> {
        self.track("Enroll", async {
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
        })
        .await
    }

    async fn nonce(
        &self,
        request: Request<pb::NonceRequest>,
    ) -> Result<Response<pb::NonceReply>, Status> {
        self.track("Nonce", async {
            let (nonce, expires_at) = self
                .state
                .auth
                .issue_nonce(&request.into_inner().device_id)
                .map_err(map_err)?;
            Ok(Response::new(pb::NonceReply { nonce, expires_at }))
        })
        .await
    }

    async fn session(
        &self,
        request: Request<pb::SessionRequest>,
    ) -> Result<Response<pb::SessionReply>, Status> {
        self.track("Session", async {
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
        })
        .await
    }

    async fn list_collections(
        &self,
        request: Request<pb::ListCollectionsRequest>,
    ) -> Result<Response<pb::ListCollectionsReply>, Status> {
        self.track("ListCollections", async {
            self.authorize(&request)?;
            let mut items: Vec<Collection> = self
                .state
                .schemas
                .cache()
                .snapshot()
                .iter()
                .map(|c| c.as_ref().clone())
                .collect();
            items.sort_by(|a, b| a.name.to_string().cmp(&b.name.to_string()));
            Ok(Response::new(pb::ListCollectionsReply {
                items: items.iter().map(collection_to_pb).collect(),
            }))
        })
        .await
    }

    async fn create_collection(
        &self,
        request: Request<pb::CreateCollectionRequest>,
    ) -> Result<Response<pb::Collection>, Status> {
        self.track("CreateCollection", async {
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
        })
        .await
    }

    async fn update_collection(
        &self,
        request: Request<pb::UpdateCollectionRequest>,
    ) -> Result<Response<pb::Collection>, Status> {
        self.track("UpdateCollection", async {
            self.authorize(&request)?;
            let req = request.into_inner();
            let from = Ident::new(&req.name).map_err(map_err)?;

            // Fields first, then rules: rules are compiled against the new columns.
            if let Some(list) = &req.fields {
                sync_fields(&self.state, &from, &list.items).await?;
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
        })
        .await
    }

    type WatchLogsStream = WatchLogsStream;

    async fn list_records(
        &self,
        request: Request<pb::ListRecordsRequest>,
    ) -> Result<Response<pb::RecordsPage>, Status> {
        self.track("ListRecords", async {
            self.authorize(&request)?;
            let req = request.into_inner();
            let collection = self.schema(&req.collection)?;
            // An enrolled studio device is the server owner, so its reads run as
            // the owner role and no collection rule can hide rows from it.
            let page = records::list_as(
                &self.state.db,
                &collection,
                &RequestContext::owner(),
                &ListParams {
                    filter: Some(req.filter.as_str()).filter(|f| !f.trim().is_empty()),
                    sort: Some(req.sort.as_str()).filter(|s| !s.trim().is_empty()),
                    page: req.page,
                    per_page: if req.per_page == 0 { 30 } else { req.per_page },
                    fields: None,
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
        })
        .await
    }

    async fn get_record(
        &self,
        request: Request<pb::GetRecordRequest>,
    ) -> Result<Response<pb::RecordReply>, Status> {
        self.track("GetRecord", async {
            self.authorize(&request)?;
            let req = request.into_inner();
            let collection = self.schema(&req.collection)?;
            let record = records::view_as(
                &self.state.db,
                &collection,
                &RequestContext::owner(),
                &req.id,
            )
            .await
            .map_err(map_err)?
            .ok_or_else(|| Status::not_found(format!("record {:?} does not exist", req.id)))?;
            Ok(Response::new(pb::RecordReply {
                json: record.to_string(),
            }))
        })
        .await
    }

    async fn create_record(
        &self,
        request: Request<pb::CreateRecordRequest>,
    ) -> Result<Response<pb::RecordReply>, Status> {
        self.track("CreateRecord", async {
            self.authorize(&request)?;
            let req = request.into_inner();
            let collection = self.schema(&req.collection)?;
            let body = record_body(&req.body_json)?;
            let stored = records::create_as(
                &self.state.db,
                &collection,
                &RequestContext::owner(),
                &body,
                &[],
            )
            .await
            .map_err(map_err)?;
            Ok(Response::new(pb::RecordReply {
                json: stored.to_string(),
            }))
        })
        .await
    }

    async fn update_record(
        &self,
        request: Request<pb::UpdateRecordRequest>,
    ) -> Result<Response<pb::RecordReply>, Status> {
        self.track("UpdateRecord", async {
            self.authorize(&request)?;
            let req = request.into_inner();
            let collection = self.schema(&req.collection)?;
            let body = record_body(&req.body_json)?;
            let stored = records::update_as(
                &self.state.db,
                &collection,
                &RequestContext::owner(),
                &req.id,
                &body,
                &[],
            )
            .await
            .map_err(map_err)?
            .ok_or_else(|| Status::not_found(format!("record {:?} does not exist", req.id)))?;
            Ok(Response::new(pb::RecordReply {
                json: stored.to_string(),
            }))
        })
        .await
    }

    async fn delete_record(
        &self,
        request: Request<pb::DeleteRecordRequest>,
    ) -> Result<Response<pb::DeleteRecordReply>, Status> {
        self.track("DeleteRecord", async {
            self.authorize(&request)?;
            let req = request.into_inner();
            let collection = self.schema(&req.collection)?;
            let deleted = records::delete_as(
                &self.state.db,
                &collection,
                &RequestContext::owner(),
                &req.id,
            )
            .await
            .map_err(map_err)?;
            Ok(Response::new(pb::DeleteRecordReply { deleted }))
        })
        .await
    }

    async fn list_files(
        &self,
        request: Request<pb::ListFilesRequest>,
    ) -> Result<Response<pb::FilesPage>, Status> {
        self.track("ListFiles", async {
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
        })
        .await
    }

    async fn upload_file(
        &self,
        request: Request<pb::UploadFileRequest>,
    ) -> Result<Response<pb::FileItem>, Status> {
        self.track("UploadFile", async {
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
        })
        .await
    }

    async fn read_file(
        &self,
        request: Request<pb::ReadFileRequest>,
    ) -> Result<Response<pb::ReadFileReply>, Status> {
        self.track("ReadFile", async {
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
        })
        .await
    }

    async fn delete_file(
        &self,
        request: Request<pb::DeleteFileRequest>,
    ) -> Result<Response<pb::DeleteFileReply>, Status> {
        self.track("DeleteFile", async {
            self.authorize(&request)?;
            let req = request.into_inner();
            files::delete(&self.state, &req.name)
                .await
                .map_err(map_err)?;
            Ok(Response::new(pb::DeleteFileReply { deleted: true }))
        })
        .await
    }

    async fn get_file_rules(
        &self,
        request: Request<pb::GetFileRulesRequest>,
    ) -> Result<Response<pb::FileRules>, Status> {
        self.track("GetFileRules", async {
            self.authorize(&request)?;
            let rules = settings::file_rules(&self.state.db)
                .await
                .map_err(map_err)?;
            Ok(Response::new(file_rules(rules.read, rules.write)))
        })
        .await
    }

    async fn set_file_rules(
        &self,
        request: Request<pb::SetFileRulesRequest>,
    ) -> Result<Response<pb::FileRules>, Status> {
        self.track("SetFileRules", async {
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
        })
        .await
    }

    async fn watch_logs(
        &self,
        request: Request<pb::WatchLogsRequest>,
    ) -> Result<Response<Self::WatchLogsStream>, Status> {
        self.track("WatchLogs", async {
            self.authorize(&request)?;
            let recent = self.logs.recent();
            let live =
                BroadcastStream::new(self.logs.subscribe()).filter_map(|entry| entry.ok().map(Ok));
            let stream =
                tokio_stream::iter(recent.into_iter().map(Ok::<pb::LogEntry, Status>)).chain(live);
            Ok(Response::new(Box::pin(stream) as Self::WatchLogsStream))
        })
        .await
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
fn record_body(json: &str) -> Result<Value, Status> {
    let value: Value = serde_json::from_str(json)
        .map_err(|e| Status::invalid_argument(format!("body_json is not valid JSON: {e}")))?;
    if !value.is_object() {
        return Err(Status::invalid_argument("body_json must be a JSON object"));
    }
    Ok(value)
}

fn now_ms() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_millis() as u64)
        .unwrap_or_default()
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

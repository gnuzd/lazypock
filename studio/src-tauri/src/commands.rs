//! Everything the Svelte side calls. Each command opens a gRPC channel, adds the
//! session token, and turns the proto into plain JSON.

use std::sync::Mutex;
use std::time::Duration;

use serde::{Deserialize, Serialize};
use serde_json::{Map, Value};
use tauri::State;
use tonic::metadata::MetadataValue;
use tonic::transport::{Channel as GrpcChannel, ClientTlsConfig, Endpoint};
use tonic::{Code, Request};

use crate::device::DeviceKey;
use crate::pb;
use crate::pb::studio_client::StudioClient;
use crate::store::{Client, DeviceInfo, Project, normalize_url, now_secs, signed_message};

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct HealthInfo {
    pub version: String,
    pub configured: bool,
    pub api_port: u16,
}

/// Host metrics for the Overview screen. Byte counts, `cpu` is 0..100.
#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct OverviewInfo {
    pub cpu: f32,
    pub memory_used: u64,
    pub memory_total: u64,
    pub disk_used: u64,
    pub disk_total: u64,
    pub uptime_secs: u64,
}

/// A `_files` row, with the path a record stores.
#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct FileItem {
    pub id: String,
    pub name: String,
    pub mime: String,
    pub size: u64,
    pub width: u32,
    pub height: u32,
    pub url: String,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct FilesPage {
    pub page: u32,
    pub per_page: u32,
    pub total_items: u64,
    pub items: Vec<FileItem>,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct SessionInfo {
    pub device_id: String,
    pub device_name: String,
    pub expires_at: u64,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct FieldOut {
    pub id: String,
    pub name: String,
    #[serde(rename = "type")]
    pub ty: String,
    pub required: bool,
    pub unique: bool,
    pub system: bool,
    pub hidden: bool,
    pub options: Value,
    pub position: i32,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct CollectionOut {
    pub id: String,
    pub name: String,
    #[serde(rename = "type")]
    pub ty: String,
    /// Auth collections keep their switches here (`allowSignup`, ...).
    pub options: Value,
    pub rules: RuleSet,
    pub fields: Vec<FieldOut>,
}

#[derive(Clone, Debug, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct RuleSet {
    #[serde(default)]
    pub list_rule: Option<String>,
    #[serde(default)]
    pub view_rule: Option<String>,
    #[serde(default)]
    pub create_rule: Option<String>,
    #[serde(default)]
    pub update_rule: Option<String>,
    #[serde(default)]
    pub delete_rule: Option<String>,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct NewField {
    /// Empty for a field the collection does not have yet.
    #[serde(default)]
    pub id: String,
    pub name: String,
    #[serde(rename = "type")]
    pub ty: String,
    #[serde(default)]
    pub required: bool,
    #[serde(default)]
    pub unique: bool,
    #[serde(default)]
    pub hidden: bool,
    #[serde(default)]
    pub options: Map<String, Value>,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct NewCollection {
    pub name: String,
    #[serde(rename = "type")]
    pub ty: String,
    #[serde(default)]
    pub fields: Vec<NewField>,
    #[serde(default)]
    pub rules: RuleSet,
    #[serde(default)]
    pub options: Value,
}

#[derive(Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct RecordsPage {
    pub page: u32,
    pub per_page: u32,
    pub total_items: u64,
    pub items: Vec<Value>,
}

/// One recorded `/api/*` request.
#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct LogRow {
    pub id: u64,
    pub method: String,
    pub path: String,
    pub status: u32,
    pub duration_ms: f64,
    pub ip: String,
    pub user_agent: String,
    pub referer: String,
    pub collection: String,
    /// RFC 3339, UTC.
    pub created: String,
    pub updated: String,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct LogsPage {
    pub page: u32,
    pub per_page: u32,
    pub total_items: u64,
    pub items: Vec<LogRow>,
}

#[tauri::command]
pub fn list_projects(client: State<'_, Client>) -> Result<Vec<Project>, String> {
    client.projects()
}

#[tauri::command]
pub fn add_project(
    client: State<'_, Client>,
    name: String,
    url: String,
) -> Result<Vec<Project>, String> {
    let name = name.trim();
    if name.is_empty() {
        return Err("Give the project a name.".to_owned());
    }
    client.save_project(name, &normalize_url(&url)?)
}

#[tauri::command]
pub fn remove_project(client: State<'_, Client>, url: String) -> Result<Vec<Project>, String> {
    client.remove_project(&normalize_url(&url)?)
}

#[tauri::command]
pub fn project_device(
    client: State<'_, Client>,
    url: String,
) -> Result<Option<DeviceInfo>, String> {
    let url = normalize_url(&url)?;
    Ok(client
        .device(&url)?
        .filter(DeviceKey::is_enrolled)
        .map(|key| DeviceInfo {
            device_id: key.device_id,
            device_name: key.device_name,
            public_key: key.public_key,
        }))
}

#[tauri::command]
pub fn forget_device(client: State<'_, Client>, url: String) -> Result<(), String> {
    let url = normalize_url(&url)?;
    client.forget_device(&url)?;
    client.clear_session(&url);
    Ok(())
}

#[tauri::command]
pub fn sign_out(client: State<'_, Client>, url: String) -> Result<(), String> {
    client.clear_session(&normalize_url(&url)?);
    Ok(())
}

#[tauri::command]
pub async fn health(url: String) -> Result<HealthInfo, String> {
    let url = normalize_url(&url)?;
    let mut grpc = connect(&url).await?;
    let reply = grpc
        .health(pb::HealthRequest {})
        .await
        .map_err(grpc_error)?
        .into_inner();
    Ok(HealthInfo {
        version: reply.version,
        configured: reply.configured,
        api_port: reply.api_port as u16,
    })
}

#[tauri::command]
pub async fn overview(client: State<'_, Client>, url: String) -> Result<OverviewInfo, String> {
    let url = normalize_url(&url)?;
    let (mut grpc, token) = authed(&client, &url).await?;
    let mut request = Request::new(pb::OverviewRequest {});
    attach(&mut request, &token)?;
    let reply = grpc
        .overview(request)
        .await
        .map_err(|e| auth_error(&client, &url, e))?
        .into_inner();
    Ok(OverviewInfo {
        cpu: reply.cpu,
        memory_used: reply.memory_used,
        memory_total: reply.memory_total,
        disk_used: reply.disk_used,
        disk_total: reply.disk_total,
        uptime_secs: reply.uptime_secs,
    })
}

#[tauri::command]
pub async fn enroll(
    client: State<'_, Client>,
    url: String,
    setup_token: String,
    device_name: String,
) -> Result<SessionInfo, String> {
    let url = normalize_url(&url)?;
    let device_name = device_name.trim();
    if device_name.is_empty() {
        return Err(
            "Give this device a name, so the server can tell its devices apart.".to_owned(),
        );
    }
    if setup_token.trim().is_empty() {
        return Err("Paste the setup token the server printed at its first start.".to_owned());
    }

    let mut key = DeviceKey::generate(device_name);
    let mut grpc = connect(&url).await?;
    let reply = grpc
        .enroll(pb::EnrollRequest {
            setup_token: setup_token.trim().to_owned(),
            public_key: key.public_key.clone(),
            device_name: device_name.to_owned(),
        })
        .await
        .map_err(grpc_error)?
        .into_inner();
    key.device_id = reply.device_id;
    client.save_device(&url, &key)?;
    login(&client, &url).await
}

#[tauri::command]
pub async fn sign_in(client: State<'_, Client>, url: String) -> Result<SessionInfo, String> {
    login(&client, &normalize_url(&url)?).await
}

#[tauri::command]
pub async fn list_collections(
    client: State<'_, Client>,
    url: String,
) -> Result<Vec<CollectionOut>, String> {
    let url = normalize_url(&url)?;
    let (mut grpc, token) = authed(&client, &url).await?;
    let mut request = Request::new(pb::ListCollectionsRequest {});
    attach(&mut request, &token)?;
    let reply = grpc
        .list_collections(request)
        .await
        .map_err(|e| auth_error(&client, &url, e))?
        .into_inner();
    Ok(reply.items.iter().map(collection_out).collect())
}

#[tauri::command]
pub async fn create_collection(
    client: State<'_, Client>,
    url: String,
    collection: NewCollection,
) -> Result<CollectionOut, String> {
    let url = normalize_url(&url)?;
    let name = collection.name.trim();
    if name.is_empty() {
        return Err("The collection needs a name.".to_owned());
    }
    let fields = collection
        .fields
        .iter()
        .enumerate()
        .map(|(position, field)| pb::Field {
            id: String::new(),
            name: field.name.trim().to_owned(),
            r#type: field.ty.clone(),
            required: field.required,
            unique: field.unique,
            system: false,
            hidden: field.hidden,
            options_json: serde_json::to_string(&field.options).unwrap_or_else(|_| "{}".into()),
            position: position as i32,
        })
        .collect();

    let (mut grpc, token) = authed(&client, &url).await?;
    let mut request = Request::new(pb::CreateCollectionRequest {
        collection: Some(pb::Collection {
            id: String::new(),
            name: name.to_owned(),
            r#type: collection.ty,
            options_json: serde_json::to_string(&collection.options).unwrap_or_default(),
            rules: Some(rules_pb(&collection.rules)),
            fields,
        }),
    });
    attach(&mut request, &token)?;
    let reply = grpc
        .create_collection(request)
        .await
        .map_err(|e| auth_error(&client, &url, e))?
        .into_inner();
    Ok(collection_out(&reply))
}

#[tauri::command]
pub async fn update_collection(
    client: State<'_, Client>,
    url: String,
    name: String,
    new_name: Option<String>,
    rules: RuleSet,
    fields: Vec<NewField>,
    options: Value,
) -> Result<CollectionOut, String> {
    let url = normalize_url(&url)?;
    let (mut grpc, token) = authed(&client, &url).await?;
    let fields = fields
        .iter()
        .enumerate()
        .map(|(position, field)| pb::Field {
            id: field.id.clone(),
            name: field.name.trim().to_owned(),
            r#type: field.ty.clone(),
            required: field.required,
            unique: field.unique,
            system: false,
            hidden: field.hidden,
            options_json: serde_json::to_string(&field.options).unwrap_or_else(|_| "{}".into()),
            position: position as i32,
        })
        .collect();
    let mut request = Request::new(pb::UpdateCollectionRequest {
        name,
        new_name: new_name.filter(|n| !n.trim().is_empty()),
        rules: Some(rules_pb(&rules)),
        fields: Some(pb::FieldList { items: fields }),
        options_json: Some(serde_json::to_string(&options).unwrap_or_default()),
    });
    attach(&mut request, &token)?;
    let reply = grpc
        .update_collection(request)
        .await
        .map_err(|e| auth_error(&client, &url, e))?
        .into_inner();
    Ok(collection_out(&reply))
}

#[tauri::command]
pub async fn delete_collection(
    client: State<'_, Client>,
    url: String,
    name: String,
) -> Result<bool, String> {
    let url = normalize_url(&url)?;
    let (mut grpc, token) = authed(&client, &url).await?;
    let mut request = Request::new(pb::DeleteCollectionRequest { name });
    attach(&mut request, &token)?;
    let reply = grpc
        .delete_collection(request)
        .await
        .map_err(|e| auth_error(&client, &url, e))?
        .into_inner();
    Ok(reply.deleted)
}

#[tauri::command]
pub async fn list_records(
    client: State<'_, Client>,
    url: String,
    collection: String,
    filter: Option<String>,
    sort: Option<String>,
    page: Option<u32>,
    per_page: Option<u32>,
) -> Result<RecordsPage, String> {
    let url = normalize_url(&url)?;
    let (mut grpc, token) = authed(&client, &url).await?;
    let mut request = Request::new(pb::ListRecordsRequest {
        collection,
        filter: filter.unwrap_or_default(),
        sort: sort.unwrap_or_default(),
        page: page.unwrap_or(1),
        per_page: per_page.unwrap_or(0),
    });
    attach(&mut request, &token)?;
    let reply = grpc
        .list_records(request)
        .await
        .map_err(|e| auth_error(&client, &url, e))?
        .into_inner();
    Ok(RecordsPage {
        page: reply.page,
        per_page: reply.per_page,
        total_items: reply.total_items,
        items: reply
            .items
            .iter()
            .map(|raw| serde_json::from_str(raw).unwrap_or(Value::Null))
            .collect(),
    })
}

/// One record, as plain JSON. `body` is whatever the form collected; the server
/// validates it field by field and its message goes back as the error string.
#[tauri::command]
pub async fn get_record(
    client: State<'_, Client>,
    url: String,
    collection: String,
    id: String,
) -> Result<Value, String> {
    let url = normalize_url(&url)?;
    let (mut grpc, token) = authed(&client, &url).await?;
    let mut request = Request::new(pb::GetRecordRequest { collection, id });
    attach(&mut request, &token)?;
    let reply = grpc
        .get_record(request)
        .await
        .map_err(|e| auth_error(&client, &url, e))?
        .into_inner();
    Ok(serde_json::from_str(&reply.json).unwrap_or(Value::Null))
}

#[tauri::command]
pub async fn create_record(
    client: State<'_, Client>,
    url: String,
    collection: String,
    body: Value,
) -> Result<Value, String> {
    let url = normalize_url(&url)?;
    let (mut grpc, token) = authed(&client, &url).await?;
    let mut request = Request::new(pb::CreateRecordRequest {
        collection,
        body_json: body.to_string(),
    });
    attach(&mut request, &token)?;
    let reply = grpc
        .create_record(request)
        .await
        .map_err(|e| auth_error(&client, &url, e))?
        .into_inner();
    Ok(serde_json::from_str(&reply.json).unwrap_or(Value::Null))
}

#[tauri::command]
pub async fn update_record(
    client: State<'_, Client>,
    url: String,
    collection: String,
    id: String,
    body: Value,
) -> Result<Value, String> {
    let url = normalize_url(&url)?;
    let (mut grpc, token) = authed(&client, &url).await?;
    let mut request = Request::new(pb::UpdateRecordRequest {
        collection,
        id,
        body_json: body.to_string(),
    });
    attach(&mut request, &token)?;
    let reply = grpc
        .update_record(request)
        .await
        .map_err(|e| auth_error(&client, &url, e))?
        .into_inner();
    Ok(serde_json::from_str(&reply.json).unwrap_or(Value::Null))
}

#[tauri::command]
pub async fn delete_record(
    client: State<'_, Client>,
    url: String,
    collection: String,
    id: String,
) -> Result<bool, String> {
    let url = normalize_url(&url)?;
    let (mut grpc, token) = authed(&client, &url).await?;
    let mut request = Request::new(pb::DeleteRecordRequest { collection, id });
    attach(&mut request, &token)?;
    let reply = grpc
        .delete_record(request)
        .await
        .map_err(|e| auth_error(&client, &url, e))?
        .into_inner();
    Ok(reply.deleted)
}

/// A page of request logs, newest first.
#[tauri::command]
pub async fn list_logs(
    client: State<'_, Client>,
    url: String,
    page: u32,
    per_page: u32,
    method: String,
    status_class: u32,
    collection: String,
) -> Result<LogsPage, String> {
    let url = normalize_url(&url)?;
    let (mut grpc, token) = authed(&client, &url).await?;
    let mut request = Request::new(pb::ListLogsRequest {
        page,
        per_page,
        method,
        status_class,
        collection,
    });
    attach(&mut request, &token)?;
    let reply = grpc
        .list_logs(request)
        .await
        .map_err(|e| auth_error(&client, &url, e))?
        .into_inner();
    Ok(LogsPage {
        page: reply.page,
        per_page: reply.per_page,
        total_items: reply.total_items,
        items: reply
            .items
            .into_iter()
            .map(|item| LogRow {
                id: item.id,
                method: item.method,
                path: item.path,
                status: item.status,
                duration_ms: item.duration_ms,
                ip: item.ip,
                user_agent: item.user_agent,
                referer: item.referer,
                collection: item.collection,
                created: item.created,
                updated: item.updated,
            })
            .collect(),
    })
}

/// The live log stream a page keeps open; starting another replaces it.
#[derive(Default)]
pub struct LogWatch(Mutex<Option<tauri::async_runtime::JoinHandle<()>>>);

/// Streams each new log row into `channel` until the page stops watching.
#[tauri::command]
pub async fn watch_logs(
    client: State<'_, Client>,
    watch: State<'_, LogWatch>,
    url: String,
    channel: tauri::ipc::Channel<LogRow>,
) -> Result<(), String> {
    let url = normalize_url(&url)?;
    let (mut grpc, token) = authed(&client, &url).await?;
    let mut request = Request::new(pb::WatchLogsRequest {});
    attach(&mut request, &token)?;
    let mut stream = grpc
        .watch_logs(request)
        .await
        .map_err(|e| auth_error(&client, &url, e))?
        .into_inner();
    let handle = tauri::async_runtime::spawn(async move {
        while let Ok(Some(item)) = stream.message().await {
            let sent = channel.send(LogRow {
                id: item.id,
                method: item.method,
                path: item.path,
                status: item.status,
                duration_ms: item.duration_ms,
                ip: item.ip,
                user_agent: item.user_agent,
                referer: item.referer,
                collection: item.collection,
                created: item.created,
                updated: item.updated,
            });
            if sent.is_err() {
                break;
            }
        }
    });
    let previous = watch
        .0
        .lock()
        .unwrap_or_else(|error| error.into_inner())
        .replace(handle);
    if let Some(previous) = previous {
        previous.abort();
    }
    Ok(())
}

/// Stops the live log stream, if one is open.
#[tauri::command]
pub fn unwatch_logs(watch: State<'_, LogWatch>) {
    let handle = watch
        .0
        .lock()
        .unwrap_or_else(|error| error.into_inner())
        .take();
    if let Some(handle) = handle {
        handle.abort();
    }
}

/// Deletes every stored log entry.
#[tauri::command]
pub async fn clear_logs(client: State<'_, Client>, url: String) -> Result<u64, String> {
    let url = normalize_url(&url)?;
    let (mut grpc, token) = authed(&client, &url).await?;
    let mut request = Request::new(pb::ClearLogsRequest {});
    attach(&mut request, &token)?;
    let reply = grpc
        .clear_logs(request)
        .await
        .map_err(|e| auth_error(&client, &url, e))?
        .into_inner();
    Ok(reply.deleted)
}

/// Auto-clean in days, 0 when off.
#[tauri::command]
pub async fn log_retention(client: State<'_, Client>, url: String) -> Result<i32, String> {
    let url = normalize_url(&url)?;
    let (mut grpc, token) = authed(&client, &url).await?;
    let mut request = Request::new(pb::GetLogRetentionRequest {});
    attach(&mut request, &token)?;
    let reply = grpc
        .get_log_retention(request)
        .await
        .map_err(|e| auth_error(&client, &url, e))?
        .into_inner();
    Ok(reply.days)
}

/// Sets auto-clean; 0 turns it off.
#[tauri::command]
pub async fn set_log_retention(
    client: State<'_, Client>,
    url: String,
    days: i32,
) -> Result<i32, String> {
    let url = normalize_url(&url)?;
    let (mut grpc, token) = authed(&client, &url).await?;
    let mut request = Request::new(pb::SetLogRetentionRequest { days });
    attach(&mut request, &token)?;
    let reply = grpc
        .set_log_retention(request)
        .await
        .map_err(|e| auth_error(&client, &url, e))?
        .into_inner();
    Ok(reply.days)
}

/// Whether `/api/realtime` accepts connections.
#[tauri::command]
pub async fn realtime(client: State<'_, Client>, url: String) -> Result<bool, String> {
    let url = normalize_url(&url)?;
    let (mut grpc, token) = authed(&client, &url).await?;
    let mut request = Request::new(pb::GetRealtimeRequest {});
    attach(&mut request, &token)?;
    let reply = grpc
        .get_realtime(request)
        .await
        .map_err(|e| auth_error(&client, &url, e))?
        .into_inner();
    Ok(reply.enabled)
}

#[tauri::command]
pub async fn set_realtime(
    client: State<'_, Client>,
    url: String,
    enabled: bool,
) -> Result<bool, String> {
    let url = normalize_url(&url)?;
    let (mut grpc, token) = authed(&client, &url).await?;
    let mut request = Request::new(pb::SetRealtimeRequest { enabled });
    attach(&mut request, &token)?;
    let reply = grpc
        .set_realtime(request)
        .await
        .map_err(|e| auth_error(&client, &url, e))?
        .into_inner();
    Ok(reply.enabled)
}

/// Every origin a browser page may call the API from; `*` alone allows any.
#[tauri::command]
pub async fn cors(client: State<'_, Client>, url: String) -> Result<Vec<String>, String> {
    let url = normalize_url(&url)?;
    let (mut grpc, token) = authed(&client, &url).await?;
    let mut request = Request::new(pb::GetCorsRequest {});
    attach(&mut request, &token)?;
    let reply = grpc
        .get_cors(request)
        .await
        .map_err(|e| auth_error(&client, &url, e))?
        .into_inner();
    Ok(reply.origins)
}

/// Replaces the list whole; the reply is the list as the server stored it.
#[tauri::command]
pub async fn set_cors(
    client: State<'_, Client>,
    url: String,
    origins: Vec<String>,
) -> Result<Vec<String>, String> {
    let url = normalize_url(&url)?;
    let (mut grpc, token) = authed(&client, &url).await?;
    let mut request = Request::new(pb::SetCorsRequest { origins });
    attach(&mut request, &token)?;
    let reply = grpc
        .set_cors(request)
        .await
        .map_err(|e| auth_error(&client, &url, e))?
        .into_inner();
    Ok(reply.origins)
}

/// The deployed record-event hooks. `source` is what the Studio edits; `compiled`
/// is what the server runs, so a plain-JS source needs no compiler in the loop.
#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct HooksSetting {
    pub source: String,
    pub compiled: String,
    pub enabled: bool,
}

impl From<pb::HooksSetting> for HooksSetting {
    fn from(setting: pb::HooksSetting) -> Self {
        HooksSetting {
            source: setting.source,
            compiled: setting.compiled,
            enabled: setting.enabled,
        }
    }
}

/// What one sandbox run produced.
#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct HookTest {
    /// False when the program never defined the event's function.
    pub handled: bool,
    /// The record the hook returned; empty when it returned nothing.
    pub record_json: String,
    pub logs: Vec<String>,
}

/// The hooks as they stand on the server.
#[tauri::command]
pub async fn hooks(client: State<'_, Client>, url: String) -> Result<HooksSetting, String> {
    let url = normalize_url(&url)?;
    let (mut grpc, token) = authed(&client, &url).await?;
    let mut request = Request::new(pb::GetHooksRequest {});
    attach(&mut request, &token)?;
    let reply = grpc
        .get_hooks(request)
        .await
        .map_err(|e| auth_error(&client, &url, e))?
        .into_inner();
    Ok(reply.into())
}

/// Deploy: the program runs on the next record write the server serves.
#[tauri::command]
pub async fn save_hooks(
    client: State<'_, Client>,
    url: String,
    hooks: HooksSetting,
) -> Result<HooksSetting, String> {
    let url = normalize_url(&url)?;
    let (mut grpc, token) = authed(&client, &url).await?;
    let mut request = Request::new(pb::SetHooksRequest {
        source: hooks.source,
        compiled: hooks.compiled,
        enabled: hooks.enabled,
    });
    attach(&mut request, &token)?;
    let reply = grpc
        .set_hooks(request)
        .await
        .map_err(|e| auth_error(&client, &url, e))?
        .into_inner();
    Ok(reply.into())
}

/// Run a program once against a record, writing nothing.
#[tauri::command]
pub async fn test_hook(
    client: State<'_, Client>,
    url: String,
    program: String,
    event: String,
    collection: String,
    record_json: String,
) -> Result<HookTest, String> {
    let url = normalize_url(&url)?;
    let (mut grpc, token) = authed(&client, &url).await?;
    let mut request = Request::new(pb::TestHookRequest {
        program,
        event,
        collection,
        record_json,
    });
    attach(&mut request, &token)?;
    let reply = grpc
        .test_hook(request)
        .await
        .map_err(|e| auth_error(&client, &url, e))?
        .into_inner();
    Ok(HookTest {
        handled: reply.handled,
        record_json: reply.record_json,
        logs: reply.logs,
    })
}

/// Where file bytes live. `secretAccessKey` is only ever sent in; a reply has
/// `hasSecret` instead.
#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct StorageSetting {
    pub backend: String,
    pub dir: String,
    pub endpoint: String,
    pub region: String,
    pub bucket: String,
    pub access_key_id: String,
    pub secret_access_key: String,
    pub prefix: String,
    pub public_base_url: String,
    pub force_path_style: bool,
    pub presign_ttl: u64,
    pub has_secret: bool,
}

impl From<pb::StorageSetting> for StorageSetting {
    fn from(setting: pb::StorageSetting) -> Self {
        StorageSetting {
            backend: setting.backend,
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
            has_secret: setting.has_secret,
        }
    }
}

impl From<StorageSetting> for pb::StorageSetting {
    fn from(setting: StorageSetting) -> Self {
        pb::StorageSetting {
            backend: setting.backend,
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
            has_secret: setting.has_secret,
        }
    }
}

#[tauri::command]
pub async fn storage(client: State<'_, Client>, url: String) -> Result<StorageSetting, String> {
    let url = normalize_url(&url)?;
    let (mut grpc, token) = authed(&client, &url).await?;
    let mut request = Request::new(pb::GetStorageRequest {});
    attach(&mut request, &token)?;
    let reply = grpc
        .get_storage(request)
        .await
        .map_err(|e| auth_error(&client, &url, e))?
        .into_inner();
    Ok(reply.into())
}

#[tauri::command]
pub async fn save_storage(
    client: State<'_, Client>,
    url: String,
    storage: StorageSetting,
) -> Result<StorageSetting, String> {
    let url = normalize_url(&url)?;
    let (mut grpc, token) = authed(&client, &url).await?;
    let mut request = Request::new(pb::SetStorageRequest {
        storage: Some(storage.into()),
    });
    attach(&mut request, &token)?;
    let reply = grpc
        .set_storage(request)
        .await
        .map_err(|e| auth_error(&client, &url, e))?
        .into_inner();
    Ok(reply.into())
}

/// Writes, reads and removes one probe object; the error names the failed step.
#[tauri::command]
pub async fn test_storage(
    client: State<'_, Client>,
    url: String,
    storage: StorageSetting,
) -> Result<Option<String>, String> {
    let url = normalize_url(&url)?;
    let (mut grpc, token) = authed(&client, &url).await?;
    let mut request = Request::new(pb::TestStorageRequest {
        storage: Some(storage.into()),
    });
    attach(&mut request, &token)?;
    let reply = grpc
        .test_storage(request)
        .await
        .map_err(|e| auth_error(&client, &url, e))?
        .into_inner();
    Ok((!reply.ok).then_some(reply.error))
}

/// One stored API key. The raw value is returned only by [`create_api_key`].
#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ApiKey {
    pub id: String,
    /// RFC 3339, UTC.
    pub created: String,
    /// RFC 3339, UTC; `None` when the key does not expire.
    pub expires_at: Option<String>,
    pub revoked: bool,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct CreatedApiKey {
    pub key: String,
    pub item: ApiKey,
}

fn api_key(item: pb::ApiKey) -> ApiKey {
    ApiKey {
        id: item.id,
        created: item.created,
        expires_at: (!item.expires_at.is_empty()).then_some(item.expires_at),
        revoked: item.revoked,
    }
}

#[tauri::command]
pub async fn list_api_keys(client: State<'_, Client>, url: String) -> Result<Vec<ApiKey>, String> {
    let url = normalize_url(&url)?;
    let (mut grpc, token) = authed(&client, &url).await?;
    let mut request = Request::new(pb::ListApiKeysRequest {});
    attach(&mut request, &token)?;
    let reply = grpc
        .list_api_keys(request)
        .await
        .map_err(|e| auth_error(&client, &url, e))?
        .into_inner();
    Ok(reply.items.into_iter().map(api_key).collect())
}

#[tauri::command]
pub async fn create_api_key(
    client: State<'_, Client>,
    url: String,
    expires_in_days: i32,
) -> Result<CreatedApiKey, String> {
    let url = normalize_url(&url)?;
    let (mut grpc, token) = authed(&client, &url).await?;
    let mut request = Request::new(pb::CreateApiKeyRequest { expires_in_days });
    attach(&mut request, &token)?;
    let reply = grpc
        .create_api_key(request)
        .await
        .map_err(|e| auth_error(&client, &url, e))?
        .into_inner();
    let item = reply
        .item
        .map(api_key)
        .ok_or_else(|| "the server returned no key".to_string())?;
    Ok(CreatedApiKey {
        key: reply.key,
        item,
    })
}

#[tauri::command]
pub async fn revoke_api_key(
    client: State<'_, Client>,
    url: String,
    id: String,
) -> Result<bool, String> {
    let url = normalize_url(&url)?;
    let (mut grpc, token) = authed(&client, &url).await?;
    let mut request = Request::new(pb::RevokeApiKeyRequest { id });
    attach(&mut request, &token)?;
    let reply = grpc
        .revoke_api_key(request)
        .await
        .map_err(|e| auth_error(&client, &url, e))?
        .into_inner();
    Ok(reply.revoked)
}

/// One stored scheduled job. Timestamps are RFC 3339, UTC; `None` when the job has
/// never run, or has no next occurrence.
#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct CronJob {
    pub id: String,
    pub name: String,
    pub expression: String,
    pub timezone: String,
    pub enabled: bool,
    pub action: String,
    /// The action's settings, as the JSON object string the server stores.
    pub config: String,
    /// `ok`, `error`, or `None` before the first run.
    pub last_status: Option<String>,
    pub last_error: Option<String>,
    pub last_duration_ms: Option<i32>,
    pub last_run_at: Option<String>,
    pub next_run_at: Option<String>,
    pub created: String,
    pub updated: String,
}

/// What the editor sends. Every field is the form's value, so a save replaces the
/// job whole; `None` on an update leaves nothing to guess.
#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct CronInput {
    pub name: String,
    pub expression: String,
    pub timezone: String,
    pub enabled: bool,
    pub action: String,
    pub config: serde_json::Value,
}

fn cron_job(item: pb::CronJob) -> CronJob {
    let present = |value: String| (!value.is_empty()).then_some(value);
    CronJob {
        id: item.id,
        name: item.name,
        expression: item.expression,
        timezone: item.timezone,
        enabled: item.enabled,
        action: item.action,
        config: item.config,
        last_status: present(item.last_status),
        last_error: present(item.last_error),
        last_duration_ms: (item.last_duration_ms != 0).then_some(item.last_duration_ms),
        last_run_at: present(item.last_run_at),
        next_run_at: present(item.next_run_at),
        created: item.created,
        updated: item.updated,
    }
}

fn cron_input(job: CronInput) -> pb::CronInput {
    pb::CronInput {
        name: job.name,
        expression: job.expression,
        timezone: job.timezone,
        enabled: job.enabled,
        action: job.action,
        config: job.config.to_string(),
    }
}

#[tauri::command]
pub async fn list_crons(client: State<'_, Client>, url: String) -> Result<Vec<CronJob>, String> {
    let url = normalize_url(&url)?;
    let (mut grpc, token) = authed(&client, &url).await?;
    let mut request = Request::new(pb::ListCronsRequest {});
    attach(&mut request, &token)?;
    let reply = grpc
        .list_crons(request)
        .await
        .map_err(|e| auth_error(&client, &url, e))?
        .into_inner();
    Ok(reply.items.into_iter().map(cron_job).collect())
}

#[tauri::command]
pub async fn get_cron(
    client: State<'_, Client>,
    url: String,
    id: String,
) -> Result<CronJob, String> {
    let url = normalize_url(&url)?;
    let (mut grpc, token) = authed(&client, &url).await?;
    let mut request = Request::new(pb::GetCronRequest { id });
    attach(&mut request, &token)?;
    let reply = grpc
        .get_cron(request)
        .await
        .map_err(|e| auth_error(&client, &url, e))?
        .into_inner();
    Ok(cron_job(reply))
}

#[tauri::command]
pub async fn create_cron(
    client: State<'_, Client>,
    url: String,
    job: CronInput,
) -> Result<CronJob, String> {
    let url = normalize_url(&url)?;
    let (mut grpc, token) = authed(&client, &url).await?;
    let mut request = Request::new(pb::CreateCronRequest {
        job: Some(cron_input(job)),
    });
    attach(&mut request, &token)?;
    let reply = grpc
        .create_cron(request)
        .await
        .map_err(|e| auth_error(&client, &url, e))?
        .into_inner();
    Ok(cron_job(reply))
}

#[tauri::command]
pub async fn update_cron(
    client: State<'_, Client>,
    url: String,
    id: String,
    job: CronInput,
) -> Result<CronJob, String> {
    let url = normalize_url(&url)?;
    let (mut grpc, token) = authed(&client, &url).await?;
    let mut request = Request::new(pb::UpdateCronRequest {
        id,
        job: Some(cron_input(job)),
    });
    attach(&mut request, &token)?;
    let reply = grpc
        .update_cron(request)
        .await
        .map_err(|e| auth_error(&client, &url, e))?
        .into_inner();
    Ok(cron_job(reply))
}

#[tauri::command]
pub async fn delete_cron(
    client: State<'_, Client>,
    url: String,
    id: String,
) -> Result<bool, String> {
    let url = normalize_url(&url)?;
    let (mut grpc, token) = authed(&client, &url).await?;
    let mut request = Request::new(pb::DeleteCronRequest { id });
    attach(&mut request, &token)?;
    grpc.delete_cron(request)
        .await
        .map_err(|e| auth_error(&client, &url, e))?;
    Ok(true)
}

#[tauri::command]
pub async fn run_cron(
    client: State<'_, Client>,
    url: String,
    id: String,
) -> Result<CronJob, String> {
    let url = normalize_url(&url)?;
    let (mut grpc, token) = authed(&client, &url).await?;
    let mut request = Request::new(pb::RunCronRequest { id });
    attach(&mut request, &token)?;
    let reply = grpc
        .run_cron(request)
        .await
        .map_err(|e| auth_error(&client, &url, e))?
        .into_inner();
    Ok(cron_job(reply))
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct PluginItem {
    pub id: String,
    pub name: String,
    pub version: String,
    pub api: u32,
    pub sha256: String,
    pub enabled: bool,
    pub manifest: String,
}

fn plugin_item(item: pb::PluginItem) -> PluginItem {
    PluginItem {
        id: item.id,
        name: item.name,
        version: item.version,
        api: item.api,
        sha256: item.sha256,
        enabled: item.enabled,
        manifest: item.manifest,
    }
}

#[tauri::command]
pub async fn list_plugins(
    client: State<'_, Client>,
    url: String,
) -> Result<Vec<PluginItem>, String> {
    let url = normalize_url(&url)?;
    let (mut grpc, token) = authed(&client, &url).await?;
    let mut request = Request::new(pb::ListPluginsRequest {});
    attach(&mut request, &token)?;
    let reply = grpc
        .list_plugins(request)
        .await
        .map_err(|e| auth_error(&client, &url, e))?
        .into_inner();
    Ok(reply.items.into_iter().map(plugin_item).collect())
}

#[tauri::command]
pub async fn install_plugin(
    client: State<'_, Client>,
    url: String,
    manifest: String,
    wasm: String,
    signature: String,
) -> Result<PluginItem, String> {
    use base64::Engine;
    let wasm = base64::engine::general_purpose::STANDARD
        .decode(wasm)
        .map_err(|e| format!("The plugin wasm is not valid base64: {e}"))?;
    let signature = if signature.trim().is_empty() {
        Vec::new()
    } else {
        base64::engine::general_purpose::STANDARD
            .decode(signature.trim())
            .map_err(|e| format!("The plugin signature is not valid base64: {e}"))?
    };
    let url = normalize_url(&url)?;
    let (mut grpc, token) = authed(&client, &url).await?;
    let mut request = Request::new(pb::InstallPluginRequest {
        manifest,
        wasm,
        signature,
    });
    attach(&mut request, &token)?;
    let reply = grpc
        .install_plugin(request)
        .await
        .map_err(|e| auth_error(&client, &url, e))?
        .into_inner();
    Ok(plugin_item(reply))
}

#[tauri::command]
pub async fn set_plugin_enabled(
    client: State<'_, Client>,
    url: String,
    id: String,
    enabled: bool,
) -> Result<PluginItem, String> {
    let url = normalize_url(&url)?;
    let (mut grpc, token) = authed(&client, &url).await?;
    let mut request = Request::new(pb::SetPluginEnabledRequest { id, enabled });
    attach(&mut request, &token)?;
    let reply = grpc
        .set_plugin_enabled(request)
        .await
        .map_err(|e| auth_error(&client, &url, e))?
        .into_inner();
    Ok(plugin_item(reply))
}

#[tauri::command]
pub async fn delete_plugin(
    client: State<'_, Client>,
    url: String,
    id: String,
    purge_collections: bool,
) -> Result<bool, String> {
    let url = normalize_url(&url)?;
    let (mut grpc, token) = authed(&client, &url).await?;
    let mut request = Request::new(pb::DeletePluginRequest {
        id,
        purge_collections,
    });
    attach(&mut request, &token)?;
    grpc.delete_plugin(request)
        .await
        .map_err(|e| auth_error(&client, &url, e))?;
    Ok(true)
}

#[tauri::command]
pub async fn get_plugin_setting(
    client: State<'_, Client>,
    url: String,
    id: String,
    key: String,
) -> Result<Option<String>, String> {
    let url = normalize_url(&url)?;
    let (mut grpc, token) = authed(&client, &url).await?;
    let mut request = Request::new(pb::GetPluginSettingRequest { id, key });
    attach(&mut request, &token)?;
    let reply = grpc
        .get_plugin_setting(request)
        .await
        .map_err(|e| auth_error(&client, &url, e))?
        .into_inner();
    Ok(reply.has_value.then_some(reply.value))
}

#[tauri::command]
pub async fn set_plugin_setting(
    client: State<'_, Client>,
    url: String,
    id: String,
    key: String,
    value: String,
) -> Result<String, String> {
    let url = normalize_url(&url)?;
    let (mut grpc, token) = authed(&client, &url).await?;
    let mut request = Request::new(pb::SetPluginSettingRequest { id, key, value });
    attach(&mut request, &token)?;
    let reply = grpc
        .set_plugin_setting(request)
        .await
        .map_err(|e| auth_error(&client, &url, e))?
        .into_inner();
    Ok(reply.value)
}

#[tauri::command]
pub async fn set_plugin_secret(
    client: State<'_, Client>,
    url: String,
    id: String,
    key: String,
    value: String,
) -> Result<bool, String> {
    let url = normalize_url(&url)?;
    let (mut grpc, token) = authed(&client, &url).await?;
    let mut request = Request::new(pb::SetPluginSecretRequest { id, key, value });
    attach(&mut request, &token)?;
    let reply = grpc
        .set_plugin_secret(request)
        .await
        .map_err(|e| auth_error(&client, &url, e))?
        .into_inner();
    Ok(reply.configured)
}

#[tauri::command]
pub async fn delete_plugin_secret(
    client: State<'_, Client>,
    url: String,
    id: String,
    key: String,
) -> Result<bool, String> {
    let url = normalize_url(&url)?;
    let (mut grpc, token) = authed(&client, &url).await?;
    let mut request = Request::new(pb::DeletePluginSecretRequest { id, key });
    attach(&mut request, &token)?;
    let reply = grpc
        .delete_plugin_secret(request)
        .await
        .map_err(|e| auth_error(&client, &url, e))?
        .into_inner();
    Ok(reply.configured)
}

#[tauri::command]
pub async fn preview_cron(
    client: State<'_, Client>,
    url: String,
    expression: String,
    timezone: String,
) -> Result<Vec<String>, String> {
    let url = normalize_url(&url)?;
    let (mut grpc, token) = authed(&client, &url).await?;
    let mut request = Request::new(pb::PreviewCronRequest {
        expression,
        timezone,
    });
    attach(&mut request, &token)?;
    let reply = grpc
        .preview_cron(request)
        .await
        .map_err(|e| auth_error(&client, &url, e))?
        .into_inner();
    Ok(reply.runs)
}

/// Outgoing auth mail. The password is written but never read back; `hasPassword`
/// only says whether one is stored.
#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct MailSettings {
    pub sender_name: String,
    pub sender_address: String,
    pub smtp_enabled: bool,
    pub host: String,
    pub port: u16,
    pub username: String,
    pub has_password: bool,
}

fn mail_settings(settings: pb::MailSettings) -> MailSettings {
    MailSettings {
        sender_name: settings.sender_name,
        sender_address: settings.sender_address,
        smtp_enabled: settings.smtp_enabled,
        host: settings.host,
        port: settings.port.max(0) as u16,
        username: settings.username,
        has_password: settings.has_password,
    }
}

#[tauri::command]
pub async fn get_mail_settings(
    client: State<'_, Client>,
    url: String,
) -> Result<MailSettings, String> {
    let url = normalize_url(&url)?;
    let (mut grpc, token) = authed(&client, &url).await?;
    let mut request = Request::new(pb::GetMailSettingsRequest {});
    attach(&mut request, &token)?;
    let reply = grpc
        .get_mail_settings(request)
        .await
        .map_err(|e| auth_error(&client, &url, e))?
        .into_inner();
    Ok(mail_settings(reply))
}

#[tauri::command]
pub async fn set_mail_settings(
    client: State<'_, Client>,
    url: String,
    settings: MailSettings,
    password: String,
) -> Result<MailSettings, String> {
    let url = normalize_url(&url)?;
    let (mut grpc, token) = authed(&client, &url).await?;
    let mut request = Request::new(pb::SetMailSettingsRequest {
        settings: Some(pb::MailSettings {
            sender_name: settings.sender_name,
            sender_address: settings.sender_address,
            smtp_enabled: settings.smtp_enabled,
            host: settings.host,
            port: settings.port as i32,
            username: settings.username,
            has_password: settings.has_password,
        }),
        password,
    });
    attach(&mut request, &token)?;
    let reply = grpc
        .set_mail_settings(request)
        .await
        .map_err(|e| auth_error(&client, &url, e))?
        .into_inner();
    Ok(mail_settings(reply))
}

/// A sign-in provider. The endpoints are the server's; a registration supplies the
/// id and the secret, and the secret is only ever sent in.
#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Oauth2Provider {
    /// `google`, `github`, or a name for an issuer-based provider.
    pub name: String,
    pub client_id: String,
    /// Empty when one is stored: leaving it empty keeps the stored secret.
    pub client_secret: String,
    /// Whether a secret is stored; the value never leaves the server.
    pub has_client_secret: bool,
    /// e.g. `https://appleid.apple.com`; empty for google and github.
    pub issuer: String,
    /// Space separated; empty takes the provider's default.
    pub scope: String,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Oauth2Settings {
    pub providers: Vec<Oauth2Provider>,
}

fn oauth2_settings(settings: pb::Oauth2Settings) -> Oauth2Settings {
    Oauth2Settings {
        providers: settings
            .providers
            .into_iter()
            .map(|p| Oauth2Provider {
                name: p.name,
                client_id: p.client_id,
                client_secret: String::new(),
                has_client_secret: p.has_client_secret,
                issuer: p.issuer,
                scope: p.scope,
            })
            .collect(),
    }
}

#[tauri::command]
pub async fn get_oauth2(client: State<'_, Client>, url: String) -> Result<Oauth2Settings, String> {
    let url = normalize_url(&url)?;
    let (mut grpc, token) = authed(&client, &url).await?;
    let mut request = Request::new(pb::GetOauth2Request {});
    attach(&mut request, &token)?;
    let reply = grpc
        .get_oauth2(request)
        .await
        .map_err(|e| auth_error(&client, &url, e))?
        .into_inner();
    Ok(oauth2_settings(reply))
}

#[tauri::command]
pub async fn set_oauth2(
    client: State<'_, Client>,
    url: String,
    providers: Vec<Oauth2Provider>,
) -> Result<Oauth2Settings, String> {
    let url = normalize_url(&url)?;
    let (mut grpc, token) = authed(&client, &url).await?;
    let mut request = Request::new(pb::SetOauth2Request {
        providers: providers
            .into_iter()
            .map(|p| pb::Oauth2Provider {
                name: p.name,
                client_id: p.client_id,
                client_secret: p.client_secret,
                has_client_secret: p.has_client_secret,
                issuer: p.issuer,
                scope: p.scope,
            })
            .collect(),
    });
    attach(&mut request, &token)?;
    let reply = grpc
        .set_oauth2(request)
        .await
        .map_err(|e| auth_error(&client, &url, e))?
        .into_inner();
    Ok(oauth2_settings(reply))
}

/// A table the server keeps for itself, read-only.
#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SystemTable {
    pub name: String,
    pub rows: u64,
    pub columns: Vec<SystemColumn>,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SystemColumn {
    pub name: String,
    #[serde(rename = "type")]
    pub r#type: String,
}

#[tauri::command]
pub async fn list_system_tables(
    client: State<'_, Client>,
    url: String,
) -> Result<Vec<SystemTable>, String> {
    let url = normalize_url(&url)?;
    let (mut grpc, token) = authed(&client, &url).await?;
    let mut request = Request::new(pb::ListSystemTablesRequest {});
    attach(&mut request, &token)?;
    let reply = grpc
        .list_system_tables(request)
        .await
        .map_err(|e| auth_error(&client, &url, e))?
        .into_inner();
    Ok(reply
        .tables
        .into_iter()
        .map(|t| SystemTable {
            name: t.name,
            rows: t.rows,
            columns: t
                .columns
                .into_iter()
                .map(|c| SystemColumn {
                    name: c.name,
                    r#type: c.r#type,
                })
                .collect(),
        })
        .collect())
}

/// A table and its columns, as the SQL editors complete against.
#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SqlTable {
    pub name: String,
    pub columns: Vec<SystemColumn>,
}

/// One statement's outcome. `rows` keeps NULL as `null`, not as empty text.
#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SqlResult {
    pub columns: Vec<String>,
    pub rows: Vec<Vec<Option<String>>>,
    pub affected: u64,
    pub truncated: bool,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct RunSqlReply {
    pub results: Vec<SqlResult>,
    pub duration_ms: f64,
}

#[tauri::command]
pub async fn sql_schema(client: State<'_, Client>, url: String) -> Result<Vec<SqlTable>, String> {
    let url = normalize_url(&url)?;
    let (mut grpc, token) = authed(&client, &url).await?;
    let mut request = Request::new(pb::SqlSchemaRequest {});
    attach(&mut request, &token)?;
    let reply = grpc
        .sql_schema(request)
        .await
        .map_err(|e| auth_error(&client, &url, e))?
        .into_inner();
    Ok(reply
        .tables
        .into_iter()
        .map(|t| SqlTable {
            name: t.name,
            columns: t
                .columns
                .into_iter()
                .map(|c| SystemColumn {
                    name: c.name,
                    r#type: c.r#type,
                })
                .collect(),
        })
        .collect())
}

#[tauri::command]
pub async fn run_sql(
    client: State<'_, Client>,
    url: String,
    statement: String,
) -> Result<RunSqlReply, String> {
    let url = normalize_url(&url)?;
    let (mut grpc, token) = authed(&client, &url).await?;
    let mut request = Request::new(pb::RunSqlRequest { statement });
    attach(&mut request, &token)?;
    let reply = grpc
        .run_sql(request)
        .await
        .map_err(|e| auth_error(&client, &url, e))?
        .into_inner();
    Ok(RunSqlReply {
        results: reply
            .results
            .into_iter()
            .map(|r| SqlResult {
                columns: r.columns,
                // The server writes an array of string-or-null rows; a shape
                // that ever fails to parse shows as an empty result, not an error.
                rows: serde_json::from_str(&r.rows_json).unwrap_or_default(),
                affected: r.affected,
                truncated: r.truncated,
            })
            .collect(),
        duration_ms: reply.duration_ms,
    })
}

/// Who may read and write library uploads; `None` is nobody but the studio.
#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct FileRules {
    pub read: Option<String>,
    pub write: Option<String>,
}

fn file_rules(rules: pb::FileRules) -> FileRules {
    FileRules {
        read: rules.read,
        write: rules.write,
    }
}

fn file_item(item: pb::FileItem) -> FileItem {
    FileItem {
        id: item.id,
        name: item.name,
        mime: item.mime_type,
        size: item.size,
        width: item.width,
        height: item.height,
        url: item.url,
    }
}

#[tauri::command]
pub async fn list_files(
    client: State<'_, Client>,
    url: String,
    page: Option<u32>,
    per_page: Option<u32>,
) -> Result<FilesPage, String> {
    let url = normalize_url(&url)?;
    let (mut grpc, token) = authed(&client, &url).await?;
    let mut request = Request::new(pb::ListFilesRequest {
        page: page.unwrap_or(1),
        per_page: per_page.unwrap_or(60),
    });
    attach(&mut request, &token)?;
    let reply = grpc
        .list_files(request)
        .await
        .map_err(|e| auth_error(&client, &url, e))?
        .into_inner();
    Ok(FilesPage {
        page: reply.page,
        per_page: reply.per_page,
        total_items: reply.total_items,
        items: reply.items.into_iter().map(file_item).collect(),
    })
}

/// The bytes arrive base64 because the IPC channel carries text cheaply.
#[tauri::command]
pub async fn upload_file(
    client: State<'_, Client>,
    url: String,
    filename: String,
    mime_type: String,
    data: String,
) -> Result<FileItem, String> {
    use base64::Engine;
    let bytes = base64::engine::general_purpose::STANDARD
        .decode(data)
        .map_err(|e| format!("The upload is not valid base64: {e}"))?;
    if bytes.is_empty() {
        return Err("The file is empty.".to_owned());
    }
    let url = normalize_url(&url)?;
    let (mut grpc, token) = authed(&client, &url).await?;
    let mut request = Request::new(pb::UploadFileRequest {
        filename,
        mime_type,
        data: bytes,
    });
    attach(&mut request, &token)?;
    let reply = grpc
        .upload_file(request)
        .await
        .map_err(|e| auth_error(&client, &url, e))?
        .into_inner();
    Ok(file_item(reply))
}

#[tauri::command]
pub async fn delete_file(
    client: State<'_, Client>,
    url: String,
    name: String,
) -> Result<bool, String> {
    let url = normalize_url(&url)?;
    let (mut grpc, token) = authed(&client, &url).await?;
    let mut request = Request::new(pb::DeleteFileRequest { name });
    attach(&mut request, &token)?;
    let reply = grpc
        .delete_file(request)
        .await
        .map_err(|e| auth_error(&client, &url, e))?
        .into_inner();
    Ok(reply.deleted)
}

#[tauri::command]
pub async fn get_file_rules(client: State<'_, Client>, url: String) -> Result<FileRules, String> {
    let url = normalize_url(&url)?;
    let (mut grpc, token) = authed(&client, &url).await?;
    let mut request = Request::new(pb::GetFileRulesRequest {});
    attach(&mut request, &token)?;
    let rules = grpc
        .get_file_rules(request)
        .await
        .map_err(|e| auth_error(&client, &url, e))?
        .into_inner();
    Ok(file_rules(rules))
}

#[tauri::command]
pub async fn set_file_rules(
    client: State<'_, Client>,
    url: String,
    rules: FileRules,
) -> Result<FileRules, String> {
    let url = normalize_url(&url)?;
    let (mut grpc, token) = authed(&client, &url).await?;
    let mut request = Request::new(pb::SetFileRulesRequest {
        rules: Some(pb::FileRules {
            read: rules.read,
            write: rules.write,
        }),
    });
    attach(&mut request, &token)?;
    let rules = grpc
        .set_file_rules(request)
        .await
        .map_err(|e| auth_error(&client, &url, e))?
        .into_inner();
    Ok(file_rules(rules))
}

/// Serves `/api/files/{name}[/{size}]` for the `lz://` scheme the webview loads.
pub async fn read_file(app: &tauri::AppHandle, path: &str) -> Result<(String, Vec<u8>), String> {
    use tauri::Manager;
    let client = app.state::<Client>();
    let url = client
        .current_project()
        .ok_or_else(|| "No project is open.".to_owned())?;
    let (mut grpc, token) = authed(&client, &url).await?;
    let mut segments = path.trim_start_matches('/').splitn(4, '/');
    // `/api/files/{name}` or `/api/files/{name}/{size}`
    let _api = segments.next();
    let _files = segments.next();
    let name = segments.next().unwrap_or_default().to_owned();
    let size = segments.next().unwrap_or_default().to_owned();
    let mut request = Request::new(pb::ReadFileRequest { name, size });
    attach(&mut request, &token)?;
    let reply = grpc
        .read_file(request)
        .await
        .map_err(|e| auth_error(&client, &url, e))?
        .into_inner();
    Ok((reply.mime_type, reply.data))
}

/// A file travels in one gRPC message, so both directions need room for it.
const MAX_FILE: usize = 32 * 1024 * 1024;

async fn connect(url: &str) -> Result<StudioClient<GrpcChannel>, String> {
    let mut endpoint = Endpoint::from_shared(url.to_owned())
        .map_err(|e| format!("Invalid server URL: {e}"))?
        .connect_timeout(Duration::from_secs(5));
    if url.starts_with("https://") {
        endpoint = endpoint
            .tls_config(ClientTlsConfig::new().with_enabled_roots())
            .map_err(|e| format!("TLS setup failed: {e}"))?;
    }
    let channel = endpoint
        .connect()
        .await
        .map_err(|e| format!("cannot reach {url}: {e}"))?;
    Ok(StudioClient::new(channel)
        .max_decoding_message_size(MAX_FILE + 4096)
        .max_encoding_message_size(MAX_FILE + 4096))
}

async fn login(client: &Client, url: &str) -> Result<SessionInfo, String> {
    let key = client
        .device(url)?
        .filter(DeviceKey::is_enrolled)
        .ok_or_else(|| "This device is not enrolled with this project yet.".to_owned())?;
    let mut grpc = connect(url).await?;
    let nonce = grpc
        .nonce(pb::NonceRequest {
            device_id: key.device_id.clone(),
        })
        .await
        .map_err(grpc_error)?
        .into_inner();
    let timestamp = now_secs();
    let signature = key.sign(&signed_message(&nonce.nonce, url, timestamp))?;
    let reply = grpc
        .session(pb::SessionRequest {
            device_id: key.device_id.clone(),
            nonce: nonce.nonce,
            url: url.to_owned(),
            timestamp,
            signature,
        })
        .await
        .map_err(grpc_error)?
        .into_inner();
    client.store_session(url, reply.token, reply.expires_at);
    Ok(SessionInfo {
        device_id: key.device_id,
        device_name: key.device_name,
        expires_at: reply.expires_at,
    })
}

async fn authed(client: &Client, url: &str) -> Result<(StudioClient<GrpcChannel>, String), String> {
    // The `lz://` handler serves images for whichever project is open.
    client.open_project(url);
    let token = match client.token(url) {
        Some(token) => token,
        None => {
            login(client, url).await?;
            client
                .token(url)
                .ok_or_else(|| "The server did not return a session.".to_owned())?
        }
    };
    Ok((connect(url).await?, token))
}

fn attach<T>(request: &mut Request<T>, token: &str) -> Result<(), String> {
    let value = MetadataValue::try_from(format!("Bearer {token}"))
        .map_err(|_| "The session token is not valid metadata.".to_owned())?;
    request.metadata_mut().insert("authorization", value);
    Ok(())
}

fn grpc_error(err: tonic::Status) -> String {
    match err.code() {
        Code::Unauthenticated => "The session is no longer valid. Reconnect to the project.".into(),
        Code::Unavailable => format!("Cannot reach the server: {}", err.message()),
        _ => err.message().to_owned(),
    }
}

fn auth_error(client: &Client, url: &str, err: tonic::Status) -> String {
    if err.code() == Code::Unauthenticated {
        client.clear_session(url);
    }
    grpc_error(err)
}

fn rules_pb(rules: &RuleSet) -> pb::Rules {
    pb::Rules {
        list_rule: rule(&rules.list_rule),
        view_rule: rule(&rules.view_rule),
        create_rule: rule(&rules.create_rule),
        update_rule: rule(&rules.update_rule),
        delete_rule: rule(&rules.delete_rule),
    }
}

/// `null` is locked and `""` is public; both are meaningful, so only trim text.
fn rule(value: &Option<String>) -> Option<String> {
    value.as_ref().map(|s| s.trim().to_owned())
}

fn rules_out(rules: Option<&pb::Rules>) -> RuleSet {
    match rules {
        Some(rules) => RuleSet {
            list_rule: rules.list_rule.clone(),
            view_rule: rules.view_rule.clone(),
            create_rule: rules.create_rule.clone(),
            update_rule: rules.update_rule.clone(),
            delete_rule: rules.delete_rule.clone(),
        },
        None => RuleSet::default(),
    }
}

fn collection_out(collection: &pb::Collection) -> CollectionOut {
    CollectionOut {
        id: collection.id.clone(),
        name: collection.name.clone(),
        ty: collection.r#type.clone(),
        options: serde_json::from_str(&collection.options_json).unwrap_or_default(),
        rules: rules_out(collection.rules.as_ref()),
        fields: collection.fields.iter().map(field_out).collect(),
    }
}

fn field_out(field: &pb::Field) -> FieldOut {
    FieldOut {
        id: field.id.clone(),
        name: field.name.clone(),
        ty: field.r#type.clone(),
        required: field.required,
        unique: field.unique,
        system: field.system,
        hidden: field.hidden,
        options: serde_json::from_str(&field.options_json)
            .unwrap_or_else(|_| Value::Object(Map::new())),
        position: field.position,
    }
}

// ============================================================================
// Backup
// ============================================================================

/// What a backup file says it holds, read from its `manifest.json` alone.
#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct BackupPreview {
    pub created_at: String,
    pub records: u64,
    pub files: u64,
    pub collections: Vec<BackupCollection>,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct BackupCollection {
    pub name: String,
    #[serde(rename = "type")]
    pub ty: String,
    pub records: u64,
}

/// Read the manifest of a local archive, so the form can show what it will import
/// before a single byte goes to the server.
#[tauri::command]
pub async fn preview_backup(path: String) -> Result<BackupPreview, String> {
    tauri::async_runtime::spawn_blocking(move || read_manifest(&path))
        .await
        .map_err(|e| e.to_string())?
}

fn read_manifest(path: &str) -> Result<BackupPreview, String> {
    use std::io::Read;

    let file = std::fs::File::open(path).map_err(|e| format!("Cannot open the file: {e}"))?;
    let mut zip =
        zip::ZipArchive::new(file).map_err(|_| "That file is not a backup archive.".to_string())?;
    let mut entry = zip
        .by_name("manifest.json")
        .map_err(|_| "The archive has no manifest.json.".to_string())?;
    let mut text = String::new();
    entry
        .read_to_string(&mut text)
        .map_err(|e| format!("Cannot read manifest.json: {e}"))?;
    let manifest: Value =
        serde_json::from_str(&text).map_err(|e| format!("manifest.json is not valid JSON: {e}"))?;
    if manifest.get("format").and_then(Value::as_str) != Some("lazypock-archive") {
        return Err("That file is not a lazypock backup.".to_string());
    }

    let collections: Vec<BackupCollection> = manifest
        .get("collections")
        .and_then(Value::as_array)
        .map(|items| {
            items
                .iter()
                .map(|item| BackupCollection {
                    name: item
                        .get("name")
                        .and_then(Value::as_str)
                        .unwrap_or_default()
                        .to_string(),
                    ty: item
                        .get("type")
                        .and_then(Value::as_str)
                        .unwrap_or("base")
                        .to_string(),
                    records: item.get("records").and_then(Value::as_u64).unwrap_or(0),
                })
                .collect()
        })
        .unwrap_or_default();

    Ok(BackupPreview {
        created_at: manifest
            .get("createdAt")
            .and_then(Value::as_str)
            .unwrap_or_default()
            .to_string(),
        records: collections.iter().map(|c| c.records).sum(),
        files: manifest.get("files").and_then(Value::as_u64).unwrap_or(0),
        collections,
    })
}

/// Download the server's archive to `path`, a chunk at a time.
#[tauri::command]
pub async fn export_backup(
    client: State<'_, Client>,
    url: String,
    path: String,
) -> Result<u64, String> {
    use tokio::io::AsyncWriteExt;

    let url = normalize_url(&url)?;
    let (mut grpc, token) = authed(&client, &url).await?;
    let mut request = Request::new(pb::ExportBackupRequest {});
    attach(&mut request, &token)?;
    let mut stream = grpc
        .export_backup(request)
        .await
        .map_err(|e| auth_error(&client, &url, e))?
        .into_inner();

    let mut file = tokio::fs::File::create(&path)
        .await
        .map_err(|e| format!("Cannot write {path}: {e}"))?;
    let mut written = 0u64;
    while let Some(chunk) = stream.message().await.map_err(grpc_error)? {
        written += chunk.data.len() as u64;
        file.write_all(&chunk.data)
            .await
            .map_err(|e| format!("Cannot write {path}: {e}"))?;
    }
    file.flush()
        .await
        .map_err(|e| format!("Cannot write {path}: {e}"))?;
    Ok(written)
}

/// What a restore did.
#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ImportResult {
    pub collections_created: u64,
    pub collections_updated: u64,
    pub records_created: u64,
    pub records_updated: u64,
    pub files: u64,
    pub notes: Vec<String>,
}

/// Upload a local archive and apply it.
#[tauri::command]
pub async fn import_backup(
    client: State<'_, Client>,
    url: String,
    path: String,
    delete_missing: bool,
) -> Result<ImportResult, String> {
    use tokio::io::AsyncReadExt;

    let url = normalize_url(&url)?;
    let (mut grpc, token) = authed(&client, &url).await?;

    let size = std::fs::metadata(&path)
        .map_err(|e| format!("Cannot read {path}: {e}"))?
        .len();
    if size == 0 {
        return Err("That file is empty.".to_string());
    }

    let (tx, rx) = tokio::sync::mpsc::channel::<pb::ImportChunk>(8);
    let upload = path.clone();
    tauri::async_runtime::spawn(async move {
        let mut file = match tokio::fs::File::open(&upload).await {
            Ok(f) => f,
            Err(_) => return,
        };
        let mut buf = vec![0u8; 256 * 1024];
        let mut first = true;
        loop {
            let n = match file.read(&mut buf).await {
                Ok(0) => break,
                Ok(n) => n,
                Err(_) => break,
            };
            let chunk = pb::ImportChunk {
                data: buf[..n].to_vec(),
                delete_missing: first && delete_missing,
            };
            first = false;
            if tx.send(chunk).await.is_err() {
                break;
            }
        }
    });

    let mut request = Request::new(tokio_stream::wrappers::ReceiverStream::new(rx));
    attach(&mut request, &token)?;
    let reply = grpc
        .import_backup(request)
        .await
        .map_err(|e| auth_error(&client, &url, e))?
        .into_inner();
    Ok(ImportResult {
        collections_created: reply.collections_created,
        collections_updated: reply.collections_updated,
        records_created: reply.records_created,
        records_updated: reply.records_updated,
        files: reply.files,
        notes: reply.notes,
    })
}

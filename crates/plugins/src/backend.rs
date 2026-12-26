//! Production host backend: encrypted plugin secrets and scoped DB storage plus
//! allowlisted, DNS-pinned outbound HTTP.
//!
//! Invoke the runtime from a blocking worker (`tokio::task::spawn_blocking`) so
//! the captured runtime handle can drive the async database/HTTP calls.

use std::sync::Arc;
use std::time::Duration;

use lazypock_core::{Error, Result};
use lazypock_db::{Db, Ident, RequestContext, collections, plugins as store, records};
use reqwest::redirect::Policy;

use crate::runtime::{HostHttpRequest, HostHttpResponse, PluginHostBackend};
use crate::secrets::SecretCipher;

pub struct DbPluginBackend {
    db: Db,
    handle: tokio::runtime::Handle,
    cipher: Option<Arc<SecretCipher>>,
    max_response_bytes: usize,
    timeout: Duration,
}

impl DbPluginBackend {
    pub fn new(
        db: Db,
        handle: tokio::runtime::Handle,
        cipher: Option<Arc<SecretCipher>>,
        max_response_bytes: usize,
        timeout: Duration,
    ) -> Self {
        Self {
            db,
            handle,
            cipher,
            max_response_bytes,
            timeout,
        }
    }

    fn block<T>(&self, future: impl std::future::Future<Output = Result<T>>) -> Result<T> {
        self.handle.block_on(future)
    }
}

impl PluginHostBackend for DbPluginBackend {
    fn http_request(&self, plugin_id: &str, request: HostHttpRequest) -> Result<HostHttpResponse> {
        // `plugin_id` is carried by the runtime's scoped HostState; backend does
        // not re-check permissions or policy.
        let _ = plugin_id;
        let url = reqwest::Url::parse(&request.url)
            .map_err(|e| Error::Validation(format!("invalid plugin URL: {e}")))?;
        let host = url
            .host_str()
            .ok_or_else(|| Error::Validation("plugin URL has no host".into()))?
            .to_string();
        let client = reqwest::Client::builder()
            .https_only(true)
            .redirect(Policy::none())
            .connect_timeout(self.timeout)
            .timeout(self.timeout)
            .resolve_to_addrs(&host, &request.resolved_addrs)
            .build()
            .map_err(|e| Error::Internal(format!("plugin HTTP client: {e}")))?;

        self.block(async {
            let method = reqwest::Method::from_bytes(request.method.as_bytes())
                .map_err(|_| Error::Validation("invalid plugin HTTP method".into()))?;
            let mut builder = client.request(method, url);
            for (k, v) in request.headers {
                builder = builder.header(&k, &v);
            }
            if !request.body.is_empty() {
                builder = builder.body(request.body);
            }
            let mut response = builder
                .send()
                .await
                .map_err(|e| Error::Validation(format!("plugin HTTP request failed: {e}")))?;
            let status = response.status().as_u16();
            let mut headers = Vec::new();
            for (name, value) in response.headers() {
                let value = value
                    .to_str()
                    .map_err(|_| Error::Validation("invalid plugin response header".into()))?;
                headers.push((name.as_str().to_owned(), value.to_owned()));
                if headers.len() > 128 {
                    return Err(Error::Validation(
                        "plugin response headers exceed sandbox limit".into(),
                    ));
                }
            }
            let mut body = Vec::new();
            while let Some(chunk) = response
                .chunk()
                .await
                .map_err(|e| Error::Validation(format!("plugin HTTP body: {e}")))?
            {
                if body.len() + chunk.len() > self.max_response_bytes {
                    return Err(Error::Validation(
                        "plugin response body exceeds sandbox limit".into(),
                    ));
                }
                body.extend_from_slice(&chunk);
            }
            Ok(HostHttpResponse {
                status,
                headers,
                body,
            })
        })
    }

    fn kv_get(&self, plugin_id: &str, key: &str) -> Result<Option<Vec<u8>>> {
        let plugin_id = plugin_id.to_owned();
        let key = key.to_owned();
        self.block(store::kv_get(&self.db, &plugin_id, &key))
    }

    fn kv_set(&self, plugin_id: &str, key: &str, value: Vec<u8>) -> Result<()> {
        let plugin_id = plugin_id.to_owned();
        let key = key.to_owned();
        self.block(store::kv_set(&self.db, &plugin_id, &key, &value))
    }

    fn kv_delete(&self, plugin_id: &str, key: &str) -> Result<()> {
        let plugin_id = plugin_id.to_owned();
        let key = key.to_owned();
        self.block(store::kv_delete(&self.db, &plugin_id, &key))
    }

    fn record_create(&self, plugin_id: &str, collection: &str, data: Vec<u8>) -> Result<Vec<u8>> {
        let plugin_id = plugin_id.to_owned();
        let collection = collection.to_owned();
        self.block(async move {
            let name = Ident::new(&collection)?;
            let c = collections::get(&self.db, &name).await?;
            if c.plugin_id.as_deref() != Some(plugin_id.as_str()) {
                return Err(Error::Forbidden(format!(
                    "plugin {plugin_id} does not own collection {collection}"
                )));
            }
            let body: serde_json::Value = serde_json::from_slice(&data)
                .map_err(|e| Error::Validation(format!("record data must be JSON: {e}")))?;
            let record =
                records::create_as(&self.db, &c, &RequestContext::owner(), &body, &[]).await?;
            serde_json::to_vec(&record)
                .map_err(|e| Error::Internal(format!("encode plugin record: {e}")))
        })
    }

    fn setting_get(&self, plugin_id: &str, key: &str) -> Result<Option<String>> {
        let plugin_id = plugin_id.to_owned();
        let key = key.to_owned();
        self.block(store::setting_get(&self.db, &plugin_id, &key))
    }

    fn secret_get(&self, plugin_id: &str, key: &str) -> Result<Option<String>> {
        let plugin_id = plugin_id.to_owned();
        let key = key.to_owned();
        let encrypted = self.block(store::secret_get_encrypted(&self.db, &plugin_id, &key))?;
        let Some(blob) = encrypted else {
            return Ok(None);
        };
        let cipher = self
            .cipher
            .as_ref()
            .ok_or_else(|| Error::Config("plugin secret key is not configured".into()))?;
        let plaintext = cipher.decrypt(&plugin_id, &blob)?;
        Ok(Some(plaintext))
    }

    fn log(&self, plugin_id: &str, level: &str, message: &str) {
        tracing::info!(plugin = plugin_id, level, message, "plugin log");
    }
}

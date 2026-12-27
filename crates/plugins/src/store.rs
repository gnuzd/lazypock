use std::sync::Arc;
use std::time::{SystemTime, UNIX_EPOCH};

use lazypock_core::Error;
use wasmtime::StoreLimits;

use crate::manifest::Permissions;
use crate::policy::HttpPolicy;
use crate::runtime::{HostHttpRequest, HostHttpResponse, PluginHostBackend};

pub struct HostState {
    pub(crate) plugin_id: String,
    pub(crate) permissions: Permissions,
    pub(crate) policy: HttpPolicy,
    pub(crate) backend: Arc<dyn PluginHostBackend>,
    pub(crate) limits: StoreLimits,
    pub(crate) max_http_response_bytes: usize,
}

const MAX_RECORD_BYTES: usize = 1024 * 1024;

fn denied(capability: &str) -> Error {
    Error::Forbidden(format!("plugin is not granted the {capability} capability"))
}

fn check_record_size(bytes: Vec<u8>) -> Result<Vec<u8>, String> {
    if bytes.len() > MAX_RECORD_BYTES {
        return Err("record response exceeds sandbox limit".into());
    }
    Ok(bytes)
}

impl HostState {
    pub(crate) fn check_kv(&self) -> Result<(), String> {
        if self.permissions.kv {
            Ok(())
        } else {
            Err(denied("kv").to_string())
        }
    }

    pub(crate) fn check_settings(&self) -> Result<(), String> {
        if self.permissions.settings {
            Ok(())
        } else {
            Err(denied("settings").to_string())
        }
    }

    pub(crate) fn check_secrets(&self) -> Result<(), String> {
        if self.permissions.secrets {
            Ok(())
        } else {
            Err(denied("secrets").to_string())
        }
    }

    pub(crate) fn http_request(
        &mut self,
        method: String,
        url: String,
        headers: Vec<(String, String)>,
        body: Vec<u8>,
    ) -> Result<HostHttpResponse, String> {
        if headers.len() > 64
            || headers
                .iter()
                .map(|(k, v)| k.len() + v.len() + 4)
                .sum::<usize>()
                > 32 * 1024
        {
            return Err("request headers exceed sandbox limit".into());
        }
        if body.len() > 1024 * 1024 {
            return Err("request body exceeds sandbox limit".into());
        }
        let url = self
            .policy
            .authorize(&method, &url)
            .map_err(|e| e.to_string())?;
        let addrs = self
            .policy
            .resolve_public_sync(&url)
            .map_err(|e| e.to_string())?;
        let request = HostHttpRequest {
            method: method.to_ascii_uppercase(),
            url: url.to_string(),
            headers,
            body,
            resolved_addrs: addrs,
        };
        let response = self
            .backend
            .http_request(&self.plugin_id, request)
            .map_err(|e| e.to_string())?;
        self.validate_response_limits(&response)?;
        Ok(response)
    }

    pub(crate) fn validate_response_limits(
        &self,
        response: &HostHttpResponse,
    ) -> Result<(), String> {
        if response.status < 100 || response.status > 599 {
            return Err("invalid response status from host backend".into());
        }
        let total_header_bytes: usize = response
            .headers
            .iter()
            .map(|(k, v)| k.len() + v.len() + 4)
            .sum();
        if response.headers.len() > 128 || total_header_bytes > 64 * 1024 {
            return Err("response headers exceed sandbox limit".into());
        }
        if response.body.len() > self.max_http_response_bytes {
            return Err("response body exceeds sandbox limit".into());
        }
        Ok(())
    }

    pub(crate) fn record_create(
        &mut self,
        collection: String,
        data: Vec<u8>,
    ) -> Result<Vec<u8>, String> {
        if data.len() > MAX_RECORD_BYTES {
            return Err("record data exceeds sandbox limit".into());
        }
        let record = self
            .backend
            .record_create(&self.plugin_id, &collection, data)
            .map_err(|e| e.to_string())?;
        check_record_size(record)
    }

    pub(crate) fn record_get(
        &mut self,
        collection: String,
        id: String,
    ) -> Result<Option<Vec<u8>>, String> {
        let record = self
            .backend
            .record_get(&self.plugin_id, &collection, &id)
            .map_err(|e| e.to_string())?;
        record.map(check_record_size).transpose()
    }

    pub(crate) fn record_list(
        &mut self,
        collection: String,
        filter: String,
        page: u32,
        per_page: u32,
    ) -> Result<Vec<u8>, String> {
        if filter.len() > 4096 {
            return Err("record filter exceeds sandbox limit".into());
        }
        let records = self
            .backend
            .record_list(&self.plugin_id, &collection, &filter, page, per_page)
            .map_err(|e| e.to_string())?;
        check_record_size(records)
    }

    pub(crate) fn record_update(
        &mut self,
        collection: String,
        id: String,
        data: Vec<u8>,
    ) -> Result<Option<Vec<u8>>, String> {
        if data.len() > MAX_RECORD_BYTES {
            return Err("record data exceeds sandbox limit".into());
        }
        let record = self
            .backend
            .record_update(&self.plugin_id, &collection, &id, data)
            .map_err(|e| e.to_string())?;
        record.map(check_record_size).transpose()
    }

    pub(crate) fn record_delete(&mut self, collection: String, id: String) -> Result<bool, String> {
        self.backend
            .record_delete(&self.plugin_id, &collection, &id)
            .map_err(|e| e.to_string())
    }

    pub(crate) fn now_unix_ms(&self) -> u64 {
        SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .map(|d| d.as_millis() as u64)
            .unwrap_or(0)
    }

    pub(crate) fn random_bytes(&self, len: usize) -> Result<Vec<u8>, String> {
        if len > 1024 * 1024 {
            return Err("random request exceeds sandbox limit".into());
        }
        let mut bytes = vec![0u8; len];
        getrandom::fill(&mut bytes).map_err(|e| format!("random unavailable: {e}"))?;
        Ok(bytes)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::manifest::{NetworkRule, Permissions};
    use crate::policy::HttpPolicy;
    use std::sync::Mutex;
    use wasmtime::StoreLimitsBuilder;

    #[derive(Default)]
    struct MockBackend {
        calls: Mutex<Vec<String>>,
        response_body: Vec<u8>,
        headers: Vec<(String, String)>,
    }

    impl PluginHostBackend for MockBackend {
        fn http_request(
            &self,
            _plugin_id: &str,
            _request: HostHttpRequest,
        ) -> lazypock_core::Result<HostHttpResponse> {
            self.calls.lock().unwrap().push("http".into());
            Ok(HostHttpResponse {
                status: 200,
                headers: self.headers.clone(),
                body: self.response_body.clone(),
            })
        }
        fn kv_get(&self, _: &str, _: &str) -> lazypock_core::Result<Option<Vec<u8>>> {
            self.calls.lock().unwrap().push("kv".into());
            Ok(None)
        }
        fn kv_set(&self, _: &str, _: &str, _: Vec<u8>) -> lazypock_core::Result<()> {
            self.calls.lock().unwrap().push("kv".into());
            Ok(())
        }
        fn kv_delete(&self, _: &str, _: &str) -> lazypock_core::Result<()> {
            self.calls.lock().unwrap().push("kv".into());
            Ok(())
        }
        fn record_create(&self, _: &str, _: &str, _: Vec<u8>) -> lazypock_core::Result<Vec<u8>> {
            self.calls.lock().unwrap().push("record".into());
            Ok(br#"{"id":"abc"}"#.to_vec())
        }
        fn record_get(&self, _: &str, _: &str, _: &str) -> lazypock_core::Result<Option<Vec<u8>>> {
            self.calls.lock().unwrap().push("record".into());
            Ok(Some(br#"{"id":"abc"}"#.to_vec()))
        }
        fn record_list(
            &self,
            _: &str,
            _: &str,
            _: &str,
            _: u32,
            _: u32,
        ) -> lazypock_core::Result<Vec<u8>> {
            self.calls.lock().unwrap().push("record".into());
            Ok(br#"{"items":[]}"#.to_vec())
        }
        fn record_update(
            &self,
            _: &str,
            _: &str,
            _: &str,
            _: Vec<u8>,
        ) -> lazypock_core::Result<Option<Vec<u8>>> {
            self.calls.lock().unwrap().push("record".into());
            Ok(Some(br#"{"id":"abc"}"#.to_vec()))
        }
        fn record_delete(&self, _: &str, _: &str, _: &str) -> lazypock_core::Result<bool> {
            self.calls.lock().unwrap().push("record".into());
            Ok(true)
        }
        fn setting_get(&self, _: &str, _: &str) -> lazypock_core::Result<Option<String>> {
            self.calls.lock().unwrap().push("setting".into());
            Ok(None)
        }
        fn secret_get(&self, _: &str, _: &str) -> lazypock_core::Result<Option<String>> {
            self.calls.lock().unwrap().push("secret".into());
            Ok(None)
        }
        fn log(&self, _: &str, _: &str, _: &str) {}
    }

    fn state(backend: Arc<dyn PluginHostBackend>, permissions: Permissions) -> HostState {
        HostState {
            plugin_id: "demo".into(),
            permissions,
            policy: HttpPolicy::new(vec![NetworkRule {
                host: "api.example.com".into(),
                port: 443,
                methods: vec!["GET".into()],
                path_prefix: "/".into(),
            }]),
            backend,
            limits: StoreLimitsBuilder::new().build(),
            max_http_response_bytes: 16,
        }
    }

    #[test]
    fn denies_unlisted_capabilities_and_invalid_http() {
        let backend: Arc<dyn PluginHostBackend> = Arc::new(MockBackend::default());
        let mut s = state(backend, Permissions::default());
        assert!(s.check_kv().is_err());
        assert!(s.check_settings().is_err());
        assert!(s.check_secrets().is_err());
        let denied = s
            .policy
            .authorize("POST", "https://api.example.com/")
            .unwrap_err()
            .to_string();
        assert!(denied.contains("network permission denied"), "{denied}");
        assert!(
            s.http_request(
                "GET".into(),
                "http://api.example.com/".into(),
                vec![],
                vec![]
            )
            .is_err()
        );
    }

    #[test]
    fn forwards_record_operations_and_enforces_limits() {
        let backend = Arc::new(MockBackend::default());
        let mut s = state(backend.clone(), Permissions::default());
        let record = s
            .record_create("waitlist".into(), br#"{"email":"a@b.co"}"#.to_vec())
            .unwrap();
        assert_eq!(record, br#"{"id":"abc"}"#);
        assert!(
            s.record_get("waitlist".into(), "abc".into())
                .unwrap()
                .is_some()
        );
        assert!(
            !s.record_list("waitlist".into(), "".into(), 1, 10)
                .unwrap()
                .is_empty()
        );
        assert!(
            s.record_update("waitlist".into(), "abc".into(), b"{}".to_vec())
                .unwrap()
                .is_some()
        );
        assert!(s.record_delete("waitlist".into(), "abc".into()).unwrap());
        assert_eq!(*backend.calls.lock().unwrap(), vec!["record"; 5]);
        assert!(
            s.record_create("waitlist".into(), vec![0; 1024 * 1024 + 1])
                .is_err()
        );
        assert!(
            s.record_update("waitlist".into(), "abc".into(), vec![0; 1024 * 1024 + 1])
                .is_err()
        );
        assert!(
            s.record_list("waitlist".into(), "x".repeat(4097), 1, 10)
                .is_err()
        );
    }

    #[test]
    fn enforces_response_limits_and_never_calls_backend_for_denied_url() {
        let backend = Arc::new(MockBackend {
            response_body: vec![b'x'; 17],
            ..Default::default()
        });
        let allowed = Permissions {
            kv: true,
            settings: false,
            secrets: false,
            network: vec![crate::manifest::NetworkInput::Host(
                "api.example.com".into(),
            )],
        };
        let s = state(backend.clone(), allowed);
        let response = HostHttpResponse {
            status: 200,
            headers: vec![],
            body: vec![b'x'; 17],
        };
        let err = s.validate_response_limits(&response).unwrap_err();
        assert!(err.contains("response body exceeds sandbox limit"), "{err}");
        let bad_headers = HostHttpResponse {
            status: 200,
            headers: (0..129).map(|i| (format!("h{i}"), "v".into())).collect(),
            body: vec![],
        };
        assert!(s.validate_response_limits(&bad_headers).is_err());
        assert!(
            s.policy
                .authorize("GET", "https://evil.example.com/")
                .is_err()
        );
    }
}

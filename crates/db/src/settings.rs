//! `_settings`: application configuration as JSON rows, keyed by domain.
//!
//! Reads go through the connecting (owner) role: a setting is server
//! configuration, not user data, and migration `0019` revokes the table from the
//! restricted roles anyway.

use crate::params::typed;
use crate::pool::Db;
use lazypock_core::Result;
use serde_json::{Value, json};

/// The `files` row: `{"rules": …, "write": …}`.
pub const FILES: &str = "files";

/// The `cors_origins` row: a JSON array of browser origins, `["*"]` for any.
pub const CORS: &str = "cors_origins";

/// The `realtime` row: `{"enabled": bool}`, absent means enabled.
pub const REALTIME: &str = "realtime";

/// The `storage` row: where file bytes live, local disk or an S3 bucket.
pub const STORAGE: &str = "storage";

/// The `mail` row: outgoing auth mail. The studio writes it; the API reads it
/// when a verification or reset token has to be sent.
pub const MAIL: &str = "mail";

/// The `oauth2` row: an app id and secret per provider. Empty client id = off.
pub const OAUTH2: &str = "oauth2";

/// The providers the server knows how to talk to.
pub const OAUTH2_PROVIDERS: &[&str] = &["google", "github"];

/// The `hooks` row: the record-event source the server runs. Unlike the settings
/// above, this one is inert unless it says otherwise: it is code, and a deployment
/// nobody pointed at the editor must not start running it.
pub const HOOKS: &str = "hooks";

pub async fn get(db: &Db, key: &str) -> Result<Option<Value>> {
    let client = db.conn().await?;
    let row = client
        .query_typed(
            "select \"value\" from \"_settings\" where \"key\" = $1::text",
            &[typed!(key, TEXT)],
        )
        .await
        .map_err(crate::error::pg_error)?;
    Ok(row.first().map(|r| r.get(0)))
}

pub async fn put(db: &Db, key: &str, value: &Value) -> Result<()> {
    let client = db.conn().await?;
    client
        .query_typed(
            "insert into \"_settings\" (\"key\", \"value\") values ($1::text, $2::jsonb) \
             on conflict (\"key\") do update set \"value\" = excluded.\"value\", \"updated\" = now()",
            &[typed!(key, TEXT), typed!(value, JSONB)],
        )
        .await
        .map_err(crate::error::pg_error)?;
    Ok(())
}

/// Who may see and who may change library files.
///
/// `None` = nobody but the server, `Some("")` = everyone, anything else is a
/// filter, exactly like a collection rule. An attached file has no rule of its
/// own: it is as visible as the record that names it.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct FileRules {
    pub read: Option<String>,
    pub write: Option<String>,
}

impl FileRules {
    pub fn from_value(v: &Value) -> Self {
        let text = |key: &str| v.get(key).and_then(Value::as_str).map(str::to_string);
        FileRules {
            read: text("rules"),
            write: text("write"),
        }
    }

    pub fn to_value(&self) -> Value {
        json!({ "rules": self.read, "write": self.write })
    }
}

pub async fn file_rules(db: &Db) -> Result<FileRules> {
    Ok(get(db, FILES)
        .await?
        .as_ref()
        .map(FileRules::from_value)
        .unwrap_or_default())
}

pub async fn set_file_rules(db: &Db, rules: &FileRules) -> Result<()> {
    put(db, FILES, &rules.to_value()).await
}

/// Whether `/api/realtime` accepts subscribers and change events are delivered.
pub async fn realtime_enabled(db: &Db) -> Result<bool> {
    Ok(enabled_in(get(db, REALTIME).await?.as_ref()))
}

fn enabled_in(value: Option<&Value>) -> bool {
    value
        .and_then(|v| v.get("enabled"))
        .and_then(Value::as_bool)
        .unwrap_or(true)
}

pub async fn set_realtime_enabled(db: &Db, enabled: bool) -> Result<()> {
    put(db, REALTIME, &json!({ "enabled": enabled })).await
}

/// Where outgoing auth mail goes. Off by default: with SMTP disabled the token
/// is logged at `warn`, which is a development setup and nobody else's mail.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct MailSettings {
    pub sender_name: String,
    pub sender_address: String,
    pub smtp_enabled: bool,
    pub host: String,
    pub port: u16,
    pub username: String,
    /// Empty when unset. Stored, never sent back to a client.
    pub password: String,
}

impl Default for MailSettings {
    fn default() -> Self {
        MailSettings {
            sender_name: String::new(),
            sender_address: String::new(),
            smtp_enabled: false,
            host: String::new(),
            port: 587,
            username: String::new(),
            password: String::new(),
        }
    }
}

impl MailSettings {
    pub fn from_value(v: &Value) -> Self {
        let text = |key: &str| {
            v.get(key)
                .and_then(Value::as_str)
                .unwrap_or_default()
                .to_string()
        };
        MailSettings {
            sender_name: text("senderName"),
            sender_address: text("senderAddress"),
            smtp_enabled: v
                .get("smtpEnabled")
                .and_then(Value::as_bool)
                .unwrap_or(false),
            host: text("host"),
            port: v
                .get("port")
                .and_then(Value::as_u64)
                .and_then(|p| u16::try_from(p).ok())
                .unwrap_or(587),
            username: text("username"),
            password: text("password"),
        }
    }

    pub fn to_value(&self) -> Value {
        json!({
            "senderName": self.sender_name,
            "senderAddress": self.sender_address,
            "smtpEnabled": self.smtp_enabled,
            "host": self.host,
            "port": self.port,
            "username": self.username,
            "password": self.password,
        })
    }
}

pub async fn mail(db: &Db) -> Result<MailSettings> {
    Ok(get(db, MAIL)
        .await?
        .as_ref()
        .map(MailSettings::from_value)
        .unwrap_or_default())
}

pub async fn set_mail(db: &Db, settings: &MailSettings) -> Result<()> {
    put(db, MAIL, &settings.to_value()).await
}

/// Sign-in through a provider. Google and GitHub have their endpoints in the API
/// crate; anything else names the OpenID issuer to discover them from.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Oauth2Settings {
    /// Keyed by provider name (`google`, `github`).
    pub providers: std::collections::BTreeMap<String, ProviderSettings>,
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct ProviderSettings {
    pub client_id: String,
    /// Stored, never sent back to a client.
    pub client_secret: String,
    /// The OpenID issuer to read endpoints from, e.g. `https://appleid.apple.com`.
    /// Empty for the two providers whose endpoints are built in.
    pub issuer: String,
    /// Space separated; empty takes the provider's default.
    pub scope: String,
}

impl Oauth2Settings {
    pub fn from_value(v: &Value) -> Self {
        let providers = v
            .as_object()
            .map(|map| {
                map.iter()
                    .map(|(name, config)| {
                        let text = |key: &str| {
                            config
                                .get(key)
                                .and_then(Value::as_str)
                                .unwrap_or_default()
                                .to_string()
                        };
                        (
                            name.clone(),
                            ProviderSettings {
                                client_id: text("clientId"),
                                client_secret: text("clientSecret"),
                                issuer: text("issuer"),
                                scope: text("scope"),
                            },
                        )
                    })
                    .collect()
            })
            .unwrap_or_default();
        Oauth2Settings { providers }
    }

    pub fn to_value(&self) -> Value {
        Value::Object(
            self.providers
                .iter()
                .map(|(name, config)| {
                    (
                        name.clone(),
                        json!({
                            "clientId": config.client_id,
                            "clientSecret": config.client_secret,
                            "issuer": config.issuer,
                            "scope": config.scope,
                        }),
                    )
                })
                .collect(),
        )
    }

    /// The configuration of a provider, if it is switched on.
    pub fn provider(&self, name: &str) -> Option<&ProviderSettings> {
        self.providers
            .get(name)
            .filter(|config| !config.client_id.trim().is_empty())
    }
}

pub async fn oauth2(db: &Db) -> Result<Oauth2Settings> {
    Ok(get(db, OAUTH2)
        .await?
        .as_ref()
        .map(Oauth2Settings::from_value)
        .unwrap_or_default())
}

pub async fn set_oauth2(db: &Db, settings: &Oauth2Settings) -> Result<()> {
    put(db, OAUTH2, &settings.to_value()).await
}

/// The deployed hooks source.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct HookSettings {
    /// What the Studio edits: one exported function per event, with types.
    pub source: String,
    /// What the server runs: `source` after the Studio compiled it. Empty runs
    /// `source` as it stands, which is how a hand-written JavaScript source is
    /// deployed over the API without a compiler in the loop.
    pub compiled: String,
    /// Off by default, and off when the row says nothing: deploying source is not
    /// turning it on.
    pub enabled: bool,
}

impl HookSettings {
    pub fn from_value(v: &Value) -> Self {
        let text = |key: &str| {
            v.get(key)
                .and_then(Value::as_str)
                .unwrap_or_default()
                .to_string()
        };
        HookSettings {
            source: text("source"),
            compiled: text("compiled"),
            enabled: v.get("enabled").and_then(Value::as_bool).unwrap_or(false),
        }
    }

    pub fn to_value(&self) -> Value {
        json!({
            "source": self.source,
            "compiled": self.compiled,
            "enabled": self.enabled,
        })
    }

    /// The JavaScript the server would run, or `None` when nothing would run.
    pub fn program(&self) -> Option<&str> {
        if !self.enabled {
            return None;
        }
        let program = if self.compiled.trim().is_empty() {
            &self.source
        } else {
            &self.compiled
        };
        (!program.trim().is_empty()).then_some(program)
    }
}

pub async fn hooks(db: &Db) -> Result<HookSettings> {
    Ok(get(db, HOOKS)
        .await?
        .as_ref()
        .map(HookSettings::from_value)
        .unwrap_or_default())
}

pub async fn set_hooks(db: &Db, settings: &HookSettings) -> Result<()> {
    put(db, HOOKS, &settings.to_value()).await
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_missing_key_is_nobody_for_both() {
        let rules = FileRules::from_value(&json!({}));
        assert_eq!(rules, FileRules::default());
        assert_eq!(rules.read, None);
    }

    #[test]
    fn realtime_is_off_only_when_written_false() {
        assert!(enabled_in(None));
        assert!(enabled_in(Some(&json!({}))));
        assert!(!enabled_in(Some(&json!({ "enabled": false }))));
        assert!(enabled_in(Some(&json!({ "enabled": true }))));
    }

    #[test]
    fn an_empty_string_stays_everyone() {
        let rules =
            FileRules::from_value(&json!({ "rules": "", "write": "@request.auth.id != ''" }));
        assert_eq!(rules.read.as_deref(), Some(""));
        assert_eq!(rules.write.as_deref(), Some("@request.auth.id != ''"));
        assert_eq!(FileRules::from_value(&rules.to_value()), rules);
    }

    #[test]
    fn hooks_round_trip_and_run_nothing_unless_enabled() {
        assert_eq!(
            HookSettings::from_value(&json!({})),
            HookSettings::default()
        );
        // Source alone is not a deployment.
        let stored = HookSettings::from_value(&json!({ "source": "exports.onRecordCreate = 1" }));
        assert!(!stored.enabled);
        assert_eq!(stored.program(), None);

        let deployed = HookSettings {
            source: "exports.onRecordCreate = 1".into(),
            compiled: String::new(),
            enabled: true,
        };
        assert_eq!(HookSettings::from_value(&deployed.to_value()), deployed);
        assert_eq!(deployed.program(), Some("exports.onRecordCreate = 1"));
    }

    #[test]
    fn a_compiled_hook_wins_over_the_source_it_came_from() {
        let deployed = HookSettings {
            source: "exports.onRecordCreate = (e: Event) => e.record".into(),
            compiled: "exports.onRecordCreate = (e) => e.record".into(),
            enabled: true,
        };
        assert_eq!(
            deployed.program(),
            Some("exports.onRecordCreate = (e) => e.record")
        );
        // An enabled deployment with nothing in it is still nothing to run.
        let empty = HookSettings {
            source: "  ".into(),
            compiled: String::new(),
            enabled: true,
        };
        assert_eq!(empty.program(), None);
    }

    #[test]
    fn a_provider_without_a_client_id_is_off() {
        let settings = Oauth2Settings::from_value(&json!({
            "google": { "clientId": "abc", "clientSecret": "shh" },
            "github": { "clientId": "", "clientSecret": "" },
        }));
        assert_eq!(Oauth2Settings::from_value(&settings.to_value()), settings);
        assert!(settings.provider("google").is_some());
        assert!(settings.provider("github").is_none());
        assert!(settings.provider("gitlab").is_none());
    }

    #[test]
    fn mail_round_trips_and_defaults_to_off() {
        assert!(!MailSettings::from_value(&json!({})).smtp_enabled);
        assert_eq!(MailSettings::from_value(&json!({})).port, 587);

        let settings = MailSettings {
            sender_name: "John Doe".into(),
            sender_address: "noreply@example.com".into(),
            smtp_enabled: true,
            host: "smtp.example.com".into(),
            port: 465,
            username: "john".into(),
            password: "secret".into(),
        };
        assert_eq!(MailSettings::from_value(&settings.to_value()), settings);
    }
}

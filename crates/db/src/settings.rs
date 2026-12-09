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

/// The `realtime` row: `{"enabled": bool}`, absent means enabled.
pub const REALTIME: &str = "realtime";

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
}

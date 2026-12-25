//! Record event hooks: the deployed source, and the calls that run it.
//!
//! The source is one file held in a swap cell, like the CORS allowlist and for the
//! same reason: a deploy applies to the next write, not the next restart. Every
//! record write the API serves goes past [`Hooks::before_create`] and friends.
//!
//! A hook is compiled and run per write (`lazypock_hooks`), and a hook that throws
//! refuses the write it was called for. That is the whole contract: the hook sees
//! the record it is about to change, may hand back a different one, and may say no.

use std::sync::Arc;

use arc_swap::ArcSwap;
use lazypock_core::{Error, Result};
use lazypock_db::{Collection, Db, RequestContext, settings};
use lazypock_hooks::{Event, Run};
use serde_json::{Value, json};

/// The deployed hooks, as the running server sees them.
#[derive(Clone, Debug, Default)]
pub struct Hooks {
    deployed: Arc<ArcSwap<settings::HookSettings>>,
}

impl Hooks {
    /// Load the deployed source. An absent row leaves nothing to run.
    pub async fn load(&self, db: &Db) -> Result<()> {
        self.store(settings::hooks(db).await?)?;
        Ok(())
    }

    /// Replace the deployed source, returning it as it was stored.
    pub fn store(&self, deployed: settings::HookSettings) -> Result<settings::HookSettings> {
        if deployed.enabled && deployed.program().is_none() {
            return Err(Error::Validation(
                "hooks cannot be enabled with no source to run".into(),
            ));
        }
        tracing::info!(
            enabled = deployed.enabled,
            source_bytes = deployed.source.len(),
            compiled_bytes = deployed.compiled.len(),
            "loaded the event hooks"
        );
        self.deployed.store(Arc::new(deployed.clone()));
        Ok(deployed)
    }

    pub fn deployed(&self) -> Arc<settings::HookSettings> {
        self.deployed.load_full()
    }

    /// Run `onRecordCreate` against the record a create is about to write. A hook
    /// that returns an object replaces it; one that throws refuses the write.
    pub async fn before_create(
        &self,
        collection: &Collection,
        ctx: &RequestContext,
        record: &mut Value,
    ) -> Result<()> {
        if let Some(rewritten) = self
            .fire(Event::Create, collection, ctx, record.clone())
            .await?
        {
            *record = rewritten;
        }
        Ok(())
    }

    /// Run `onRecordUpdate` against the columns an update is about to change. Only
    /// what the hook returns is written, same as the body the request carried.
    pub async fn before_update(
        &self,
        collection: &Collection,
        ctx: &RequestContext,
        record: &mut Value,
    ) -> Result<()> {
        if let Some(rewritten) = self
            .fire(Event::Update, collection, ctx, record.clone())
            .await?
        {
            *record = rewritten;
        }
        Ok(())
    }

    /// Run `onRecordDelete` for a record that is about to go. There is nothing to
    /// hand back — the hook reads the id and either lets the delete happen or throws.
    pub async fn before_delete(
        &self,
        collection: &Collection,
        ctx: &RequestContext,
        id: &str,
    ) -> Result<()> {
        self.fire(Event::Delete, collection, ctx, json!({ "id": id }))
            .await?;
        Ok(())
    }

    /// The program this server would run, if any.
    fn program(&self) -> Option<String> {
        self.deployed().program().map(str::to_string)
    }

    /// One hook, one fresh sandbox. `Some(record)` is the record to write instead.
    async fn fire(
        &self,
        event: Event,
        collection: &Collection,
        ctx: &RequestContext,
        record: Value,
    ) -> Result<Option<Value>> {
        let Some(program) = self.program() else {
            return Ok(None);
        };
        let payload = event.payload(collection.name.as_str(), record, auth(ctx));
        let function = event.function();
        // The engine is a whole interpreter compiling a file; it does not belong on
        // the reactor thread, and the caller's write waits for it on purpose.
        let run =
            tokio::task::spawn_blocking(move || lazypock_hooks::run(&program, event, &payload))
                .await
                .map_err(|e| Error::Internal(format!("hook task failed: {e}")))??;
        log(function, &run);
        match run.output {
            None => Ok(None),
            Some(out) if out.is_object() => Ok(Some(out)),
            Some(other) => Err(Error::Validation(format!(
                "{function} must return a record or nothing, got {other}"
            ))),
        }
    }
}

/// A program run once against a record, writing nothing: the Studio's test panel.
///
/// The same engine builds the same payload a real write would, so what the panel
/// shows is what the hook would see — minus the write.
pub async fn test(program: &str, event: &str, collection: &str, record: Value) -> Result<Run> {
    let event = Event::parse(event)
        .ok_or_else(|| Error::Validation(format!("{event:?} is not a record event")))?;
    // A dry run has no caller; the hook still gets the shape it is written against.
    let payload = event.payload(collection, record, auth(&RequestContext::anonymous()));
    let program = program.to_string();
    tokio::task::spawn_blocking(move || lazypock_hooks::run(&program, event, &payload))
        .await
        .map_err(|e| Error::Internal(format!("hook task failed: {e}")))?
}

/// The identity the hook sees. `claims` is the signed-in record's columns, which is
/// what the rules read as `@request.auth.<name>`.
pub(crate) fn auth(ctx: &RequestContext) -> Value {
    json!({
        "id": &ctx.auth_id,
        "email": &ctx.auth_email,
        "collectionId": &ctx.auth_collection_id,
        "collectionName": &ctx.auth_collection_name,
        "claims": serde_json::from_str::<Value>(&ctx.auth_claims).unwrap_or_else(|_| json!({})),
    })
}

/// A hook's `console.log` has nowhere else to go: it lands in the server log, next
/// to the request it belongs to.
fn log(function: &str, run: &Run) {
    for line in &run.logs {
        tracing::info!(hook = function, "{line}");
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use lazypock_db::CollectionType;

    fn collection() -> Collection {
        Collection::new("posts", CollectionType::Base).unwrap()
    }

    fn deployed(source: &str, enabled: bool) -> settings::HookSettings {
        settings::HookSettings {
            source: source.into(),
            compiled: String::new(),
            enabled,
        }
    }

    fn hooks(source: &str, enabled: bool) -> Hooks {
        let hooks = Hooks::default();
        hooks.store(deployed(source, enabled)).unwrap();
        hooks
    }

    #[tokio::test]
    async fn a_create_hook_rewrites_the_record() {
        let hooks = hooks(
            "exports.onRecordCreate = (e) => ({ ...e.record, slug: e.record.title + \"-1\" })",
            true,
        );
        let mut record = json!({ "title": "hello" });
        hooks
            .before_create(&collection(), &RequestContext::anonymous(), &mut record)
            .await
            .unwrap();
        assert_eq!(record["slug"], "hello-1");
    }

    #[tokio::test]
    async fn a_disabled_hook_never_runs() {
        let hooks = hooks(
            "exports.onRecordCreate = () => { throw new Error(\"boom\") }",
            false,
        );
        let mut record = json!({ "title": "hello" });
        hooks
            .before_create(&collection(), &RequestContext::anonymous(), &mut record)
            .await
            .unwrap();
        assert_eq!(record, json!({ "title": "hello" }));
    }

    #[tokio::test]
    async fn a_thrown_hook_refuses_the_write() {
        let hooks = hooks(
            "exports.onRecordUpdate = () => { throw new Error(\"no\") }",
            true,
        );
        let mut record = json!({ "title": "hello" });
        let error = hooks
            .before_update(&collection(), &RequestContext::anonymous(), &mut record)
            .await
            .unwrap_err();
        assert!(matches!(error, Error::Validation(_)), "{error}");
    }

    #[tokio::test]
    async fn a_delete_hook_is_handed_the_id() {
        let hooks = hooks(
            "exports.onRecordDelete = (e) => { if (e.record.id !== \"7\") throw new Error(\"wrong id\") }",
            true,
        );
        let ctx = RequestContext::anonymous();
        hooks.before_delete(&collection(), &ctx, "7").await.unwrap();
        assert!(hooks.before_delete(&collection(), &ctx, "8").await.is_err());
    }

    #[tokio::test]
    async fn a_hook_that_returns_a_non_record_is_refused() {
        let hooks = hooks("exports.onRecordCreate = () => 42", true);
        let mut record = json!({});
        let error = hooks
            .before_create(&collection(), &RequestContext::anonymous(), &mut record)
            .await
            .unwrap_err();
        assert!(
            error.to_string().contains("must return a record"),
            "{error}"
        );
    }

    #[tokio::test]
    async fn enabling_nothing_is_refused() {
        let hooks = Hooks::default();
        let error = hooks.store(deployed("   ", true)).unwrap_err();
        assert!(matches!(error, Error::Validation(_)), "{error}");
        // Nothing deployed, nothing to refuse: the default is a no-op, not an error.
        let mut record = json!({});
        hooks
            .before_create(&collection(), &RequestContext::anonymous(), &mut record)
            .await
            .unwrap();
        assert_eq!(record, json!({}));
    }

    #[tokio::test]
    async fn the_auth_the_hook_sees_is_the_caller_s() {
        let hooks = hooks(
            "exports.onRecordCreate = (e) => { if (e.auth.id !== \"u1\") throw new Error(\"anonymous\") ; return e.record }",
            true,
        );
        let ctx = RequestContext::authenticated("u1", "a@b.c", "c1", "users");
        let mut record = json!({});
        hooks
            .before_create(&collection(), &ctx, &mut record)
            .await
            .unwrap();
    }

    #[tokio::test]
    async fn the_test_panel_runs_the_named_event() {
        let program = "exports.onRecordCreate = (e) => { console.log(e.collection, e.auth.id); return e.record }";
        let run = test(program, "create", "posts", json!({ "title": "hi" }))
            .await
            .unwrap();
        assert!(run.handled);
        assert_eq!(run.output, Some(json!({ "title": "hi" })));
        assert_eq!(run.logs, ["posts "], "the anonymous auth has no id");
        // The same program for an event it does not define is a no-op, not an error.
        let run = test(program, "delete", "posts", json!({ "id": "1" }))
            .await
            .unwrap();
        assert!(!run.handled);
        assert!(
            test(program, "record.post", "posts", json!({}))
                .await
                .is_err()
        );
    }
}

//! Event hooks: one JavaScript source, one exported function per event.
//!
//! A hooks file is a CommonJS module — `exports.onRecordCreate = (event) => …` —
//! with one *optional* function per event, so a file that only handles creation is
//! not an error for the two events it ignores. The function receives an event
//! object, returns the record to write (`undefined` means "leave it as it is"), and
//! throws to reject the write.
//!
//! A hook is code the operator wrote, not code the caller wrote, but a record write
//! must not be able to take the server down with it. Every run gets its own QuickJS
//! runtime: its own heap, its own deadline, and nothing carried over from the last
//! run. Only JSON crosses that boundary — an event object in, one string out.
//!
//! The engine is synchronous and CPU-bound, so callers run it off the reactor
//! thread (`spawn_blocking`); that is why nothing here is `async`.
//!
//! The Studio compiles TypeScript into this CommonJS shape before deploying (see
//! `studio/src/lib/utils/hooks.ts`). The *server* runs JavaScript: a source written
//! straight over the API must already be in the shape above.

use std::time::{Duration, Instant};

use lazypock_core::{Error, Result};
use rquickjs::{Context, Runtime};
use serde_json::{Value, json};

/// How much memory one run may allocate. A hook that needs more than this is not
/// transforming a record, it is doing something that belongs in a service.
const MEMORY: usize = 16 * 1024 * 1024;

/// How long one run may take. Long enough for a lookup against the database, short
/// enough that a runaway loop is not a stalled write.
const TIMEOUT: Duration = Duration::from_millis(500);

/// The record events a hook can answer.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Event {
    Create,
    Update,
    Delete,
}

impl Event {
    /// Every event, in the order the Studio lists them.
    pub const ALL: [Event; 3] = [Event::Create, Event::Update, Event::Delete];

    /// The `event` field the hook sees.
    pub fn name(self) -> &'static str {
        match self {
            Event::Create => "record.create",
            Event::Update => "record.update",
            Event::Delete => "record.delete",
        }
    }

    /// The exported function this event looks for. An absent one is not an error:
    /// it means the file does not handle this event.
    pub fn function(self) -> &'static str {
        match self {
            Event::Create => "onRecordCreate",
            Event::Update => "onRecordUpdate",
            Event::Delete => "onRecordDelete",
        }
    }

    /// Read an event back from a name, `record.create` or the bare `create`.
    pub fn parse(name: &str) -> Option<Event> {
        let short = name.trim().trim_start_matches("record.");
        Event::ALL.into_iter().find(|event| {
            event.name() == name.trim() || event.name().ends_with(&format!(".{short}"))
        })
    }

    /// The object the hook's function receives.
    pub fn payload(self, collection: &str, record: Value, auth: Value) -> Value {
        json!({
            "event": self.name(),
            "collection": collection,
            "record": record,
            "auth": auth,
        })
    }
}

/// What one run produced.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Run {
    /// `false` when the source exports no function for this event, in which case
    /// the write goes through untouched.
    pub handled: bool,
    /// The record the hook returned. `None` when it returned nothing, which leaves
    /// the record as it was.
    pub output: Option<Value>,
    /// Everything the hook passed to `console.log` (and friends), in order.
    pub logs: Vec<String>,
}

/// Run the hook for `event` against `payload`.
///
/// A hook that throws is [`Error::Validation`] — the write it refused is a bad
/// request. A source that will not compile, or a run that outlives [`TIMEOUT`], is
/// [`Error::Internal`]: that is a broken deployment, and no caller can fix it.
pub fn run(source: &str, event: Event, payload: &Value) -> Result<Run> {
    if source.trim().is_empty() {
        return Ok(Run::default());
    }
    let runtime = Runtime::new().map_err(failed)?;
    runtime.set_memory_limit(MEMORY);
    let deadline = Instant::now() + TIMEOUT;
    runtime.set_interrupt_handler(Some(Box::new(move || Instant::now() >= deadline)));

    let context = Context::full(&runtime).map_err(failed)?;
    context.with(|ctx| {
        ctx.globals()
            .set("__lazypock_event", payload.to_string())
            .map_err(failed)?;
        let raw: String = ctx
            .eval(harness(source, event.function()))
            .map_err(|e| refused(&ctx, e))?;
        parse(&raw, event)
    })
}

/// The report the harness returns, read back into a [`Run`].
fn parse(raw: &str, event: Event) -> Result<Run> {
    let value: Value = serde_json::from_str(raw).map_err(|e| {
        Error::Internal(format!("hooks: the runner wrote an unreadable report: {e}"))
    })?;
    let logs = value
        .get("logs")
        .and_then(Value::as_array)
        .map(|entries| {
            entries
                .iter()
                .filter_map(|entry| entry.as_str().map(str::to_string))
                .collect()
        })
        .unwrap_or_default();
    if !value
        .get("handled")
        .and_then(Value::as_bool)
        .unwrap_or(false)
    {
        return Ok(Run {
            handled: false,
            output: None,
            logs,
        });
    }
    if let Some(error) = value.get("error").and_then(Value::as_str) {
        return Err(Error::Validation(format!(
            "{} refused the write: {error}",
            event.function()
        )));
    }
    Ok(Run {
        handled: true,
        output: value.get("output").filter(|out| !out.is_null()).cloned(),
        logs,
    })
}

/// The script a run evaluates: the operator's source between a `module`/`exports`
/// pair and a `console` that collects into the report.
///
/// The whole thing is one function expression, so the source's declarations stay
/// inside it and the only way out is the `exports` object.
fn harness(source: &str, function: &str) -> String {
    const BEFORE: &str = r#"(function () {
  var module = { exports: {} };
  var exports = module.exports;
  var logs = [];
  var fmt = function (value) {
    if (typeof value === "string") return value;
    try { return JSON.stringify(value); } catch (e) { return String(value); }
  };
  var at = function (prefix) {
    return function () {
      var parts = [];
      for (var i = 0; i < arguments.length; i++) parts.push(fmt(arguments[i]));
      logs.push(prefix + parts.join(" "));
    };
  };
  var console = { log: at(""), info: at(""), debug: at(""), warn: at("warn: "), error: at("error: ") };
"#;
    const AFTER: &str = r#"
  if (typeof fn !== "function") return JSON.stringify({ handled: false, logs: logs });
  try {
    var out = fn(JSON.parse(__lazypock_event));
    return JSON.stringify({ handled: true, output: out === undefined ? null : out, logs: logs });
  } catch (e) {
    return JSON.stringify({ handled: true, error: (e && e.message !== undefined) ? String(e.message) : String(e), logs: logs });
  }
})()"#;

    let mut script = String::with_capacity(BEFORE.len() + source.len() + AFTER.len() + 48);
    script.push_str(BEFORE);
    script.push_str(source);
    // The name is one of three constants, never caller input.
    script.push_str(&format!("\n  var fn = module.exports[\"{function}\"];"));
    script.push_str(AFTER);
    script
}

/// A throw the harness did not catch — the source itself will not compile. Nothing
/// is left on the stack to recover the message from but the caught exception.
fn refused(ctx: &rquickjs::Ctx<'_>, cause: rquickjs::Error) -> Error {
    if matches!(cause, rquickjs::Error::Exception)
        && let Some(message) = ctx.catch().as_exception().and_then(|e| e.message())
    {
        return Error::Internal(format!("hooks: {message}"));
    }
    failed(cause)
}

fn failed(cause: rquickjs::Error) -> Error {
    Error::Internal(format!("hooks: {cause}"))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn create() -> Event {
        Event::Create
    }

    fn call(source: &str, event: Event, payload: Value) -> Result<Run> {
        run(source, event, &payload)
    }

    #[test]
    fn a_hook_rewrites_the_record_it_was_given() {
        let source =
            r#"exports.onRecordCreate = (e) => ({ ...e.record, slug: "x-" + e.record.id });"#;
        let payload = create().payload("posts", json!({ "id": "7" }), json!({}));
        let run = call(source, create(), payload).unwrap();
        assert!(run.handled);
        assert_eq!(run.output.unwrap()["slug"], "x-7");
    }

    #[test]
    fn an_absent_function_leaves_the_write_alone() {
        let source = r#"exports.onRecordCreate = (e) => e.record;"#;
        let run = call(source, Event::Update, json!({})).unwrap();
        assert!(!run.handled);
        assert_eq!(run.output, None);
    }

    #[test]
    fn returning_nothing_keeps_the_record() {
        let source = r#"exports.onRecordCreate = () => { console.log("seen"); };"#;
        let run = call(source, create(), json!({})).unwrap();
        assert!(run.handled);
        assert_eq!(run.output, None);
        assert_eq!(run.logs, vec!["seen".to_string()]);
    }

    #[test]
    fn a_thrown_error_is_a_refused_write() {
        let source = r#"exports.onRecordCreate = () => { throw new Error("title is required"); };"#;
        let error = call(source, create(), json!({})).unwrap_err();
        assert!(matches!(error, Error::Validation(_)));
        assert!(error.to_string().contains("title is required"), "{error}");
    }

    #[test]
    fn the_event_object_is_the_shape_the_docs_promise() {
        let source = r#"exports.onRecordCreate = (e) => {
            console.log(e.event, e.collection, e.auth.email, typeof e.record.title);
            return e.record;
        };"#;
        let payload = create().payload(
            "posts",
            json!({ "title": "hi" }),
            json!({ "email": "a@b.c" }),
        );
        let run = call(source, create(), payload).unwrap();
        assert_eq!(
            run.logs,
            vec!["record.create posts a@b.c string".to_string()]
        );
    }

    #[test]
    fn a_runaway_hook_is_cut_off() {
        let source = r#"exports.onRecordCreate = () => { while (true) {} };"#;
        let started = Instant::now();
        let error = call(source, create(), json!({})).unwrap_err();
        assert!(matches!(error, Error::Internal(_)), "{error}");
        assert!(
            started.elapsed() < TIMEOUT * 10,
            "the deadline did not stop the run"
        );
    }

    #[test]
    fn a_source_that_is_not_javascript_is_a_server_error() {
        let source = "exports.onRecordCreate = (e) => { this is not js }";
        let error = call(source, create(), json!({})).unwrap_err();
        assert!(matches!(error, Error::Internal(_)), "{error}");
    }

    #[test]
    fn source_that_does_not_speak_commonjs_cannot_read_the_event() {
        // What an un-compiled TypeScript source looks like if it is deployed raw.
        let source = "export function onRecordCreate(e) { return e.record; }";
        let error = call(source, create(), json!({})).unwrap_err();
        assert!(matches!(error, Error::Internal(_)), "{error}");
    }

    #[test]
    fn an_empty_source_runs_nothing() {
        assert_eq!(run("   \n", create(), &json!({})).unwrap(), Run::default());
    }

    #[test]
    fn events_are_named_both_ways() {
        assert_eq!(Event::parse("record.create"), Some(Event::Create));
        assert_eq!(Event::parse("delete"), Some(Event::Delete));
        assert_eq!(Event::parse(" nope "), None);
        assert_eq!(
            Event::ALL.map(Event::function),
            ["onRecordCreate", "onRecordUpdate", "onRecordDelete"]
        );
    }
}

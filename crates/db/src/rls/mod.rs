//! Row-level security: rules -> Postgres policies, and the per-request context
//! that tells those policies who is asking.

mod context;
mod policies;

pub use context::{Action, RequestContext, Role, assume_owner, begin, begin_owner};
pub use policies::{apply, clear, rule_predicate, statements, validate_rules};

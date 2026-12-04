//! The public API: what an end user's application calls. Nothing here needs a
//! device key.

mod health;

use crate::state::AppState;
use axum::Router;

type Config = fn(Router<AppState>) -> Router<AppState>;
const CONFIGS: &[Config] = &[health::config];

pub fn config(r: Router<AppState>) -> Router<AppState> {
    CONFIGS.iter().fold(r, |r, f| f(r))
}

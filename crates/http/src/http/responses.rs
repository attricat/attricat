//! Small response bodies several routes share.

use serde::Serialize;
use uuid::Uuid;

/// How many items match.
#[derive(Serialize, schemars::JsonSchema)]
pub(super) struct Count {
    pub count: i64,
}

/// The background run a request started.
#[derive(Serialize, schemars::JsonSchema)]
pub(super) struct StartedRun {
    pub id: Uuid,
}

/// The background runs a request started.
#[derive(Serialize, schemars::JsonSchema)]
pub(super) struct StartedRuns {
    pub run_ids: Vec<Uuid>,
}

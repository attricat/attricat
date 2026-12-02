use crate::support;
use sqlx::AssertSqlSafe;

use api::permissions::Permission;
use api::states::AgentRunStatus;
use std::{sync::Arc, time::Duration};

use api::{
    agent_tools::{
        ToolError, change_names, change_summary_named, execute_mutation, execute_read,
        pin_record_versions,
    },
    agent_worker,
    agents::AgentProviderConfig,
    file_worker::{FileWorker, WorkerConfig},
    repository::{
        AttricatRepository, NotificationSubject, NotificationSubjectKind, RecordMatching,
        RepositoryError, SEARCH_TOTAL_COUNT_CAP,
    },
    storage::FakeObjectStore,
    task_worker::TaskHandler,
};
use axum::{Router, routing::post};
use reqwest::multipart::{Form, Part};
use support::*;
use tokio::time::{sleep, timeout};

mod attachments;
mod conversations;
mod record_forms;
mod runs;
mod tools;

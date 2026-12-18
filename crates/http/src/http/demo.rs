//! Demo restrictions. Visitors to a public demo share its sample accounts
//! and their published password, so a demo refuses, with `403
//! disabled_in_demo`, the changes that would let one visitor lock the others
//! out, send mail, run their own code on the host or reach beyond the demo.
//!
//! A demo is either the whole deployment (`ATTRICAT_DEMO_MODE`) or one
//! workspace the operator made a demo. Workspace changes ask about the
//! request's workspace; account-wide changes, which have no workspace to ask,
//! ask about the account (see `is_demo_account`). The rules are in
//! `docs/demo-workspaces.md`.

use uuid::Uuid;

use super::{AppState, error::ApiError};

/// Whether requests in this workspace get the demo restrictions.
pub(super) async fn is_demo_workspace(
    state: &AppState,
    workspace_id: Uuid,
) -> Result<bool, ApiError> {
    Ok(state.demo_mode || state.repository.workspace_is_demo(workspace_id).await?)
}

/// Refuses a change in a demo workspace.
pub(super) async fn refuse_in_demo_workspace(
    state: &AppState,
    workspace_id: Uuid,
) -> Result<(), ApiError> {
    if is_demo_workspace(state, workspace_id).await? {
        return Err(ApiError::disabled_in_demo());
    }
    Ok(())
}

/// Whether account-wide changes are refused for this account: in a demo
/// deployment every account, otherwise a sample account or one whose only
/// access is through demo workspaces.
pub(super) async fn is_demo_account(state: &AppState, user_id: Uuid) -> Result<bool, ApiError> {
    Ok(state.demo_mode || state.repository.is_demo_account(user_id).await?)
}

/// Whether account-wide changes are refused for this session: it is in a
/// demo workspace, or its account is a demo account.
pub(super) async fn restricts_account(
    state: &AppState,
    user_id: Uuid,
    workspace_id: Uuid,
) -> Result<bool, ApiError> {
    Ok(is_demo_workspace(state, workspace_id).await? || is_demo_account(state, user_id).await?)
}

/// Refuses an account-wide change made from a demo workspace, or for a demo
/// account from anywhere.
pub(super) async fn refuse_demo_account(
    state: &AppState,
    user_id: Uuid,
    workspace_id: Uuid,
) -> Result<(), ApiError> {
    if restricts_account(state, user_id, workspace_id).await? {
        return Err(ApiError::disabled_in_demo());
    }
    Ok(())
}

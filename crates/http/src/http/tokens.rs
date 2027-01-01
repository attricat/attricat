use crate::http::lists::List;
use axum::response::NoContent;
use chrono::{DateTime, Utc};
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use uuid::Uuid;

use super::{
    auth::{ActiveWorkspace, AuthenticatedPrincipal},
    error::ApiError,
    extractors::{ApiJson, ApiPath},
    members::opaque_secret,
    openapi::Created,
};
use crate::repository::{MAX_TOKEN_LABEL_CHARS, PersonalApiToken};

const PERSONAL_TOKEN_PREFIX: &str = "cat_pat_";

#[derive(Deserialize, schemars::JsonSchema)]
#[serde(deny_unknown_fields)]
pub(super) struct CreateTokenRequest {
    label: String,
    permissions: Vec<String>,
    expires_at: Option<DateTime<Utc>>,
}

#[derive(Serialize, schemars::JsonSchema)]
pub(super) struct CreatedToken {
    #[serde(flatten)]
    token: TokenMetadata,
    /// This is the only response that includes the secret. It is never stored.
    secret: String,
}

#[derive(Serialize, schemars::JsonSchema)]
pub(super) struct TokenMetadata {
    id: Uuid,
    label: String,
    permissions: Vec<String>,
    expires_at: Option<DateTime<Utc>>,
    revoked_at: Option<DateTime<Utc>>,
    last_used_at: Option<DateTime<Utc>>,
    created_at: DateTime<Utc>,
}

impl From<PersonalApiToken> for TokenMetadata {
    fn from(token: PersonalApiToken) -> Self {
        Self {
            id: token.id,
            label: token.label,
            permissions: token.permissions,
            expires_at: token.expires_at,
            revoked_at: token.revoked_at,
            last_used_at: token.last_used_at,
            created_at: token.created_at,
        }
    }
}

pub(super) async fn create(
    super::auth::ScopedRepository(repository): super::auth::ScopedRepository,
    AuthenticatedPrincipal(user_id, issuer_token_id): AuthenticatedPrincipal,
    ActiveWorkspace(workspace_id): ActiveWorkspace,
    ApiJson(input): ApiJson<CreateTokenRequest>,
) -> Result<Created<CreatedToken>, ApiError> {
    let label = input.label.trim();
    if label.is_empty() || label.chars().count() > MAX_TOKEN_LABEL_CHARS {
        return Err(ApiError::text_length("label", 1, MAX_TOKEN_LABEL_CHARS));
    }
    if input.permissions.is_empty() {
        return Err(ApiError::invalid_input(
            "choose at least one permission".into(),
        ));
    }
    let secret = opaque_secret(PERSONAL_TOKEN_PREFIX);
    let digest = Sha256::digest(secret.as_bytes());
    let token_id = Uuid::new_v4();
    repository
        .issue_personal_api_token(
            token_id,
            user_id,
            workspace_id,
            label,
            &digest,
            &input.permissions,
            input.expires_at,
            issuer_token_id,
        )
        .await?;
    let token = TokenMetadata {
        id: token_id,
        label: label.to_owned(),
        permissions: input.permissions,
        expires_at: input.expires_at,
        revoked_at: None,
        last_used_at: None,
        created_at: Utc::now(),
    };
    Ok(Created(CreatedToken { token, secret }))
}

pub(super) async fn list(
    super::auth::ScopedRepository(repository): super::auth::ScopedRepository,
    AuthenticatedPrincipal(user_id, _): AuthenticatedPrincipal,
    ActiveWorkspace(workspace_id): ActiveWorkspace,
) -> Result<List<TokenMetadata>, ApiError> {
    Ok(List(
        repository
            .list_personal_api_tokens(user_id, workspace_id)
            .await?
            .into_iter()
            .map(TokenMetadata::from)
            .collect(),
    ))
}

pub(super) async fn revoke(
    super::auth::ScopedRepository(repository): super::auth::ScopedRepository,
    AuthenticatedPrincipal(user_id, _): AuthenticatedPrincipal,
    ActiveWorkspace(workspace_id): ActiveWorkspace,
    ApiPath(token_id): ApiPath<Uuid>,
) -> Result<NoContent, ApiError> {
    if repository
        .revoke_personal_api_token(token_id, user_id, workspace_id)
        .await?
    {
        Ok(NoContent)
    } else {
        Err(ApiError::not_found("personal API token"))
    }
}

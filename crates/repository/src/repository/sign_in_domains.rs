//! Email domains routed to a workspace's identity provider, so that people
//! can sign on without knowing the workspace's identifier. Only the operator
//! sets them, after checking that the workspace owns each domain.

use serde_json::json;
use uuid::Uuid;

use super::{
    AttricatRepository, RepositoryError,
    operator_workspaces::{OPERATOR_ACTOR, is_login_identifier},
};

/// Domains one workspace may route.
pub const MAX_SIGN_IN_DOMAINS_PER_WORKSPACE: usize = 50;
const DOMAINS_UPDATED_ACTION: &str = "workspace.sign_in_domains.update";

/// The domain of an email address, lowercased, if it has one.
pub fn email_domain(email: &str) -> Option<String> {
    let (local, domain) = email.trim().rsplit_once('@')?;
    let domain = domain.to_lowercase();
    (!local.is_empty() && is_login_identifier(&domain)).then_some(domain)
}

impl<S: super::RepositoryScope> AttricatRepository<S> {
    /// The workspace an email domain signs on through, while that workspace
    /// exists. Whether its provider is on is for the caller to check.
    pub async fn workspace_for_sign_in_domain(
        &self,
        domain: &str,
    ) -> Result<Option<Uuid>, RepositoryError> {
        Ok(sqlx::query_scalar(
            // no-workspace-filter: an email domain is how sign-in finds its workspace, and each domain belongs to one workspace
            "SELECT d.workspace_id FROM workspace_sign_in_domains d JOIN workspaces w ON w.id = d.workspace_id WHERE d.domain = $1 AND w.deleted_at IS NULL",
        )
        .bind(domain)
        .fetch_optional(&self.pool)
        .await?)
    }
}

impl AttricatRepository {
    pub async fn sign_in_domains(&self) -> Result<Vec<String>, RepositoryError> {
        Ok(sqlx::query_scalar(
            "SELECT domain FROM workspace_sign_in_domains WHERE workspace_id = $1 ORDER BY domain",
        )
        .bind(self.workspace_id())
        .fetch_all(&self.pool)
        .await?)
    }

    /// Replaces the workspace's domains with `domains`, normalized and
    /// without repeats. A domain another workspace routes is refused.
    pub async fn replace_sign_in_domains(
        &self,
        domains: &[String],
    ) -> Result<Vec<String>, RepositoryError> {
        let mut normalized: Vec<String> = domains
            .iter()
            .map(|domain| domain.trim().to_lowercase())
            .collect();
        normalized.sort();
        normalized.dedup();
        if normalized.len() > MAX_SIGN_IN_DOMAINS_PER_WORKSPACE
            || !normalized.iter().all(|domain| is_login_identifier(domain))
        {
            return Err(RepositoryError::InvalidSignInDomain);
        }
        let workspace_id = self.workspace_id();
        let mut tx = self.pool.begin().await?;
        let previous: Vec<String> = sqlx::query_scalar(
            "DELETE FROM workspace_sign_in_domains WHERE workspace_id = $1 RETURNING domain",
        )
        .bind(workspace_id)
        .fetch_all(&mut *tx)
        .await?;
        let inserted = sqlx::query("INSERT INTO workspace_sign_in_domains (domain, workspace_id) SELECT unnest($1::text[]), $2 ON CONFLICT (domain) DO NOTHING")
            .bind(&normalized)
            .bind(workspace_id)
            .execute(&mut *tx)
            .await?
            .rows_affected();
        if inserted != normalized.len() as u64 {
            return Err(RepositoryError::SignInDomainTaken);
        }
        let mut previous = previous;
        previous.sort();
        if previous != normalized {
            self.with_workspace_audit_action(
                DOMAINS_UPDATED_ACTION,
                json!({ "type": "workspace", "id": workspace_id }),
                json!({ "actor": OPERATOR_ACTOR, "previous": previous, "domains": normalized }),
            )
            .commit_mutation(tx)
            .await?;
        } else {
            tx.commit().await?;
        }
        Ok(normalized)
    }
}

#[cfg(test)]
mod tests {
    use super::email_domain;

    #[test]
    fn an_email_domain_is_lowercased_and_must_look_like_a_domain() {
        assert_eq!(
            email_domain(" Ada@Example.COM ").as_deref(),
            Some("example.com")
        );
        assert_eq!(
            email_domain("a@b@sub.example.org").as_deref(),
            Some("sub.example.org")
        );
        for invalid in [
            "",
            "ada",
            "@example.com",
            "ada@localhost",
            "ada@exa mple.com",
        ] {
            assert_eq!(email_domain(invalid), None, "{invalid:?}");
        }
    }
}

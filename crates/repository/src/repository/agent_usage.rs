//! Agent usage metered per workspace, for billing: accepted runs and model
//! calls with their tokens and tool calls, attributed to the member and the
//! conversation they belong to.
//!
//! Each fact is one row of `agent_usage_events`, and the same transaction
//! adds it to its month's row in `agent_usage_months`, so a month's usage is
//! a sum over a few rows per member and model. Months are UTC calendar
//! months. An operator may set a monthly token budget: once the month's
//! tokens reach it, new runs are refused while runs already started finish,
//! and owners are warned as usage crosses each of
//! [`AGENT_BUDGET_WARNING_PERCENTS`].

use chrono::{Datelike, NaiveDate};
use serde::Serialize;
use serde_json::json;
use sqlx::{AssertSqlSafe, FromRow, PgConnection};
use uuid::Uuid;

use super::{
    AttricatRepository, RepositoryError,
    notifications::{NewNotification, kinds},
    operator_workspaces::operator_metadata,
    roles::OWNER_ROLE_ID,
};

/// The shares of the budget at which owners are warned, in percent.
pub const AGENT_BUDGET_WARNING_PERCENTS: [i16; 2] = [80, 100];
/// The share of the budget that refuses new runs, in percent.
const BUDGET_REACHED_PERCENT: i16 = 100;
const PERCENT: i128 = 100;
/// The largest budget, the largest integer a JavaScript client reads exactly.
pub const MAX_AGENT_MONTHLY_TOKEN_BUDGET: i64 = 9_007_199_254_740_991;
/// How a usage month is written in the API.
pub const USAGE_MONTH_FORMAT: &str = "%Y-%m";
const AGENT_BUDGET_UPDATED_ACTION: &str = "workspace.agent_token_budget.update";
const WORKSPACE_GRANT_SCOPE: &str = "workspace";
const PERSON_USER_KIND: &str = "person";
/// The current UTC month, as stored.
const CURRENT_MONTH: &str = "date_trunc('month', now() AT TIME ZONE 'UTC')::date";

/// What a model call was made for.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum AgentUsagePurpose {
    /// A round of an agent run.
    AgentRun,
    /// Naming a conversation after its first answer.
    ConversationTitle,
    /// Proposing record form values from a request and its attachments.
    SmartFill,
}

impl AgentUsagePurpose {
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::AgentRun => "agent_run",
            Self::ConversationTitle => "conversation_title",
            Self::SmartFill => "smart_fill",
        }
    }
}

/// What one usage event records.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
enum UsageKind {
    Run,
    ModelCall,
}

impl UsageKind {
    const fn as_str(self) -> &'static str {
        match self {
            Self::Run => "run",
            Self::ModelCall => "model_call",
        }
    }
}

/// Whether a model call returned a reply.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum ModelCallOutcome {
    Succeeded,
    Failed,
}

impl ModelCallOutcome {
    const fn as_str(self) -> &'static str {
        match self {
            Self::Succeeded => "succeeded",
            Self::Failed => "failed",
        }
    }
}

/// One model call, with the tokens the provider reported for it. A failed
/// call usually reports none, but still counts as a call.
#[derive(Clone, Copy, Debug)]
pub struct ModelCallUsage<'a> {
    pub purpose: AgentUsagePurpose,
    pub user_id: Uuid,
    pub conversation_id: Option<Uuid>,
    pub run_id: Option<Uuid>,
    pub model: &'a str,
    pub input_tokens: u64,
    pub output_tokens: u64,
    /// Tool calls the reply asked for.
    pub tool_calls: usize,
    pub outcome: ModelCallOutcome,
}

/// Usage summed over some rows of a month.
#[derive(Clone, Copy, Debug, Default, Eq, PartialEq, Serialize, FromRow)]
pub struct AgentUsageTotals {
    pub runs: i64,
    pub model_calls: i64,
    pub failed_model_calls: i64,
    pub input_tokens: i64,
    pub output_tokens: i64,
    pub tool_calls: i64,
}

impl AgentUsageTotals {
    fn add(&mut self, other: &Self) {
        self.runs += other.runs;
        self.model_calls += other.model_calls;
        self.failed_model_calls += other.failed_model_calls;
        self.input_tokens += other.input_tokens;
        self.output_tokens += other.output_tokens;
        self.tool_calls += other.tool_calls;
    }

    pub fn tokens(&self) -> i64 {
        self.input_tokens.saturating_add(self.output_tokens)
    }
}

#[derive(Clone, Debug, Serialize, FromRow)]
pub struct AgentModelUsage {
    pub model: String,
    #[serde(flatten)]
    #[sqlx(flatten)]
    pub usage: AgentUsageTotals,
}

#[derive(Clone, Debug, Serialize, FromRow)]
pub struct AgentUserUsage {
    pub user_id: Uuid,
    pub display_name: Option<String>,
    pub email: Option<String>,
    #[serde(flatten)]
    #[sqlx(flatten)]
    pub usage: AgentUsageTotals,
}

/// A workspace's agent usage in one month.
#[derive(Clone, Debug, Serialize)]
pub struct AgentUsageReport {
    /// `YYYY-MM`, in UTC.
    pub month: String,
    /// The monthly token budget; `None` is unlimited.
    pub budget_tokens: Option<i64>,
    /// Input and output tokens together, which the budget counts.
    pub used_tokens: i64,
    pub totals: AgentUsageTotals,
    pub models: Vec<AgentModelUsage>,
    pub users: Vec<AgentUserUsage>,
}

/// Reads a `YYYY-MM` month as its first day.
pub fn parse_usage_month(text: &str) -> Option<NaiveDate> {
    let (year, month) = text.split_once('-')?;
    if year.len() != 4 || month.len() != 2 {
        return None;
    }
    NaiveDate::from_ymd_opt(year.parse().ok()?, month.parse().ok()?, 1)
}

/// The first day of the UTC month of `date`.
pub fn usage_month_of(date: NaiveDate) -> NaiveDate {
    date.with_day(1).expect("every month has a first day")
}

/// Whether `used` tokens reach `percent` of `budget`.
fn reaches(used: i64, budget: i64, percent: i16) -> bool {
    i128::from(used) * PERCENT >= i128::from(budget) * i128::from(percent)
}

fn tokens(count: u64) -> i64 {
    i64::try_from(count).unwrap_or(i64::MAX)
}

const USAGE_SUMS: &str = "sum(runs)::bigint AS runs, sum(model_calls)::bigint AS model_calls, \
     sum(failed_model_calls)::bigint AS failed_model_calls, sum(input_tokens)::bigint AS input_tokens, \
     sum(output_tokens)::bigint AS output_tokens, sum(tool_calls)::bigint AS tool_calls";

impl AttricatRepository {
    /// The workspace's budget and the tokens used this month.
    async fn agent_budget_state_on(
        &self,
        connection: &mut PgConnection,
    ) -> Result<(Option<i64>, i64), RepositoryError> {
        Ok(sqlx::query_as(AssertSqlSafe(format!(
            "SELECT w.agent_monthly_token_budget, COALESCE((SELECT sum(u.input_tokens + u.output_tokens) FROM agent_usage_months u WHERE u.workspace_id = w.id AND u.usage_month = {CURRENT_MONTH}), 0)::bigint FROM workspaces w WHERE w.id = $1"
        )))
        .bind(self.workspace_id())
        .fetch_optional(connection)
        .await?
        .unwrap_or((None, 0)))
    }

    /// Refuses new agent work once this month's tokens reach the budget.
    pub(super) async fn check_agent_token_budget_on(
        &self,
        connection: &mut PgConnection,
    ) -> Result<(), RepositoryError> {
        match self.agent_budget_state_on(connection).await? {
            (Some(budget), used) if reaches(used, budget, BUDGET_REACHED_PERCENT) => {
                Err(RepositoryError::AgentTokenBudgetReached {
                    budget_tokens: budget,
                    used_tokens: used,
                })
            }
            _ => Ok(()),
        }
    }

    /// [`Self::check_agent_token_budget_on`] outside a transaction, for agent
    /// work that is not a run, such as proposing form values.
    pub async fn check_agent_token_budget(&self) -> Result<(), RepositoryError> {
        let mut connection = self.pool.acquire().await?;
        self.check_agent_token_budget_on(&mut connection).await
    }

    /// Counts a run accepted in the caller's transaction.
    pub(super) async fn record_agent_run_usage_on(
        &self,
        connection: &mut PgConnection,
        run_id: Uuid,
        conversation_id: Uuid,
        user_id: Uuid,
        model: &str,
    ) -> Result<(), RepositoryError> {
        sqlx::query(AssertSqlSafe(format!(
            "INSERT INTO agent_usage_events (id, workspace_id, usage_month, kind, purpose, user_id, conversation_id, run_id, model) VALUES ($1, $2, {CURRENT_MONTH}, $3, $4, $5, $6, $7, $8)"
        )))
        .bind(Uuid::new_v4())
        .bind(self.workspace_id())
        .bind(UsageKind::Run.as_str())
        .bind(AgentUsagePurpose::AgentRun.as_str())
        .bind(user_id)
        .bind(conversation_id)
        .bind(run_id)
        .bind(model)
        .execute(&mut *connection)
        .await?;
        sqlx::query(AssertSqlSafe(format!(
            "INSERT INTO agent_usage_months (workspace_id, usage_month, user_id, model, runs) VALUES ($1, {CURRENT_MONTH}, $2, $3, 1) \
             ON CONFLICT (workspace_id, usage_month, user_id, model) DO UPDATE SET runs = agent_usage_months.runs + 1, updated_at = now()"
        )))
        .bind(self.workspace_id())
        .bind(user_id)
        .bind(model)
        .execute(&mut *connection)
        .await?;
        Ok(())
    }

    /// Records one model call and warns owners when it takes the month's
    /// tokens past a share of the budget.
    pub async fn record_agent_model_call(
        &self,
        usage: &ModelCallUsage<'_>,
    ) -> Result<(), RepositoryError> {
        let input_tokens = tokens(usage.input_tokens);
        let output_tokens = tokens(usage.output_tokens);
        let tool_calls = i32::try_from(usage.tool_calls).unwrap_or(i32::MAX);
        let failed = i64::from(usage.outcome == ModelCallOutcome::Failed);
        let mut transaction = self.pool.begin().await?;
        sqlx::query(AssertSqlSafe(format!(
            "INSERT INTO agent_usage_events (id, workspace_id, usage_month, kind, purpose, user_id, conversation_id, run_id, model, outcome, input_tokens, output_tokens, tool_calls) VALUES ($1, $2, {CURRENT_MONTH}, $3, $4, $5, $6, $7, $8, $9, $10, $11, $12)"
        )))
        .bind(Uuid::new_v4())
        .bind(self.workspace_id())
        .bind(UsageKind::ModelCall.as_str())
        .bind(usage.purpose.as_str())
        .bind(usage.user_id)
        .bind(usage.conversation_id)
        .bind(usage.run_id)
        .bind(usage.model)
        .bind(usage.outcome.as_str())
        .bind(input_tokens)
        .bind(output_tokens)
        .bind(tool_calls)
        .execute(&mut *transaction)
        .await?;
        sqlx::query(AssertSqlSafe(format!(
            "INSERT INTO agent_usage_months (workspace_id, usage_month, user_id, model, model_calls, failed_model_calls, input_tokens, output_tokens, tool_calls) VALUES ($1, {CURRENT_MONTH}, $2, $3, 1, $4, $5, $6, $7) \
             ON CONFLICT (workspace_id, usage_month, user_id, model) DO UPDATE SET \
               model_calls = agent_usage_months.model_calls + 1, \
               failed_model_calls = agent_usage_months.failed_model_calls + EXCLUDED.failed_model_calls, \
               input_tokens = agent_usage_months.input_tokens + EXCLUDED.input_tokens, \
               output_tokens = agent_usage_months.output_tokens + EXCLUDED.output_tokens, \
               tool_calls = agent_usage_months.tool_calls + EXCLUDED.tool_calls, \
               updated_at = now()"
        )))
        .bind(self.workspace_id())
        .bind(usage.user_id)
        .bind(usage.model)
        .bind(failed)
        .bind(input_tokens)
        .bind(output_tokens)
        .bind(i64::from(tool_calls))
        .execute(&mut *transaction)
        .await?;
        if input_tokens > 0 || output_tokens > 0 {
            self.warn_agent_budget_on(&mut transaction).await?;
        }
        transaction.commit().await?;
        Ok(())
    }

    /// Notifies the workspace's owners once for each share of the budget the
    /// month's tokens reached, naming the highest one newly reached.
    async fn warn_agent_budget_on(
        &self,
        transaction: &mut sqlx::Transaction<'_, sqlx::Postgres>,
    ) -> Result<(), RepositoryError> {
        let (Some(budget), used) = self.agent_budget_state_on(transaction).await? else {
            return Ok(());
        };
        let mut reached = None;
        for percent in AGENT_BUDGET_WARNING_PERCENTS {
            if !reaches(used, budget, percent) {
                continue;
            }
            let inserted = sqlx::query(AssertSqlSafe(format!(
                "INSERT INTO agent_usage_budget_warnings (workspace_id, usage_month, threshold_percent, budget_tokens) VALUES ($1, {CURRENT_MONTH}, $2, $3) ON CONFLICT DO NOTHING"
            )))
            .bind(self.workspace_id())
            .bind(percent)
            .bind(budget)
            .execute(&mut **transaction)
            .await?
            .rows_affected();
            if inserted == 1 {
                reached = Some(percent);
            }
        }
        let Some(percent) = reached else {
            return Ok(());
        };
        let month: NaiveDate = sqlx::query_scalar(AssertSqlSafe(format!("SELECT {CURRENT_MONTH}")))
            .fetch_one(&mut **transaction)
            .await?;
        let owners: Vec<Uuid> = sqlx::query_scalar(
            "SELECT DISTINCT m.user_id FROM workspace_memberships m \
             JOIN role_grants g ON g.membership_id = m.id AND g.workspace_id = m.workspace_id \
             JOIN users u ON u.id = m.user_id \
             WHERE m.workspace_id = $1 AND m.state = 'active' AND g.role_id = $2 \
               AND g.scope_type = $3 AND g.scope_target_id = $1 AND u.kind = $4",
        )
        .bind(self.workspace_id())
        .bind(OWNER_ROLE_ID)
        .bind(WORKSPACE_GRANT_SCOPE)
        .bind(PERSON_USER_KIND)
        .fetch_all(&mut **transaction)
        .await?;
        let title = if percent >= BUDGET_REACHED_PERCENT {
            "The workspace used its monthly agent token budget; new agent requests are refused until next month".to_owned()
        } else {
            format!("The workspace used {percent}% of its monthly agent token budget")
        };
        self.notify_on(
            transaction,
            &owners,
            &NewNotification {
                kind: kinds::AGENT_TOKEN_BUDGET,
                title,
                body: None,
                actor_user_id: None,
                subject: None,
                data: json!({
                    "threshold_percent": percent,
                    "budget_tokens": budget,
                    "used_tokens": used,
                    "month": month.format(USAGE_MONTH_FORMAT).to_string(),
                }),
            },
        )
        .await?;
        Ok(())
    }

    /// The workspace's agent usage in the month starting on `month`.
    pub async fn agent_usage(&self, month: NaiveDate) -> Result<AgentUsageReport, RepositoryError> {
        let month = usage_month_of(month);
        let budget: Option<i64> =
            sqlx::query_scalar("SELECT agent_monthly_token_budget FROM workspaces WHERE id = $1")
                .bind(self.workspace_id())
                .fetch_optional(&self.pool)
                .await?
                .flatten();
        let models: Vec<AgentModelUsage> = sqlx::query_as(AssertSqlSafe(format!(
            "SELECT model, {USAGE_SUMS} FROM agent_usage_months WHERE workspace_id = $1 AND usage_month = $2 GROUP BY model ORDER BY model"
        )))
        .bind(self.workspace_id())
        .bind(month)
        .fetch_all(&self.pool)
        .await?;
        let users: Vec<AgentUserUsage> = sqlx::query_as(AssertSqlSafe(format!(
            "SELECT s.user_id, NULLIF(u.display_name, '') AS display_name, u.email, s.runs, s.model_calls, s.failed_model_calls, s.input_tokens, s.output_tokens, s.tool_calls \
             FROM (SELECT user_id, {USAGE_SUMS} FROM agent_usage_months WHERE workspace_id = $1 AND usage_month = $2 GROUP BY user_id) s \
             LEFT JOIN users u ON u.id = s.user_id \
             ORDER BY s.input_tokens + s.output_tokens DESC, s.runs DESC, s.user_id"
        )))
        .bind(self.workspace_id())
        .bind(month)
        .fetch_all(&self.pool)
        .await?;
        let mut totals = AgentUsageTotals::default();
        for model in &models {
            totals.add(&model.usage);
        }
        Ok(AgentUsageReport {
            month: month.format(USAGE_MONTH_FORMAT).to_string(),
            budget_tokens: budget,
            used_tokens: totals.tokens(),
            totals,
            models,
            users,
        })
    }

    /// [`Self::agent_usage`], for someone who manages the workspace's agents.
    pub async fn managed_agent_usage(
        &self,
        actor_id: Uuid,
        workspace_id: Uuid,
        month: NaiveDate,
    ) -> Result<AgentUsageReport, RepositoryError> {
        self.require_agent_settings_permission(actor_id, workspace_id)
            .await?;
        self.agent_usage(month).await
    }

    /// The workspace's monthly agent token budget; `None` is unlimited.
    pub async fn agent_monthly_token_budget(&self) -> Result<Option<i64>, RepositoryError> {
        sqlx::query_scalar(
            "SELECT agent_monthly_token_budget FROM workspaces WHERE id = $1 AND deleted_at IS NULL",
        )
        .bind(self.workspace_id())
        .fetch_optional(&self.pool)
        .await?
        .ok_or(RepositoryError::NotFound("workspace"))
    }

    /// Sets or, with `None`, removes the monthly agent token budget, as the
    /// deployment operator.
    pub async fn set_agent_monthly_token_budget(
        &self,
        budget: Option<i64>,
    ) -> Result<Option<i64>, RepositoryError> {
        if budget.is_some_and(|budget| !(1..=MAX_AGENT_MONTHLY_TOKEN_BUDGET).contains(&budget)) {
            return Err(RepositoryError::InvalidAgentSettings(format!(
                "monthly_token_budget must be between 1 and {MAX_AGENT_MONTHLY_TOKEN_BUDGET}, or null"
            )));
        }
        let mut transaction = self.pool.begin().await?;
        let previous: Option<Option<i64>> = sqlx::query_scalar(
            "SELECT agent_monthly_token_budget FROM workspaces WHERE id = $1 AND deleted_at IS NULL FOR UPDATE",
        )
        .bind(self.workspace_id())
        .fetch_optional(&mut *transaction)
        .await?;
        let Some(previous) = previous else {
            return Err(RepositoryError::NotFound("workspace"));
        };
        if previous == budget {
            return Ok(budget);
        }
        sqlx::query(
            "UPDATE workspaces SET agent_monthly_token_budget = $2, updated_at = now() WHERE id = $1",
        )
        .bind(self.workspace_id())
        .bind(budget)
        .execute(&mut *transaction)
        .await?;
        self.with_workspace_audit_action(
            AGENT_BUDGET_UPDATED_ACTION,
            json!({ "type": "workspace", "id": self.workspace_id() }),
            operator_metadata(json!({
                "previous_monthly_token_budget": previous,
                "monthly_token_budget": budget,
            })),
        )
        .commit_mutation(transaction)
        .await?;
        Ok(budget)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reads_months_written_as_year_and_month() {
        assert_eq!(
            parse_usage_month("2026-12"),
            NaiveDate::from_ymd_opt(2026, 12, 1)
        );
        for text in ["2026-13", "2026-1", "26-12", "2026-12-01", "december", ""] {
            assert_eq!(parse_usage_month(text), None, "{text}");
        }
    }

    #[test]
    fn budget_shares_are_reached_at_their_percent() {
        assert!(!reaches(79, 100, 80));
        assert!(reaches(80, 100, 80));
        assert!(!reaches(99, 100, BUDGET_REACHED_PERCENT));
        assert!(reaches(100, 100, BUDGET_REACHED_PERCENT));
        assert!(reaches(
            i64::MAX,
            MAX_AGENT_MONTHLY_TOKEN_BUDGET,
            BUDGET_REACHED_PERCENT
        ));
    }
}

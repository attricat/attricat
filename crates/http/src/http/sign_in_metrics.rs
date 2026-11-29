//! `attricat_auth_sign_ins_total{method, outcome}`: how each sign-in attempt
//! ended, by the method it used.

use attricat_domain::states::SessionAuthMethod;

use super::error::ApiError;
use crate::repository::ErrorCode;

pub(super) const SIGN_INS_METRIC: &str = "attricat_auth_sign_ins_total";
const METHOD_LABEL: &str = "method";
const OUTCOME_LABEL: &str = "outcome";

/// How a sign-in attempt ended, the `outcome` label.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum SignInOutcome {
    Succeeded,
    /// A wrong password, an unknown account or workspace, or an identity the
    /// provider could not prove.
    InvalidCredentials,
    /// A rate limiter refused the attempt.
    RateLimited,
    /// The credentials were proven but may not open this workspace: password
    /// sign-in is off, the identity is not linked, the invitation is invalid.
    NotPermitted,
    /// A single sign-on request expired or was already spent.
    Expired,
    /// Anything else, such as an unreachable provider or a server failure.
    Error,
}

impl SignInOutcome {
    const fn as_str(self) -> &'static str {
        match self {
            Self::Succeeded => "succeeded",
            Self::InvalidCredentials => "invalid_credentials",
            Self::RateLimited => "rate_limited",
            Self::NotPermitted => "not_permitted",
            Self::Expired => "expired",
            Self::Error => "error",
        }
    }

    /// The outcome a sign-in that failed with `code` had.
    fn of_failure(code: ErrorCode) -> Self {
        match code {
            ErrorCode::InvalidCredentials | ErrorCode::OidcSignInFailed => Self::InvalidCredentials,
            ErrorCode::RateLimited => Self::RateLimited,
            ErrorCode::PasswordSignInDisabled
            | ErrorCode::PasswordNotAvailable
            | ErrorCode::OidcIdentityNotLinked
            | ErrorCode::OidcIdentityLinkedElsewhere
            | ErrorCode::OidcEmailMissing
            | ErrorCode::OidcEmailMismatch
            | ErrorCode::InvitationInvalid
            | ErrorCode::DisabledInDemo
            | ErrorCode::NotFound
            | ErrorCode::Forbidden
            | ErrorCode::Unauthenticated => Self::NotPermitted,
            ErrorCode::OidcRequestExpired => Self::Expired,
            _ => Self::Error,
        }
    }

    pub(super) fn of<T>(result: &Result<T, ApiError>) -> Self {
        match result {
            Ok(_) => Self::Succeeded,
            Err(error) => Self::of_failure(error.code()),
        }
    }

    /// Counts one attempt with `method` that ended this way.
    pub(super) fn count(self, method: SessionAuthMethod) {
        metrics::counter!(
            SIGN_INS_METRIC,
            METHOD_LABEL => method.as_str(),
            OUTCOME_LABEL => self.as_str()
        )
        .increment(1);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn failures_map_to_bounded_outcomes() {
        assert_eq!(
            SignInOutcome::of_failure(ErrorCode::InvalidCredentials),
            SignInOutcome::InvalidCredentials
        );
        assert_eq!(
            SignInOutcome::of_failure(ErrorCode::RateLimited),
            SignInOutcome::RateLimited
        );
        assert_eq!(
            SignInOutcome::of_failure(ErrorCode::PasswordSignInDisabled),
            SignInOutcome::NotPermitted
        );
        assert_eq!(
            SignInOutcome::of_failure(ErrorCode::OidcRequestExpired),
            SignInOutcome::Expired
        );
        assert_eq!(
            SignInOutcome::of_failure(ErrorCode::OidcProviderUnavailable),
            SignInOutcome::Error
        );
        assert_eq!(SignInOutcome::of::<()>(&Ok(())), SignInOutcome::Succeeded);
    }
}

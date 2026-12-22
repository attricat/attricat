//! The account's display preferences: how the apps a person signs in to
//! show them the catalog. They change rendering only, never stored data.
use std::str::FromStr;

use axum::{Extension, Json, extract::State};
use serde::{Deserialize, Deserializer};

use super::{
    ApiError, ApiJson, AppState, SessionResponse, current_session, require_account_authority,
};
use crate::{
    http::{
        InterfaceLanguage,
        auth::{ActiveWorkspace, AuthenticatedPrincipal, AuthenticatedSession, ScopedRepository},
    },
    repository::UserPreferencesChange,
};

/// The color mode an account asks every device to use.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(super) enum ColorMode {
    Light,
    Dark,
}

impl ColorMode {
    const ALL: [Self; 2] = [Self::Light, Self::Dark];

    const fn as_str(self) -> &'static str {
        match self {
            Self::Light => "light",
            Self::Dark => "dark",
        }
    }
}

impl FromStr for ColorMode {
    type Err = ();

    fn from_str(value: &str) -> Result<Self, Self::Err> {
        Self::ALL
            .into_iter()
            .find(|mode| mode.as_str() == value)
            .ok_or(())
    }
}

/// A change to the preferences. A field left out keeps its stored value and
/// `null` clears it, so one client never overwrites a preference it does not
/// know.
#[derive(Deserialize, schemars::JsonSchema)]
#[serde(deny_unknown_fields)]
pub(in crate::http) struct PreferencesRequest {
    #[serde(default, deserialize_with = "present")]
    time_zone: Option<Option<String>>,
    #[serde(default, deserialize_with = "present")]
    language: Option<Option<String>>,
    #[serde(default, deserialize_with = "present")]
    color_mode: Option<Option<String>>,
    #[serde(default, deserialize_with = "present")]
    format_locale: Option<Option<String>>,
}

/// Tells a `null` field (`Some(None)`) from one left out (`None`).
fn present<'de, D: Deserializer<'de>>(deserializer: D) -> Result<Option<Option<String>>, D::Error> {
    Option::deserialize(deserializer).map(Some)
}

/// Checks each named preference, keeping absent and cleared ones as they are.
fn validated(
    value: Option<Option<String>>,
    validate: impl Fn(&str) -> Result<String, ApiError>,
) -> Result<Option<Option<String>>, ApiError> {
    value
        .map(|value| value.as_deref().map(&validate).transpose())
        .transpose()
}

pub(in crate::http) async fn update_preferences(
    State(state): State<AppState>,
    AuthenticatedPrincipal(user_id, token_id): AuthenticatedPrincipal,
    ActiveWorkspace(workspace_id): ActiveWorkspace,
    session: Option<Extension<AuthenticatedSession>>,
    ScopedRepository(repository): ScopedRepository,
    ApiJson(request): ApiJson<PreferencesRequest>,
) -> Result<Json<SessionResponse>, ApiError> {
    require_account_authority(&state, user_id, workspace_id, session.clone()).await?;
    let change = UserPreferencesChange {
        time_zone: validated(request.time_zone, validate_time_zone)?,
        language: validated(request.language, validate_language)?,
        color_mode: validated(request.color_mode, validate_color_mode)?,
        format_locale: validated(request.format_locale, validate_format_locale)?,
    };
    if change != UserPreferencesChange::default() {
        repository.update_user_preferences(user_id, &change).await?;
    }
    current_session(
        State(state),
        AuthenticatedPrincipal(user_id, token_id),
        ActiveWorkspace(workspace_id),
        session,
    )
    .await
}

/// Accepts canonical IANA names (including `UTC`) and returns the
/// database's canonical spelling so equivalent inputs store identically.
pub(in crate::http) fn validate_time_zone(zone: &str) -> Result<String, ApiError> {
    zone.parse::<chrono_tz::Tz>()
        .map(|zone| zone.name().to_owned())
        .map_err(|_| ApiError::invalid_input(format!("unknown IANA time zone: {zone}")))
}

/// A preference with a fixed set of codes.
trait Coded: Copy + FromStr + 'static {
    const ALL: &'static [Self];
    fn code(self) -> &'static str;
}

impl Coded for InterfaceLanguage {
    const ALL: &'static [Self] = &InterfaceLanguage::ALL;
    fn code(self) -> &'static str {
        self.as_str()
    }
}

impl Coded for ColorMode {
    const ALL: &'static [Self] = &ColorMode::ALL;
    fn code(self) -> &'static str {
        self.as_str()
    }
}

/// Accepts one of `T`'s codes, naming them all otherwise.
fn validate_code<T: Coded>(name: &str, value: &str) -> Result<String, ApiError> {
    value
        .parse::<T>()
        .map(|known| known.code().to_owned())
        .map_err(|_| {
            let codes: Vec<_> = T::ALL.iter().map(|known| known.code()).collect();
            ApiError::invalid_input(format!(
                "unknown {name}: {value}; expected one of {}",
                codes.join(", ")
            ))
        })
}

/// Accepts the codes of the languages the web app is translated into.
fn validate_language(language: &str) -> Result<String, ApiError> {
    validate_code::<InterfaceLanguage>("interface language", language)
}

fn validate_color_mode(mode: &str) -> Result<String, ApiError> {
    validate_code::<ColorMode>("color mode", mode)
}

/// Accepts a BCP 47 locale such as `pl-PL` or `en-gb` and returns its
/// canonical spelling. Clients format with it, so the server checks only its
/// shape and language, not which conventions it names.
pub(in crate::http) fn validate_format_locale(locale: &str) -> Result<String, ApiError> {
    attricat_lexicon::canonical_language(locale)
        .ok_or_else(|| ApiError::invalid_input(format!("unknown format locale: {locale}")))
}

#[cfg(test)]
mod tests {
    use super::{
        PreferencesRequest, validate_color_mode, validate_format_locale, validate_language,
        validate_time_zone,
    };

    #[test]
    fn time_zone_validation_accepts_iana_names_and_rejects_others() {
        assert_eq!(
            validate_time_zone("Europe/Warsaw").unwrap(),
            "Europe/Warsaw"
        );
        assert_eq!(validate_time_zone("UTC").unwrap(), "UTC");
        for invalid in ["", "Mars/Olympus", "+02:00", "europe warsaw"] {
            assert!(validate_time_zone(invalid).is_err(), "{invalid}");
        }
    }

    #[test]
    fn language_and_color_mode_accept_only_their_codes() {
        assert_eq!(validate_language("pl").unwrap(), "pl");
        assert_eq!(validate_color_mode("dark").unwrap(), "dark");
        for invalid in ["", "PL", "de", "pl-PL"] {
            assert!(validate_language(invalid).is_err(), "{invalid}");
        }
        for invalid in ["", "Dark", "system"] {
            assert!(validate_color_mode(invalid).is_err(), "{invalid}");
        }
    }

    #[test]
    fn format_locale_is_stored_in_its_canonical_spelling() {
        assert_eq!(validate_format_locale("pl-pl").unwrap(), "pl-PL");
        assert_eq!(validate_format_locale("en-GB").unwrap(), "en-GB");
        assert_eq!(validate_format_locale("de").unwrap(), "de");
        for invalid in ["", "polish", "pl_PL", "xx-YY", "en-GB; DROP"] {
            assert!(validate_format_locale(invalid).is_err(), "{invalid}");
        }
    }

    #[test]
    fn a_request_tells_cleared_preferences_from_ones_left_out() {
        let request: PreferencesRequest =
            serde_json::from_str(r#"{"language": null, "color_mode": "dark"}"#).unwrap();
        assert_eq!(request.time_zone, None);
        assert_eq!(request.language, Some(None));
        assert_eq!(request.color_mode, Some(Some("dark".to_owned())));
        assert_eq!(request.format_locale, None);
        assert!(serde_json::from_str::<PreferencesRequest>(r#"{"theme": "dark"}"#).is_err());
    }
}

//! Deployment settings the web app reads before it renders, without a session.

use std::str::FromStr;

use axum::{Json, extract::State};

use super::AppState;

/// A language the web app is translated into.
#[derive(Clone, Copy, Debug, Eq, PartialEq, serde::Serialize, schemars::JsonSchema)]
#[serde(rename_all = "lowercase")]
pub enum InterfaceLanguage {
    En,
    Pl,
}

impl InterfaceLanguage {
    pub const ALL: [Self; 2] = [Self::En, Self::Pl];

    pub const fn as_str(self) -> &'static str {
        match self {
            Self::En => "en",
            Self::Pl => "pl",
        }
    }
}

impl FromStr for InterfaceLanguage {
    type Err = ();

    fn from_str(value: &str) -> Result<Self, Self::Err> {
        Self::ALL
            .into_iter()
            .find(|language| language.as_str() == value)
            .ok_or(())
    }
}

/// Published to anyone who can reach the server: it holds nothing the
/// sign-in page would not show anyway.
#[derive(Clone, Debug, Default, serde::Serialize, schemars::JsonSchema)]
pub struct ClientConfig {
    /// `ATTRICAT_DEFAULT_LANGUAGE`: shown unless the person picked another.
    /// `null` leaves the choice to the browser language.
    pub default_language: Option<InterfaceLanguage>,
    /// Set by `ATTRICAT_SINGLE_WORKSPACE`: the sign-in identifier of the only
    /// workspace, which sign-in opens without asking for one.
    pub sign_in_workspace: Option<String>,
    /// Where the web app sends Grafana Faro telemetry; `null` keeps it off.
    pub faro: Option<FaroClientConfig>,
    /// `ATTRICAT_WEB_URL`: the web app's origin, which extensions build links
    /// from. The address a browser happens to use may be an internal one.
    pub web_url: Option<String>,
    /// `ATTRICAT_BILLING_URL`: where a workspace's billing is managed, with
    /// `{workspace_id}` standing for the workspace's ID. `null` offers no
    /// billing link.
    pub billing_url: Option<String>,
}

/// The deployment's Grafana Faro collector, set by `ATTRICAT_FARO_URL`.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct FaroConfig {
    pub url: String,
    /// `ATTRICAT_FARO_ENVIRONMENT`, such as `production` or `staging`.
    pub environment: Option<String>,
}

/// What the web app needs to report to Faro.
#[derive(Clone, Debug, serde::Serialize, schemars::JsonSchema)]
pub struct FaroClientConfig {
    pub url: String,
    pub environment: Option<String>,
    /// The release, so Faro can tell versions apart.
    pub version: &'static str,
}

impl From<FaroConfig> for FaroClientConfig {
    fn from(config: FaroConfig) -> Self {
        Self {
            url: config.url,
            environment: config.environment,
            version: env!("CARGO_PKG_VERSION"),
        }
    }
}

pub(super) async fn client_config(State(state): State<AppState>) -> Json<ClientConfig> {
    Json(state.client_config)
}

#[cfg(test)]
mod tests {
    use super::InterfaceLanguage;

    #[test]
    fn languages_parse_from_their_codes_only() {
        for language in InterfaceLanguage::ALL {
            assert_eq!(language.as_str().parse(), Ok(language));
        }
        assert!("PL".parse::<InterfaceLanguage>().is_err());
        assert!("de".parse::<InterfaceLanguage>().is_err());
    }
}

use std::{collections::HashMap, fmt, fs, io, path::PathBuf, str::FromStr};

use secrecy::SecretString;

use super::{
    ConfigError, DEFAULT_SECRETS_DIR, MAX_GLOBAL_POOL_CONNECTIONS, SECRET_VARIABLES,
    settings::SETTINGS,
};

/// The environment snapshot and secrets directory configuration is read from.
pub(super) struct Source {
    pub(super) vars: HashMap<String, String>,
    secrets_dir: PathBuf,
}

impl Source {
    pub(super) fn new(vars: HashMap<String, String>) -> Self {
        let secrets_dir = PathBuf::from(
            vars.get("ATTRICAT_SECRETS_DIR")
                .filter(|dir| !dir.is_empty())
                .map_or(DEFAULT_SECRETS_DIR, String::as_str),
        );
        Self { vars, secrets_dir }
    }

    /// An empty value counts as unset, so `.env` templates can list a
    /// setting without choosing a value.
    pub(super) fn var(&self, name: &str) -> Option<&str> {
        debug_assert!(
            SETTINGS.contains(&name)
                || SECRET_VARIABLES
                    .iter()
                    .any(|(variable, _)| *variable == name),
            "add {name} to SETTINGS and docs/configuration.md"
        );
        self.vars
            .get(name)
            .map(String::as_str)
            .filter(|value| !value.is_empty())
    }

    pub(super) fn owned(&self, name: &str) -> Option<String> {
        self.var(name).map(str::to_owned)
    }

    pub(super) fn reject_secret_variables(&self) -> Result<(), ConfigError> {
        for (variable, secret) in SECRET_VARIABLES {
            if self.var(variable).is_some() {
                return Err(format!(
                    "{variable} must not be set in the environment; provide it as the {secret} secret file in {} instead",
                    self.secrets_dir.display()
                )
                .into());
            }
        }
        Ok(())
    }

    /// Reads one secret file. A missing or empty file is an unset secret;
    /// trailing line breaks, which editors and `echo` add, are not part of
    /// the value.
    pub(super) fn secret(&self, name: &str) -> Result<Option<SecretString>, ConfigError> {
        let path = self.secrets_dir.join(name);
        match fs::read_to_string(&path) {
            Ok(value) => {
                let value = value.trim_end_matches(['\r', '\n']);
                Ok((!value.is_empty()).then(|| SecretString::from(value.to_owned())))
            }
            Err(error) if error.kind() == io::ErrorKind::NotFound => Ok(None),
            Err(error) => Err(format!(
                "cannot read the {name} secret at {}: {error}",
                path.display()
            )
            .into()),
        }
    }

    pub(super) fn required_secret(&self, name: &str) -> Result<SecretString, ConfigError> {
        self.secret(name)?.ok_or_else(|| {
            format!(
                "the {name} secret must be provided in {}",
                self.secrets_dir.display()
            )
            .into()
        })
    }

    pub(super) fn parsed<T: FromStr>(&self, name: &str, default: T) -> Result<T, ConfigError> {
        match self.var(name) {
            Some(value) => value
                .parse()
                .map_err(|_| format!("{name} has an invalid value").into()),
            None => Ok(default),
        }
    }

    pub(super) fn positive<T: FromStr + Default + PartialOrd>(
        &self,
        name: &str,
        default: T,
    ) -> Result<T, ConfigError> {
        match self.var(name) {
            Some(value) => value
                .parse()
                .ok()
                .filter(|value| *value > T::default())
                .ok_or_else(|| format!("{name} must be a positive integer").into()),
            None => Ok(default),
        }
    }

    pub(super) fn boolean(&self, name: &str, default: bool) -> Result<bool, ConfigError> {
        match self.var(name) {
            None => Ok(default),
            Some("true") => Ok(true),
            Some("false") => Ok(false),
            Some(_) => Err(format!("{name} must be `true` or `false`").into()),
        }
    }

    pub(super) fn pool_connections(&self, name: &str, default: u32) -> Result<u32, ConfigError> {
        self.bounded(name, default, MAX_GLOBAL_POOL_CONNECTIONS)
    }

    pub(super) fn bounded<T: FromStr + PartialOrd + From<u8> + fmt::Display + Copy>(
        &self,
        name: &str,
        default: T,
        maximum: T,
    ) -> Result<T, ConfigError> {
        match self.var(name) {
            Some(value) => value
                .parse::<T>()
                .ok()
                .filter(|value| (T::from(1)..=maximum).contains(value))
                .ok_or_else(|| format!("{name} must be an integer between 1 and {maximum}").into()),
            None => Ok(default),
        }
    }
}

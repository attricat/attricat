//! API tokens `acli login` saved, one per server, used whenever a command
//! names no other credential.

use std::{
    collections::BTreeMap,
    fs, io,
    path::{Path, PathBuf},
};

use chrono::{DateTime, Utc};
use serde::{Deserialize, Serialize};
use url::Url;
use uuid::Uuid;

use crate::error::CliError;
use crate::session::write_private_file;

const LABEL: &str = "credentials file";
/// Under the user's configuration directory.
const CREDENTIALS_DIRECTORY: &str = "attricat";
const CREDENTIALS_FILE_NAME: &str = "credentials.json";

#[derive(Default, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct Credentials {
    /// Keyed by the API URL the token was issued through.
    servers: BTreeMap<String, StoredLogin>,
}

#[derive(Clone, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct StoredLogin {
    pub(crate) token: String,
    pub(crate) token_id: Uuid,
    pub(crate) expires_at: DateTime<Utc>,
}

impl StoredLogin {
    pub(crate) fn is_expired(&self) -> bool {
        self.expires_at <= Utc::now()
    }
}

/// `$XDG_CONFIG_HOME/attricat/credentials.json`, or under `~/.config`.
pub(crate) fn default_credentials_path() -> Option<PathBuf> {
    let config = std::env::var_os("XDG_CONFIG_HOME")
        .map(PathBuf::from)
        .filter(|path| path.is_absolute())
        .or_else(|| std::env::var_os("HOME").map(|home| PathBuf::from(home).join(".config")))?;
    Some(
        config
            .join(CREDENTIALS_DIRECTORY)
            .join(CREDENTIALS_FILE_NAME),
    )
}

impl Credentials {
    pub(crate) fn load(path: &Path) -> Result<Self, CliError> {
        match fs::read_to_string(path) {
            Ok(source) => serde_json::from_str(&source).map_err(|error| {
                CliError::Input(format!("invalid {LABEL} {}: {error}", path.display()))
            }),
            Err(error) if error.kind() == io::ErrorKind::NotFound => Ok(Self::default()),
            Err(error) => Err(CliError::Input(format!(
                "cannot read {LABEL} {}: {error}",
                path.display()
            ))),
        }
    }

    pub(crate) fn save(&self, path: &Path) -> Result<(), CliError> {
        if let Some(parent) = path
            .parent()
            .filter(|parent| !parent.as_os_str().is_empty())
        {
            create_private_directory(parent)?;
        }
        let contents = serde_json::to_vec_pretty(self).map_err(|_| CliError::InvalidResponse)?;
        write_private_file(path, &contents, LABEL)
    }

    pub(crate) fn get(&self, server: &Url) -> Option<&StoredLogin> {
        self.servers.get(server.as_str())
    }

    pub(crate) fn insert(&mut self, server: &Url, login: StoredLogin) {
        self.servers.insert(server.as_str().to_owned(), login);
    }

    pub(crate) fn remove(&mut self, server: &Url) -> Option<StoredLogin> {
        self.servers.remove(server.as_str())
    }
}

fn create_private_directory(path: &Path) -> Result<(), CliError> {
    let mut builder = fs::DirBuilder::new();
    builder.recursive(true);
    #[cfg(unix)]
    {
        use std::os::unix::fs::DirBuilderExt;
        builder.mode(0o700);
    }
    builder
        .create(path)
        .map_err(|error| CliError::Input(format!("cannot create {}: {error}", path.display())))
}

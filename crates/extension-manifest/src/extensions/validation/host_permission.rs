//! Host permissions: their limits and the requests they allow.

use super::*;

impl HostPermission {
    /// Matches a concrete outbound HTTPS request against this immutable rule
    /// and, for a `host_from` rule, the origin `configuration` names.
    /// Redirects are never followed, so the URL checked here is the only
    /// network destination.
    pub fn allows_request(&self, url: &Url, method: &str, configuration: &Value) -> bool {
        if url.scheme() != "https"
            || url.username() != ""
            || url.password().is_some()
            || url.query().is_some()
            || url.fragment().is_some()
            || !self.methods.iter().any(|allowed| allowed == method)
        {
            return false;
        }
        let Some(host) = url.host_str() else {
            return false;
        };
        // Do not allow a server which decodes path escapes differently to turn
        // an allowlisted prefix into a traversal outside it.
        let path = url.path().to_ascii_lowercase();
        if path.contains("%2e") || path.contains("%2f") || path.contains("%5c") {
            return false;
        }
        if self.host_from.is_some() {
            let Some(port) = url.port_or_known_default() else {
                return false;
            };
            return self
                .destination(configuration)
                .ok()
                .flatten()
                .is_some_and(|destination| destination == destination_name(host, port))
                && self
                    .paths
                    .iter()
                    .any(|prefix| url.path().starts_with(prefix.trim_end_matches('*')));
        }
        self.matches.iter().any(|pattern| {
            let Ok(pattern_url) = Url::parse(pattern) else {
                return false;
            };
            let Some(pattern_host) = pattern_url.host_str() else {
                return false;
            };
            let wildcard = pattern_host.strip_prefix("*.");
            let host_matches = wildcard.map_or_else(
                || host.eq_ignore_ascii_case(pattern_host),
                |suffix| {
                    host.len() > suffix.len()
                        && host.ends_with(suffix)
                        && host.as_bytes()[host.len() - suffix.len() - 1] == b'.'
                },
            );
            host_matches
                && url.port_or_known_default() == pattern_url.port_or_known_default()
                && url
                    .path()
                    .starts_with(pattern_url.path().trim_end_matches('*'))
        })
    }

    /// Whether an administrator must approve this rule's exact destination
    /// before it is usable: a private or configured one.
    pub fn needs_approval(&self) -> bool {
        self.private_destinations || self.host_from.is_some()
    }

    /// The `host:port` an administrator approves for this rule: the origin
    /// `configuration` names for a `host_from` rule, or the single host of a
    /// private rule's patterns. `None` for a rule that needs no approval;
    /// an error when the configured origin is missing or unusable.
    pub fn destination(&self, configuration: &Value) -> Result<Option<String>, ManifestError> {
        if let Some(field) = &self.host_from {
            let origin = configuration
                .get(field)
                .and_then(Value::as_str)
                .ok_or_else(|| {
                    ManifestError::Invalid(format!(
                        "host permission '{}' needs an HTTPS origin in configuration field '{field}'",
                        self.id
                    ))
                })?;
            return configured_destination(origin, self.private_destinations)
                .map(Some)
                .map_err(|reason| {
                    ManifestError::Invalid(format!(
                        "configuration field '{field}' of host permission '{}' {reason}",
                        self.id
                    ))
                });
        }
        if !self.private_destinations {
            return Ok(None);
        }
        // Validation requires one exact host and port across the patterns.
        let pattern = self
            .matches
            .first()
            .and_then(|pattern| Url::parse(pattern).ok())
            .ok_or_else(|| ManifestError::Invalid("private rule has no pattern".into()))?;
        match (pattern.host_str(), pattern.port_or_known_default()) {
            (Some(host), Some(port)) => Ok(Some(destination_name(host, port))),
            _ => Err(ManifestError::Invalid("private rule has no host".into())),
        }
    }

    pub(in super::super) fn validate(&self) -> Result<(), ManifestError> {
        valid_id(&self.id, "host permission id")?;
        if self.matches.is_empty() == self.host_from.is_none()
            || self.host_from.is_none() != self.paths.is_empty()
        {
            return Err(ManifestError::Invalid(format!(
                "host permission '{}' needs either matches, or host_from with paths",
                self.id
            )));
        }
        if self.methods.is_empty()
            || self.max_request_bytes == 0
            || self.max_response_bytes == 0
            || self.timeout_ms == 0
            || self.max_request_bytes > MAX_HOST_REQUEST_BYTES
            || self.max_response_bytes > MAX_NETWORK_RESPONSE_BYTES
            || self.timeout_ms > MAX_HOST_TIMEOUT_MILLIS
            || self.max_transfer_bytes > MAX_HOST_TRANSFER_BYTES
        {
            return Err(ManifestError::Invalid(format!(
                "host permission '{}' has empty or unbounded rules",
                self.id
            )));
        }
        for pattern in &self.matches {
            validate_url_pattern(pattern, self.private_destinations)?;
        }
        if let Some(field) = &self.host_from {
            valid_id(field, "host_from")?;
            for path in &self.paths {
                validate_path_prefix(path)?;
            }
        }
        // An approval names one host and port, so a private rule's
        // patterns may not spread over several or use a wildcard.
        if self.private_destinations && self.host_from.is_none() {
            let destinations: HashSet<_> = self
                .matches
                .iter()
                .filter_map(|pattern| Url::parse(pattern).ok())
                .map(|url| {
                    (
                        url.host_str().map(str::to_owned),
                        url.port_or_known_default(),
                    )
                })
                .collect();
            if destinations.len() != 1
                || self.matches.iter().any(|pattern| pattern.contains("://*."))
            {
                return Err(ManifestError::Invalid(format!(
                    "private host permission '{}' must name one exact host and port",
                    self.id
                )));
            }
        }
        for method in &self.methods {
            if !matches!(
                method.as_str(),
                "GET" | "HEAD" | "POST" | "PUT" | "PATCH" | "DELETE"
            ) {
                return Err(ManifestError::Invalid(format!(
                    "host permission '{}' has unsupported method '{method}'",
                    self.id
                )));
            }
        }
        if let Some(rate_limit) = &self.rate_limit {
            rate_limit.validate(&self.id)?;
        }
        if self.response_headers.len() > MAX_RESPONSE_HEADERS {
            return Err(ManifestError::Invalid(format!(
                "host permission '{}' lists more than {MAX_RESPONSE_HEADERS} response headers",
                self.id
            )));
        }
        let mut headers = HashSet::new();
        for header in &self.response_headers {
            let valid = !header.is_empty()
                && header.len() <= 128
                && header
                    .bytes()
                    .all(|byte| byte.is_ascii_lowercase() || byte.is_ascii_digit() || byte == b'-');
            if !valid
                || FORBIDDEN_RESPONSE_HEADERS.contains(&header.as_str())
                || !headers.insert(header)
            {
                return Err(ManifestError::Invalid(format!(
                    "host permission '{}' has an invalid, duplicate or forbidden response header '{header}'",
                    self.id
                )));
            }
        }
        Ok(())
    }

    /// Whether `url` matches this rule apart from its query string, for
    /// rules that allow query strings.
    pub fn allows_request_with_query(
        &self,
        url: &Url,
        method: &str,
        configuration: &Value,
    ) -> bool {
        if url.query().is_none() {
            return self.allows_request(url, method, configuration);
        }
        if !self.allow_query {
            return false;
        }
        let mut bare = url.clone();
        bare.set_query(None);
        self.allows_request(&bare, method, configuration)
    }
}

/// `host:port` as approvals store it: the URL's host (lowercase, IPv6 in
/// brackets) and its port, default included.
fn destination_name(host: &str, port: u16) -> String {
    format!("{}:{port}", host.to_ascii_lowercase())
}

/// Checks an origin taken from configuration and returns its `host:port`.
/// Only an HTTPS origin without path, query or credentials is accepted, and
/// only a private rule may name localhost or a private address.
fn configured_destination(origin: &str, private: bool) -> Result<String, &'static str> {
    let url = Url::parse(origin).map_err(|_| "is not an HTTPS origin")?;
    if url.scheme() != "https"
        || url.username() != ""
        || url.password().is_some()
        || url.query().is_some()
        || url.fragment().is_some()
        || !matches!(url.path(), "" | "/")
    {
        return Err("must be an HTTPS origin without path, query or credentials");
    }
    let (Some(host), Some(port)) = (url.host(), url.port_or_known_default()) else {
        return Err("is not an HTTPS origin");
    };
    let allowed = match host {
        url::Host::Ipv4(ip) => destination_ip_allowed(IpAddr::V4(ip), private),
        url::Host::Ipv6(ip) => destination_ip_allowed(IpAddr::V6(ip), private),
        url::Host::Domain(name) => private || !name.eq_ignore_ascii_case("localhost"),
    };
    if !allowed {
        return Err("names an address this rule may not reach");
    }
    Ok(destination_name(url.host_str().unwrap_or_default(), port))
}

/// Whether a rule may name `ip` literally: a public address, or for a
/// private rule an approvable private one.
fn destination_ip_allowed(ip: IpAddr, private: bool) -> bool {
    is_public_destination(ip) || private && is_private_destination(ip)
}

fn validate_path_prefix(path: &str) -> Result<(), ManifestError> {
    if !path.starts_with('/')
        || !path.ends_with("/*")
        || path.contains("//")
        || path.contains(['?', '#', '@', '%', '\\'])
        || path[..path.len() - 1].contains('*')
    {
        return Err(ManifestError::Invalid(format!(
            "path '{path}' must be a query-free path prefix ending in /*"
        )));
    }
    Ok(())
}

pub(in super::super) fn validate_url_pattern(
    pattern: &str,
    private: bool,
) -> Result<(), ManifestError> {
    if pattern.contains(['?', '#', '@']) || !pattern.ends_with("/*") {
        return Err(ManifestError::Invalid(format!(
            "URL pattern '{pattern}' must be a query-free path prefix ending in /*"
        )));
    }
    let (scheme, rest) = pattern.split_once("://").ok_or_else(|| {
        ManifestError::Invalid(format!("URL pattern '{pattern}' needs an exact scheme"))
    })?;
    if scheme != "https" || rest.contains("//") {
        return Err(ManifestError::Invalid(format!(
            "URL pattern '{pattern}' has an unsafe scheme or path"
        )));
    }
    let (authority, path) = rest.split_once('/').ok_or_else(|| {
        ManifestError::Invalid(format!("URL pattern '{pattern}' needs a path prefix"))
    })?;
    if authority.is_empty() || path != "*" && !path.ends_with("/*") {
        return Err(ManifestError::Invalid(format!(
            "URL pattern '{pattern}' has an invalid path"
        )));
    }
    let host = authority
        .strip_prefix("*.")
        .unwrap_or(authority)
        .split(':')
        .next()
        .unwrap_or("");
    if host.is_empty()
        || host == "*"
        || authority.matches(':').count() > 1
        || (!private && host.eq_ignore_ascii_case("localhost"))
    {
        return Err(ManifestError::Invalid(format!(
            "URL pattern '{pattern}' has an invalid host or port"
        )));
    }
    if let Ok(ip) = host.parse::<IpAddr>()
        && !destination_ip_allowed(ip, private)
    {
        return Err(ManifestError::Invalid(format!(
            "URL pattern '{pattern}' targets an unsafe destination"
        )));
    }
    if !host.split('.').all(|part| {
        !part.is_empty() && part.bytes().all(|c| c.is_ascii_alphanumeric() || c == b'-')
    }) {
        return Err(ManifestError::Invalid(format!(
            "URL pattern '{pattern}' has an invalid host"
        )));
    }
    if let Some((_, port)) = authority.rsplit_once(':')
        && port.parse::<u16>().ok().filter(|p| *p > 0).is_none()
    {
        return Err(ManifestError::Invalid(format!(
            "URL pattern '{pattern}' has an invalid port"
        )));
    }
    Ok(())
}

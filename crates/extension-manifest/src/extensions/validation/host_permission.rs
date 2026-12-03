//! Host permissions: their limits and the requests they allow.

use super::*;

impl HostPermission {
    /// Matches a concrete outbound HTTPS request against this immutable rule.
    /// Redirects are never followed, so the URL checked here is the only
    /// network destination.
    pub fn allows_request(&self, url: &Url, method: &str) -> bool {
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

    pub(in super::super) fn validate(&self) -> Result<(), ManifestError> {
        valid_id(&self.id, "host permission id")?;
        if self.matches.is_empty()
            || self.methods.is_empty()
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
            validate_url_pattern(pattern)?;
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
    pub fn allows_request_with_query(&self, url: &Url, method: &str) -> bool {
        if url.query().is_none() {
            return self.allows_request(url, method);
        }
        if !self.allow_query {
            return false;
        }
        let mut bare = url.clone();
        bare.set_query(None);
        self.allows_request(&bare, method)
    }
}

pub(in super::super) fn validate_url_pattern(pattern: &str) -> Result<(), ManifestError> {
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
        || host.eq_ignore_ascii_case("localhost")
    {
        return Err(ManifestError::Invalid(format!(
            "URL pattern '{pattern}' has an invalid host or port"
        )));
    }
    if let Ok(ip) = host.parse::<IpAddr>()
        && !is_public_destination(ip)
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

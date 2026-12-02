//! Outbound network destinations: transfer URLs, development egress and pinned clients.

use super::*;

pub(super) fn transfer_url(raw: &str) -> Result<Url, String> {
    let url = Url::parse(raw).map_err(|_| "invalid HTTPS URL")?;
    if url.scheme() != "https"
        || url.query().is_some()
        || url.fragment().is_some()
        || url.username() != ""
        || url.password().is_some()
    {
        return Err("only query-free HTTPS destinations are allowed".into());
    }
    Ok(url)
}

pub(super) fn transfer_key_valid(key: &str) -> bool {
    !key.is_empty() && key.len() <= MAX_TRANSFER_KEY_BYTES && key.is_ascii()
}

pub(super) fn development_address(host: &str, port: u16) -> Option<std::net::SocketAddr> {
    DEVELOPMENT_EGRESS
        .get()?
        .resolve
        .iter()
        .find_map(|(pattern, address)| {
            let matches = match pattern.strip_prefix("*.") {
                Some(suffix) => host
                    .strip_suffix(suffix)
                    .is_some_and(|prefix| prefix.ends_with('.') && prefix.len() > 1),
                None => host.eq_ignore_ascii_case(pattern),
            };
            // An override keeps the requested port unless it names its own.
            matches.then(|| {
                let mut address = *address;
                if address.port() == 0 {
                    address.set_port(port);
                }
                address
            })
        })
}

/// Resolves an outbound destination within `timeout` and accepts it only when
/// every resolved address is public.
pub(super) async fn resolve_public_destination(
    host: &str,
    port: u16,
    timeout: Duration,
) -> Result<Vec<std::net::SocketAddr>, String> {
    if let Some(address) = development_address(host, port) {
        return Ok(vec![address]);
    }
    let addresses: Vec<std::net::SocketAddr> =
        tokio::time::timeout(timeout, tokio::net::lookup_host((host, port)))
            .await
            .map_err(|_| "destination DNS lookup timed out")?
            .map_err(|_| "destination DNS lookup failed")?
            .collect();
    if addresses.is_empty()
        || addresses.iter().any(|address| {
            !attricat_extension_manifest::extensions::is_public_destination(address.ip())
        })
    {
        return Err("destination resolves to an unsafe address".into());
    }
    Ok(addresses)
}

/// An HTTPS-only client pinned to the checked `addresses`, without redirects.
pub(super) fn pinned_client(
    host: &str,
    addresses: &[std::net::SocketAddr],
    timeout: Duration,
) -> Result<Client, String> {
    let mut builder = Client::builder()
        // Environment proxy settings would bypass the checked/pinned target
        // address and turn this broker into an SSRF proxy.
        .no_proxy()
        .redirect(Policy::none())
        .https_only(true)
        .resolve_to_addrs(host, addresses)
        .connect_timeout(timeout)
        .timeout(timeout);
    if let Some(egress) = DEVELOPMENT_EGRESS.get()
        && !egress.extra_root_certificates_pem.is_empty()
    {
        for certificate in
            reqwest::Certificate::from_pem_bundle(&egress.extra_root_certificates_pem)
                .map_err(|_| "development root certificate is invalid")?
        {
            builder = builder.add_root_certificate(certificate);
        }
    }
    builder
        .build()
        .map_err(|_| "network client unavailable".into())
}

use anyhow::{Context, Result, bail};
use rustls_pki_types::{CertificateDer, ServerName, UnixTime};
use std::time::Duration;
use ureq::config::Config;
use ureq::http::Uri;
use ureq::unversioned::resolver::{DefaultResolver, ResolvedSocketAddrs, Resolver};
use ureq::unversioned::transport::{DefaultConnector, NextTimeout};
use x509_parser::extensions::{GeneralName, ParsedExtension};
use x509_parser::oid_registry::OID_PKIX_ACCESS_DESCRIPTOR_CA_ISSUERS;
use yeda_core::fulltext::{public_host, public_ip};

const MAX_HOPS: usize = 3;
const MAX_CERT_BYTES: u64 = 16 << 10;

/// Completes a server's missing chain using its AIA URLs and verifies it for `host`.
pub fn verify_with_fetched_intermediates(leaf: &[u8], host: &str) -> Result<()> {
    let config = Config::builder().proxy(None).timeout_global(Some(Duration::from_secs(15))).max_redirects(0).build();
    let agent = ureq::Agent::with_parts(config, DefaultConnector::default(), PublicResolver::default());
    let now = UnixTime::now();
    let mut intermediates = Vec::with_capacity(MAX_HOPS);
    let mut next = leaf;
    for _ in 0..MAX_HOPS {
        let url = ca_issuers(next)?.context("the certificate names no issuer URL")?;
        let cert = fetch_certificate(&agent, url)?;
        intermediates.push(CertificateDer::from(cert));
        match verify(leaf, &intermediates, host, now) {
            Ok(()) => return Ok(()),
            Err(webpki::Error::UnknownIssuer) => next = intermediates.last().unwrap().as_ref(),
            Err(e) => bail!("{host}: {e:?}"),
        }
    }
    bail!("{host}: no trusted root within {MAX_HOPS} issuers")
}

fn verify(leaf: &[u8], chain: &[CertificateDer<'_>], host: &str, now: UnixTime) -> Result<(), webpki::Error> {
    let der = CertificateDer::from(leaf);
    let cert = webpki::EndEntityCert::try_from(&der)?;
    cert.verify_for_usage(webpki::ALL_VERIFICATION_ALGS, webpki_roots::TLS_SERVER_ROOTS, chain, now, webpki::KeyUsage::server_auth(), None, None)?;
    let name = ServerName::try_from(host).map_err(|_| webpki::Error::MalformedDnsIdentifier)?;
    cert.verify_is_valid_for_subject_name(&name)
}

fn ca_issuers(der: &[u8]) -> Result<Option<&str>> {
    let (_, cert) = x509_parser::parse_x509_certificate(der).map_err(|e| anyhow::anyhow!("not a DER certificate: {e}"))?;
    Ok(cert.extensions().iter().find_map(|ext| {
        let ParsedExtension::AuthorityInfoAccess(aia) = ext.parsed_extension() else { return None };
        aia.accessdescs.iter().find_map(|desc| {
            if desc.access_method == OID_PKIX_ACCESS_DESCRIPTOR_CA_ISSUERS && let GeneralName::URI(uri) = desc.access_location {
                Some(uri)
            } else {
                None
            }
        })
    }))
}

fn fetch_certificate(agent: &ureq::Agent, url: &str) -> Result<Vec<u8>> {
    let invalid = || anyhow::anyhow!("{url}: not a public http URL");
    let uri: Uri = url.parse().map_err(|_| invalid())?;
    if !matches!(uri.scheme_str(), Some("http" | "https")) || !uri.authority().is_some_and(|a| !a.as_str().contains('@') && public_host(a.as_str())) {
        return Err(invalid());
    }
    // AIA can use plain HTTP because the certificate's signature is verified against the chain.
    let mut resp = agent.get(uri).call()?;
    if !resp.status().is_success() {
        bail!("{url}: HTTP {}", resp.status());
    }
    Ok(resp.body_mut().with_config().limit(MAX_CERT_BYTES).read_to_vec()?)
}

#[derive(Debug, Default)]
struct PublicResolver(DefaultResolver);

impl Resolver for PublicResolver {
    fn resolve(&self, uri: &Uri, config: &Config, timeout: NextTimeout) -> Result<ResolvedSocketAddrs, ureq::Error> {
        let addrs = self.0.resolve(uri, config, timeout)?;
        // AIA URLs come from untrusted certificates. Check the addresses ureq will actually use.
        if addrs.iter().any(|addr| !public_ip(addr.ip())) {
            return Err(ureq::Error::HostNotFound);
        }
        Ok(addrs)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const LEAF: &[u8] = include_bytes!("../testdata/aia/ltu-leaf.der");
    const YE2: &[u8] = include_bytes!("../testdata/aia/ye2.der");
    const ROOT_YE: &[u8] = include_bytes!("../testdata/aia/root-ye.der");

    #[test]
    fn verifies_the_completed_ltu_chain_for_its_host() {
        let now = UnixTime::since_unix_epoch(Duration::from_secs(1793700000));
        let host = "www-frontiersin-org.proxy.lib.ltu.se";
        let chain = [YE2.into(), ROOT_YE.into()];
        assert_eq!(verify(LEAF, &chain, host, now), Ok(()));
        assert_eq!(verify(LEAF, &chain[..1], host, now), Err(webpki::Error::UnknownIssuer));
        assert!(matches!(verify(LEAF, &chain, "example.com", now), Err(webpki::Error::CertNotValidForName(_))));
    }

    #[test]
    fn reads_issuer_urls_from_the_ltu_chain() {
        assert_eq!(ca_issuers(LEAF).unwrap(), Some("http://ye2.i.lencr.org/"));
        assert_eq!(ca_issuers(YE2).unwrap(), Some("http://ye.i.lencr.org/"));
    }

    #[test]
    fn refuses_issuer_urls_that_are_not_public_http() {
        let agent = ureq::Agent::new_with_defaults();
        for url in ["http://127.0.0.1/x", "file:///etc/passwd", "https://user@example.com/"] {
            assert!(fetch_certificate(&agent, url).unwrap_err().to_string().contains("not a public http URL"));
        }
    }
}

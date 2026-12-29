//! Keeps image links written by an agent away from this computer and its network.

use reqwest::{
    Url,
    dns::{Addrs, Name, Resolve, Resolving},
    redirect::Policy,
};
use std::net::{IpAddr, Ipv4Addr, SocketAddr, ToSocketAddrs};

fn public(ip: IpAddr) -> bool {
    match ip {
        IpAddr::V4(ip) => {
            let [a, b, ..] = ip.octets();
            !(a == 0
                || a >= 224
                || (a == 100 && (64..128).contains(&b))
                || (a == 198 && (18..20).contains(&b))
                || ip.is_private()
                || ip.is_loopback()
                || ip.is_link_local())
        }
        IpAddr::V6(ip) => {
            let s = ip.segments();
            let embedded = |hi: u16, lo: u16| {
                public(Ipv4Addr::from((u32::from(hi) << 16) | u32::from(lo)).into())
            };
            match s {
                // NAT64 and 6to4 lead to the IPv4 address they contain.
                [0x64, 0xff9b, 0, 0, 0, 0, hi, lo] | [0x2002, hi, lo, ..] => embedded(hi, lo),
                // Global unicast only, which also rules out mapped IPv4 addresses.
                _ => s[0] & 0xe000 == 0x2000,
            }
        }
    }
}

/// Names are checked by `PublicDns`, but literal addresses never reach a resolver.
pub fn allowed(url: &Url) -> bool {
    let Some(host) = url.host_str() else {
        return false;
    };
    matches!(url.scheme(), "http" | "https")
        && host
            .trim_matches(['[', ']'])
            .parse::<IpAddr>()
            .map_or(true, public)
}

pub fn redirects() -> Policy {
    Policy::custom(|attempt| {
        if attempt.previous().len() > 5 || !allowed(attempt.url()) {
            attempt.stop()
        } else {
            attempt.follow()
        }
    })
}

pub struct PublicDns;

impl Resolve for PublicDns {
    fn resolve(&self, name: Name) -> Resolving {
        Box::pin(async move {
            // Blocks only the runtime of this one download.
            let found: Vec<SocketAddr> = (name.as_str(), 0)
                .to_socket_addrs()?
                .filter(|a| public(a.ip()))
                .collect();
            if found.is_empty() {
                return Err("no public address".into());
            }
            Ok(Box::new(found.into_iter()) as Addrs)
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn local_addresses_are_refused() {
        let ok = |s: &str| allowed(&Url::parse(s).unwrap());
        for url in [
            "http://127.0.0.1/a.png",
            "http://2130706433/a.png",
            "http://192.168.1.1/a.png",
            "http://169.254.169.254/",
            "http://100.64.0.1/",
            "http://[::1]/",
            "http://[::ffff:10.0.0.1]/",
            "http://[64:ff9b::a00:1]/",
            "http://[fd00::1]/",
            "file:///c:/a.png",
        ] {
            assert!(!ok(url), "{url}");
        }
        assert!(ok("https://93.184.216.34/a.png"));
        assert!(ok("https://[2606:4700::1111]/a.png"));
        assert!(ok("https://example.com/a.png"));
    }

    #[test]
    fn names_of_this_computer_are_refused() {
        let client = reqwest::blocking::Client::builder()
            .no_proxy()
            .dns_resolver(std::sync::Arc::new(PublicDns))
            .build()
            .unwrap();
        // A listener that would accept proves that the resolver is what refuses.
        let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
        let port = listener.local_addr().unwrap().port();
        listener.set_nonblocking(true).unwrap();
        assert!(client.get(format!("http://localhost:{port}/")).send().is_err());
        assert!(listener.accept().is_err());
    }
}

//! Web addresses as the CalDAV client and the feed fetcher handle them: reference resolution
//! (`QUrl::resolved`, RFC 3986 §5.2: `brulion-qurl` has no relative resolution), the site of a host
//! and where a password may travel (`client.cpp`, `feed.cpp`).

use brulion_qurl::Url;

/// `scheme://[user[:password]@]host[:port]` of `url` (percent-encoded, ACE host).
fn origin_of(url: &Url) -> String {
    let encoded = url.to_encoded();
    let Some(scheme_end) = encoded.find("://") else {
        return String::new();
    };
    let after = scheme_end + 3;
    let end = encoded[after..]
        .find(['/', '?', '#'])
        .map_or(encoded.len(), |p| after + p);
    encoded[..end].to_owned()
}

/// RFC 3986 §5.2.4: the "." and ".." segments of a path taken out.
fn remove_dot_segments(path: &str) -> String {
    let segments: Vec<&str> = path.split('/').collect();
    let last = segments.len() - 1;
    let mut out: Vec<&str> = Vec::new();
    for (i, segment) in segments.iter().enumerate() {
        match *segment {
            "." => {
                if i == last {
                    out.push("");
                }
            }
            ".." => {
                if out.len() > 1 {
                    out.pop();
                }
                if i == last {
                    out.push("");
                }
            }
            other => out.push(other),
        }
    }
    out.join("/")
}

/// `QUrl::resolved`: `reference` (an address, an absolute path or a relative one) read against
/// `base`.
pub fn resolve(base: &Url, reference: &str) -> Url {
    let r = Url::new(reference);
    if !r.scheme().is_empty() {
        return r;
    }
    let text = reference;
    let (before_fragment, fragment) = match text.find('#') {
        Some(at) => (&text[..at], Some(&text[at..])),
        None => (text, None),
    };
    let (path_part, query) = match before_fragment.find('?') {
        Some(at) => (&before_fragment[..at], Some(&before_fragment[at..])),
        None => (before_fragment, None),
    };
    if let Some(rest) = path_part.strip_prefix("//") {
        return Url::new(&format!(
            "{}://{rest}{}{}",
            base.scheme(),
            query.unwrap_or(""),
            fragment.unwrap_or("")
        ));
    }
    let origin = origin_of(base);
    let base_path = base.path_fully_encoded();
    let encoded = Url::new(path_part).path_fully_encoded();
    let (path, query) = if path_part.is_empty() {
        let base_query = base.to_encoded();
        let base_query = base_query
            .find('?')
            .map(|at| base_query[at..].split('#').next().unwrap_or("").to_owned())
            .unwrap_or_default();
        (base_path, query.map_or(base_query, str::to_owned))
    } else if path_part.starts_with('/') {
        (
            remove_dot_segments(&encoded),
            query.unwrap_or("").to_owned(),
        )
    } else {
        let merged = match base_path.rfind('/') {
            Some(at) => format!("{}{encoded}", &base_path[..=at]),
            None => format!("/{encoded}"),
        };
        (remove_dot_segments(&merged), query.unwrap_or("").to_owned())
    };
    Url::new(&format!("{origin}{path}{query}{}", fragment.unwrap_or("")))
}

/// `url` with user info removed (and fragment too when `drop_fragment`), keeping percent-encoding.
pub fn without_user_info(url: &Url, drop_fragment: bool) -> Url {
    let encoded = url.to_encoded();
    let text = if drop_fragment {
        encoded.split('#').next().unwrap_or("")
    } else {
        encoded.as_str()
    };
    let Some(scheme_end) = text.find("://") else {
        return Url::new(text);
    };
    let auth_start = scheme_end + 3;
    let auth_end = text[auth_start..]
        .find(['/', '?', '#'])
        .map_or(text.len(), |p| auth_start + p);
    match text[auth_start..auth_end].rfind('@') {
        Some(at) => Url::new(&format!(
            "{}{}",
            &text[..auth_start],
            &text[auth_start + at + 1..]
        )),
        None => Url::new(text),
    }
}

/// `path` with a "/" at its end.
pub fn with_slash(path: &str) -> String {
    if path.ends_with('/') {
        path.to_owned()
    } else {
        format!("{path}/")
    }
}

/// The registrable part of a host name: the last two labels, three when the second-to-last is a
/// short one of a country domain ("example.co.uk", "example.com.pl").
pub fn site_of(host: &str) -> String {
    let lower = brulion_util::unicode::to_lower(host);
    let labels: Vec<&str> = lower.split('.').filter(|l| !l.is_empty()).collect();
    if labels.len() <= 2 {
        return labels.join(".");
    }
    let last = labels[labels.len() - 1];
    let second = labels[labels.len() - 2];
    let keep = if brulion_util::strings::utf16_len(last) == 2
        && brulion_util::strings::utf16_len(second) <= 3
    {
        3
    } else {
        2
    };
    labels[labels.len() - keep..].join(".")
}

/// The port of `url`, the scheme's default when it names none.
fn port_of(url: &Url) -> i32 {
    if url.port() >= 0 {
        url.port()
    } else if url.scheme().eq_ignore_ascii_case("https") {
        443
    } else {
        80
    }
}

/// Credentials may go from `server` (the account's address) to `target`: the same scheme, host and
/// port, or https to another host of the same site (the last two labels of the name, three for
/// "co.uk"-like ones).
pub fn may_carry_credentials(server: &Url, target: &Url) -> bool {
    if !server.is_valid() || !target.is_valid() {
        return false;
    }
    let host = brulion_util::unicode::to_lower(&target.host());
    let server_host = brulion_util::unicode::to_lower(&server.host());
    if target.scheme() == server.scheme()
        && host == server_host
        && port_of(target) == port_of(server)
    {
        return true;
    }
    if target.scheme() != "https"
        || server.scheme() != "https"
        || port_of(target) != port_of(server)
    {
        return false;
    }
    let site = site_of(&server_host);
    site.contains('.') && (host == site || host.ends_with(&format!(".{site}")))
}

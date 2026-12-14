//! Who may call the API. It serves one person's activity to that person's own machine: a
//! request must come from this machine, be addressed to the server by a loopback name at its
//! port, and come from no web page of another origin. A page elsewhere reaches a loopback
//! server through the browser (DNS rebinding, a cross-site form), which sends that page's
//! `Host` and `Origin`.
//!
//! The guard reads the headers Rocket's parser shows it: a header whose value is not UTF-8 is
//! dropped before any guard runs, so it counts as not sent.

use activity_log_core::profile::Profile;
use rocket::{
    Request,
    http::{
        Method, Status,
        uri::{Absolute, Authority},
    },
    request::{FromRequest, Outcome},
};

#[cfg(test)]
mod tests;

/// The dashboard's dev server (`serve.options.port` in `dashboard/angular.json`), whose proxy
/// sends `/api` on with the browser's own `Host` and `Origin`.
pub(crate) const DEV_DASHBOARD_PORT: u16 = 3200;

/// The API that proxy sends to (`pnpm api:dev`, `dashboard/proxy.conf.mjs`).
pub(crate) const DEV_API_PORT: u16 = 3001;

/// The port an `http` authority without one names.
const HTTP_PORT: u16 = 80;

/// Every route checks the caller before decoding its payload or running the handler.
/// Rocket can peek at a body prefix for a form method override before routing.
pub(crate) struct LocalCaller;

/// Why a request is refused.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Refusal {
    /// Not sent from this machine.
    Peer,
    /// Not addressed to this server by a loopback name at its port.
    Host,
    /// Sent by a page of another origin, or with an `Origin` no browser writes.
    Origin,
    /// A change without an `Origin` that the browser says another site asked for.
    CrossSite,
}

impl Refusal {
    pub(crate) fn message(self) -> &'static str {
        match self {
            Refusal::Peer => "This server only answers requests from this computer",
            Refusal::Host => "This server only answers requests addressed to it as localhost",
            Refusal::Origin => "This server does not answer pages of another origin",
            Refusal::CrossSite => "This server takes no change another site asks for",
        }
    }
}

#[rocket::async_trait]
impl<'r> FromRequest<'r> for LocalCaller {
    type Error = Refusal;

    async fn from_request(request: &'r Request<'_>) -> Outcome<Self, Self::Error> {
        match check(request) {
            Ok(()) => Outcome::Success(LocalCaller),
            Err(refusal) => {
                // The catcher answers a refusal; this is where it reads the reason.
                request.local_cache(|| Some(refusal));
                Outcome::Error((Status::Forbidden, refusal))
            }
        }
    }
}

/// Why the guard refused `request`, if it did.
pub(crate) fn refusal_of(request: &Request<'_>) -> Option<Refusal> {
    *request.local_cache(|| None::<Refusal>)
}

fn check(request: &Request<'_>) -> Result<(), Refusal> {
    // The socket's peer, never a header that names one.
    if !request.remote().is_some_and(|peer| peer.ip().is_loopback()) {
        return Err(Refusal::Peer);
    }

    let headers = request.headers();
    let addressed = sole(headers.get("Host"))
        .ok()
        .flatten()
        .and_then(Endpoint::of_host)
        .ok_or(Refusal::Host)?;
    let server = request.rocket();
    let profile = server
        .state::<Profile>()
        .copied()
        .unwrap_or(Profile::Installed);
    if !addressed.reaches(profile, server.config().port) {
        return Err(Refusal::Host);
    }
    // What Rocket itself takes the request to be for: the same header on HTTP/1, `:authority`
    // on HTTP/2, where a request without a `Host` header is refused above.
    let routed = request
        .host()
        .and_then(|host| Endpoint::of(host.domain().as_str(), host.port()));
    if routed != Some(addressed) {
        return Err(Refusal::Host);
    }

    match sole(headers.get("Origin")).map_err(|Repeated| Refusal::Origin)? {
        Some(origin) if Endpoint::of_origin(origin) == Some(addressed) => Ok(()),
        Some(_) => Err(Refusal::Origin),
        // A program on this machine sends no `Origin`. A browser sends one with every change,
        // and says in `Sec-Fetch-Site` where a request came from.
        None if changes(request.method()) && headers.get("Sec-Fetch-Site").any(other_site) => {
            Err(Refusal::CrossSite)
        }
        None => Ok(()),
    }
}

/// A header sent more than once.
struct Repeated;

/// A header's one value, or none without the header.
fn sole<'a>(mut values: impl Iterator<Item = &'a str>) -> Result<Option<&'a str>, Repeated> {
    let first = values.next();
    match values.next() {
        None => Ok(first),
        Some(_) => Err(Repeated),
    }
}

/// The method Rocket routes by, after a form's `_method` field replaced a `POST`.
fn changes(method: Method) -> bool {
    !matches!(method, Method::Get | Method::Head)
}

fn other_site(site: &str) -> bool {
    !matches!(site, "same-origin" | "none")
}

/// The dashboard port a request may also be addressed to: the dev server's, at its dev API.
fn dev_dashboard_port(profile: Profile, api_port: u16) -> Option<u16> {
    (profile == Profile::Dev && api_port == DEV_API_PORT).then_some(DEV_DASHBOARD_PORT)
}

/// A name of this machine.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Loopback {
    Localhost,
    V4,
    V6,
}

impl Loopback {
    const ALL: [Loopback; 3] = [Loopback::Localhost, Loopback::V4, Loopback::V6];

    /// As a browser writes it in an origin.
    fn as_str(self) -> &'static str {
        match self {
            Loopback::Localhost => "localhost",
            Loopback::V4 => "127.0.0.1",
            Loopback::V6 => "[::1]",
        }
    }

    fn named(host: &str) -> Option<Loopback> {
        Loopback::ALL
            .into_iter()
            .find(|name| host.eq_ignore_ascii_case(name.as_str()))
    }
}

/// A loopback name and a port: what a `Host` and an `Origin` are compared as. Rocket's own
/// equality of authorities tells `LOCALHOST` from `localhost` and no port from port 80.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
struct Endpoint {
    name: Loopback,
    port: u16,
}

impl Endpoint {
    fn of(host: &str, port: Option<u16>) -> Option<Endpoint> {
        Some(Endpoint {
            name: Loopback::named(host)?,
            port: port.unwrap_or(HTTP_PORT),
        })
    }

    /// A `Host` header's value: an authority and nothing else, written as it reads back. The
    /// parser alone takes a user name, an empty port (`localhost:`) and a port's leading zeros.
    fn of_host(raw: &str) -> Option<Endpoint> {
        let authority = Authority::parse(raw).ok()?;
        let canonical =
            authority.user_info().is_none() && authority.to_string().eq_ignore_ascii_case(raw);
        canonical
            .then(|| Endpoint::of(authority.host(), authority.port()))
            .flatten()
    }

    /// An `Origin` header's value. A browser writes an origin in one way only (`origin`), so a
    /// value that parses to this endpoint but is written otherwise (another scheme, a user
    /// name, a path, a query, capitals, `:80`) is no browser's.
    fn of_origin(raw: &str) -> Option<Endpoint> {
        let origin = Absolute::parse(raw).ok()?;
        let authority = origin.authority()?;
        let endpoint = Endpoint::of(authority.host(), authority.port())?;
        (endpoint.origin() == raw).then_some(endpoint)
    }

    /// This endpoint's pages' origin, as a browser serializes it.
    fn origin(self) -> String {
        let name = self.name.as_str();
        match self.port {
            HTTP_PORT => format!("http://{name}"),
            port => format!("http://{name}:{port}"),
        }
    }

    /// Whether a request for this endpoint is one for the server at `api_port`.
    fn reaches(self, profile: Profile, api_port: u16) -> bool {
        self.port == api_port || dev_dashboard_port(profile, api_port) == Some(self.port)
    }
}

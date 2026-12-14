//! What the API's tests share: the server as `build_rocket` makes it, and a request as a
//! program on this machine sends it. A local request reaches no socket, so it has no peer and
//! no `Host` until a test gives it one; nothing fills them in for it.

use std::net::{IpAddr, Ipv4Addr, SocketAddr};

use activity_log_core::{profile::Profile, runtime::Host};
use rocket::{
    Build, Rocket,
    http::{Header, uri},
    local::asynchronous::LocalRequest,
};

use crate::{build_rocket_with, listener};

/// The port the tests' server is configured for; a local client binds none.
pub(crate) const API_PORT: u16 = 3000;

/// A caller on this machine.
pub(crate) const LOOPBACK: SocketAddr = SocketAddr::new(IpAddr::V4(Ipv4Addr::LOCALHOST), 49152);

/// Held by a test that reads or clears the diagnostic log, which every test shares.
pub(crate) static LOGS: tokio::sync::Mutex<()> = tokio::sync::Mutex::const_new(());

/// The installed server on `API_PORT`, without its startup collection.
pub(crate) fn served(host: Host) -> Rocket<Build> {
    served_as(host, Profile::Installed, API_PORT)
}

pub(crate) fn served_as(host: Host, profile: Profile, port: u16) -> Rocket<Build> {
    build_rocket_with(host, profile, false).configure(listener(port))
}

/// `request` as a program on this machine sends it to the tests' server.
pub(crate) fn local(request: LocalRequest<'_>) -> LocalRequest<'_> {
    addressed(request, &format!("localhost:{API_PORT}")).remote(LOOPBACK)
}

/// `request` with `host` as its one `Host` header, and as `Request::host` where Rocket parses
/// it: on a socket Rocket reads both from the same header.
pub(crate) fn addressed<'c>(mut request: LocalRequest<'c>, host: &str) -> LocalRequest<'c> {
    if let Ok(parsed) = uri::Host::parse_owned(host.to_string()) {
        request.inner_mut().set_host(parsed);
    }
    request.header(Header::new("Host", host.to_string()))
}

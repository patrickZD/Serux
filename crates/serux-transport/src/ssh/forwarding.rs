//! Channels a server may try to open towards the client (T34, F-SSH-06).
//!
//! Serux asks for one session channel with a PTY and a shell, and nothing else:
//! no agent forwarding, no X11, no port or socket forwarding. `russh` accepts
//! every server-opened channel type by default, so each one is refused here
//! with `AdministrativelyProhibited`, the code OpenSSH uses for "forbidden by
//! policy". A refusal leaves the connection and the shell untouched.
//!
//! `should_accept_unknown_server_channel` already answers no for types the
//! library does not know, so a channel type added later is refused by default.

use russh::client::ChannelOpenHandle;
use russh::ChannelOpenFailure;

/// Refuse a channel the server opened. Nothing about the request (address,
/// socket path, originator) is kept: it can identify a customer's network.
pub(super) async fn refuse(reply: ChannelOpenHandle) {
    reply
        .reject(ChannelOpenFailure::AdministrativelyProhibited)
        .await;
}

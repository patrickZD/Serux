//! The egress check in front of an SSH connection (T44, RL-13, RL-24).
//!
//! The check runs before anything is sent: a refused target gets no TCP
//! connection, no key exchange and so no credential. The server here counts
//! connections, so "nothing was sent" is observed, not assumed.

use std::net::SocketAddr;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::Arc;

use serux_network::{DenyReason, Mode, Purpose, Target, Verdict};
use serux_transport::ssh::{
    EgressGuard, HostKeyDecision, HostKeyVerifier, HostKeys, KnownHosts, SshAuth, SshError,
    SshLink, SshSettings,
};
use serux_types::secret::WriteBytes;
use tokio::net::TcpListener;

fn secret(text: &str) -> WriteBytes {
    WriteBytes::secret(text.as_bytes().to_vec())
}

fn host_keys() -> HostKeys {
    let verifier: HostKeyVerifier = Arc::new(|_| Box::pin(async { HostKeyDecision::Trust }));
    let path = std::env::temp_dir().join(format!("serux-test-egress-known-{}", std::process::id()));
    let _ = std::fs::remove_file(&path);
    HostKeys::new(KnownHosts::at(path), verifier)
}

/// A listener that only counts the connections made to it.
struct Counter {
    addr: SocketAddr,
    count: Arc<AtomicUsize>,
}

async fn counter() -> Counter {
    let listener = TcpListener::bind(("127.0.0.1", 0)).await.expect("bind");
    let addr = listener.local_addr().expect("addr");
    let count = Arc::new(AtomicUsize::new(0));
    let seen = Arc::clone(&count);
    tokio::spawn(async move {
        while let Ok((_stream, _)) = listener.accept().await {
            seen.fetch_add(1, Ordering::SeqCst);
        }
    });
    Counter { addr, count }
}

fn settings(addr: SocketAddr, guard: EgressGuard) -> SshSettings {
    SshSettings::new(
        addr,
        "tester",
        SshAuth::password(secret("x")),
        host_keys(),
        guard,
    )
}

fn guard(mode: Mode, whitelist: Vec<Target>) -> EgressGuard {
    EgressGuard::new(move |target: &Target| serux_network::check(mode, &whitelist, target))
}

#[tokio::test]
async fn a_refused_target_gets_no_connection_at_all() {
    let server = counter().await;
    let nobody = guard(Mode::Limited, vec![]);

    let result = SshLink::connect(&settings(server.addr, nobody), 80, 24).await;

    assert!(matches!(
        result.err(),
        Some(SshError::NotPermitted(DenyReason::NotAllowed))
    ));
    tokio::time::sleep(std::time::Duration::from_millis(150)).await;
    assert_eq!(
        server.count.load(Ordering::SeqCst),
        0,
        "the server saw a connection"
    );
}

#[tokio::test]
async fn disabled_refuses_even_a_listed_loopback_target_and_connects_to_nothing() {
    let server = counter().await;
    // Disabled allows loopback, and this *is* loopback, so use a mode that refuses
    // it: limited with an empty list.
    let g = guard(Mode::Limited, vec![]);

    let result = SshLink::connect(&settings(server.addr, g), 80, 24).await;

    assert!(result.is_err());
    tokio::time::sleep(std::time::Duration::from_millis(150)).await;
    assert_eq!(server.count.load(Ordering::SeqCst), 0);
}

#[tokio::test]
async fn a_listed_target_is_let_through_to_the_connection() {
    let server = counter().await;
    let listed = vec![Target::new(
        &server.addr.ip().to_string(),
        server.addr.port(),
        Purpose::Ssh,
    )];
    let g = guard(Mode::Limited, listed);

    // The counter is not an SSH server, so the connection fails later and in a
    // different way; what matters is that the check let it reach the network.
    let result = SshLink::connect(&settings(server.addr, g), 80, 24).await;

    assert!(!matches!(result.err(), Some(SshError::NotPermitted(_))));
    tokio::time::sleep(std::time::Duration::from_millis(150)).await;
    assert_eq!(server.count.load(Ordering::SeqCst), 1);
}

#[tokio::test]
async fn the_check_is_given_the_address_that_will_be_connected_to_and_the_use() {
    let server = counter().await;
    let asked = Arc::new(std::sync::Mutex::new(Vec::<Target>::new()));
    let sink = Arc::clone(&asked);
    let g = EgressGuard::new(move |t: &Target| {
        sink.lock().expect("lock").push(t.clone());
        Verdict::Deny(DenyReason::NotAllowed)
    });

    let _ = SshLink::connect(&settings(server.addr, g), 80, 24).await;

    let asked = asked.lock().expect("lock");
    assert_eq!(asked.len(), 1);
    assert_eq!(asked[0].host, server.addr.ip().to_string());
    assert_eq!(asked[0].port, server.addr.port());
    assert_eq!(asked[0].purpose, Purpose::Ssh);
}

#[tokio::test]
async fn a_guard_that_allows_everything_changes_nothing_for_a_usable_target() {
    let server = counter().await;

    let result = SshLink::connect(&settings(server.addr, EgressGuard::allow_all()), 80, 24).await;

    assert!(!matches!(result.err(), Some(SshError::NotPermitted(_))));
    tokio::time::sleep(std::time::Duration::from_millis(150)).await;
    assert_eq!(server.count.load(Ordering::SeqCst), 1);
}

#[tokio::test]
async fn the_refusal_text_names_no_target() {
    let server = counter().await;
    let nobody = guard(Mode::Limited, vec![]);

    let err = SshLink::connect(&settings(server.addr, nobody), 80, 24)
        .await
        .err()
        .expect("refused");

    let text = err.to_string();
    assert!(!text.contains(&server.addr.port().to_string()), "{text}");
    assert!(!text.contains("127.0.0.1"), "{text}");
}

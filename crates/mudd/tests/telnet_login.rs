//! The M1-22 Definition of Done: a real telnet client driven end-to-end
//! through `mudd`'s boot → gateway → World loop → session FSM → command
//! pipeline, plus a concurrent two-tenant boot proving per-tenant isolation.
#![allow(clippy::expect_used, clippy::panic)] // integration-test crates are not compiled with cfg(test), so clippy.toml allow-{expect,panic}-in-tests do not cover their helpers; both are permitted in tests per policy

use mud_core::TenantTag;
use mud_net::{Burst, SustainedRate};
use mudd::{LogFormat, ServerConfig, TenantEntry};
use tempfile::TempDir;
use tokio::net::TcpStream;

mod common;

use common::{ClientReader, single_tenant_config, write_tenant};

/// Drives one telnet session from a fresh connection all the way to a
/// working in-world `look` command.
async fn login_and_enter_world(client: &mut ClientReader) {
    let greeting = client.read_until(b"lists commands.").await;
    // §2.8.2 line discipline: the banner and instructions arrive as one
    // CRLF-terminated block, no longer glued into a single line.
    let merged_greeting = b"Welcome to Testville.\r\nType 'login";
    assert!(
        greeting
            .windows(merged_greeting.len())
            .any(|w| w == merged_greeting),
        "banner and instructions must share one CRLF-terminated block, got {greeting:?}"
    );

    client.write_line("register alice").await;
    let to_password = client.read_until(b"Password:").await;
    assert!(
        to_password.windows(3).any(|w| w == [255, 251, 1]),
        "IAC WILL ECHO must precede the password prompt, got {to_password:?}"
    );

    client.write_line("hunter2!").await;
    let to_confirm = client.read_until(b"Confirm password:").await;
    assert!(
        !to_confirm.windows(3).any(|w| w == [255, 252, 1]),
        "echo must stay suppressed across the confirm prompt, got {to_confirm:?}"
    );

    client.write_line("hunter2!").await;
    let after_secret = client.read_until(b"You have no characters yet.").await;
    assert!(
        after_secret.windows(3).any(|w| w == [255, 252, 1]),
        "IAC WONT ECHO must follow the final password line, got {after_secret:?}"
    );

    client.write_line("new Hero").await;
    let entered = client
        .read_until(b"Welcome. You are now in the world.\r\n")
        .await;
    // One input line, one block: creation confirmation and world entry
    // coalesce into a single CRLF-terminated block (design §Architecture 2).
    let merged_entry = b"Created Hero.\r\nWelcome. You are now in the world.\r\n";
    assert!(
        entered
            .windows(merged_entry.len())
            .any(|w| w == merged_entry),
        "creation confirmation and world entry must coalesce into one block, got {entered:?}"
    );
}

#[tokio::test]
async fn a_full_register_create_enter_flow_over_telnet() {
    let tenant_dir = TempDir::new().expect("temp dir");
    write_tenant(tenant_dir.path());

    let (addrs, _tasks) = mudd::boot(single_tenant_config(tenant_dir.path()))
        .await
        .expect("boot must succeed");
    let addr = *addrs.first().expect("one bound address");

    let stream = TcpStream::connect(addr).await.expect("client must connect");
    let mut client = ClientReader::new(stream);
    login_and_enter_world(&mut client).await;

    client.write_line("look").await;
    let look_reply = client.read_until(b"A test square.").await;
    // M1-26: the look reply opens with a blank line, then the room title
    // wrapped in bold SGR (the gateway renders at ansi16).
    let framed_title = b"\r\n\x1b[1mTown Square\x1b[0m\r\nA test square.";
    assert!(
        look_reply
            .windows(framed_title.len())
            .any(|w| w == framed_title),
        "look reply must open with a blank line and a bold title, got {look_reply:?}"
    );
}

#[tokio::test]
async fn two_tenants_serve_independent_logins_at_once() {
    let tenant_a = TempDir::new().expect("temp dir a");
    let tenant_b = TempDir::new().expect("temp dir b");
    write_tenant(tenant_a.path());
    write_tenant(tenant_b.path());

    let config = ServerConfig {
        rate: SustainedRate::DEFAULT,
        burst: Burst::DEFAULT,
        tenants: vec![
            TenantEntry {
                dir: tenant_a.path().to_path_buf(),
                listen: "127.0.0.1:0".parse().expect("addr"),
                tag: TenantTag::new(1).expect("tag 1 is in range"),
            },
            TenantEntry {
                dir: tenant_b.path().to_path_buf(),
                listen: "127.0.0.1:0".parse().expect("addr"),
                tag: TenantTag::new(2).expect("tag 2 is in range"),
            },
        ],
        log_format: LogFormat::default(),
    };

    let (addrs, _tasks) = mudd::boot(config).await.expect("boot must succeed");
    assert_eq!(addrs.len(), 2, "both tenants must bind a distinct address");

    let addr_a = *addrs.first().expect("tenant a bound an address");
    let addr_b = *addrs.get(1).expect("tenant b bound an address");
    let stream_a = TcpStream::connect(addr_a).await.expect("client a connects");
    let stream_b = TcpStream::connect(addr_b).await.expect("client b connects");
    let mut client_a = ClientReader::new(stream_a);
    let mut client_b = ClientReader::new(stream_b);

    // Same username on both tenants: per-tenant DB isolation means no
    // cross-tenant collision (SPEC §2.5.1.4).
    tokio::join!(
        login_and_enter_world(&mut client_a),
        login_and_enter_world(&mut client_b),
    );
}

#[tokio::test]
async fn login_masks_the_password_like_registration() {
    let tenant_dir = TempDir::new().expect("temp dir");
    write_tenant(tenant_dir.path());

    let (addrs, _tasks) = mudd::boot(single_tenant_config(tenant_dir.path()))
        .await
        .expect("boot must succeed");
    let addr = *addrs.first().expect("one bound address");

    // First connection registers alice and creates the puppet Hero.
    let stream = TcpStream::connect(addr).await.expect("client must connect");
    let mut client = ClientReader::new(stream);
    login_and_enter_world(&mut client).await;
    client.write_line("quit").await;
    drop(client);

    // Second connection logs in; the password prompt must be masked too.
    let stream = TcpStream::connect(addr)
        .await
        .expect("client must reconnect");
    let mut client = ClientReader::new(stream);
    client.read_until(b"Welcome to Testville.").await;

    client.write_line("login alice").await;
    let to_password = client.read_until(b"Password:").await;
    assert!(
        to_password.windows(3).any(|w| w == [255, 251, 1]),
        "IAC WILL ECHO must precede the login password prompt, got {to_password:?}"
    );

    client.write_line("hunter2!").await;
    // The first post-auth output is the puppet list naming Hero; the echo
    // release must have been written by then.
    let after_secret = client.read_until(b"Hero").await;
    assert!(
        after_secret.windows(3).any(|w| w == [255, 252, 1]),
        "IAC WONT ECHO must follow the password line, got {after_secret:?}"
    );
}

#[tokio::test]
async fn pipelined_login_attempts_are_rate_limited() {
    let tenant_dir = TempDir::new().expect("temp dir");
    write_tenant(tenant_dir.path());

    let (addrs, _tasks) = mudd::boot(single_tenant_config(tenant_dir.path()))
        .await
        .expect("boot must succeed");
    let addr = *addrs.first().expect("one bound address");

    // Registering alice spends 1 of 127.0.0.1's 5 attempts per minute.
    let stream = TcpStream::connect(addr).await.expect("client must connect");
    let mut client = ClientReader::new(stream);
    login_and_enter_world(&mut client).await;
    client.write_line("quit").await;
    drop(client);

    let stream = TcpStream::connect(addr)
        .await
        .expect("client must reconnect");
    let mut client = ClientReader::new(stream);
    client.read_until(b"lists commands.").await;

    // Username and password in one write: the limit must hold even though
    // the password arrives before the gateway hears that echo is suppressed.
    for _ in 0..4 {
        client.write_line("login alice\r\nwrong").await;
        client.read_until(b"Login failed.").await;
    }
    client.write_line("login alice\r\nwrong").await;
    client
        .read_until(b"Too many login attempts. Try again later.")
        .await;
}

#[tokio::test]
async fn typed_ahead_login_lines_are_replayed_after_each_effect() {
    let tenant_dir = TempDir::new().expect("temp dir");
    write_tenant(tenant_dir.path());

    let (addrs, _tasks) = mudd::boot(single_tenant_config(tenant_dir.path()))
        .await
        .expect("boot must succeed");
    let addr = *addrs.first().expect("one bound address");

    let stream = TcpStream::connect(addr).await.expect("client must connect");
    let mut client = ClientReader::new(stream);
    login_and_enter_world(&mut client).await;
    client.write_line("quit").await;
    drop(client);

    // A MUD client's autologin sends everything in one burst: the puppet
    // choice and the first command arrive while authentication and entry
    // are still in flight, and must not be lost.
    let stream = TcpStream::connect(addr)
        .await
        .expect("client must reconnect");
    let mut client = ClientReader::new(stream);
    client.read_until(b"lists commands.").await;
    client
        .write_line("login alice\r\nhunter2!\r\nplay Hero\r\nlook")
        .await;
    client.read_until(b"A test square.").await;
}

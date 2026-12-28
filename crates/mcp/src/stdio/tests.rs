//! The server on a pipe in memory. The gallery's tests run it on the real
//! standard input and output.
use super::*;
use crate::{HostKind, ToolHost, ToolOptions};
use pert_ui::prelude::*;
use serde_json::json;
use tokio::io::{AsyncBufReadExt, AsyncWriteExt, BufReader, DuplexStream, duplex, split};

type Checked<T = ()> = Result<T, Box<dyn std::error::Error>>;

fn host() -> Result<(Runtime, ToolHost), RuntimeError> {
    let mut ui = Runtime::with_fonts(FontSource::fixed(
        FontData::from_static(pert_ui_noto::SANS),
        FontData::from_static(pert_ui_noto::SANS_MONO),
    )?);
    let root = ui.mount_tree(Element::new("title", Label::new("Test")))?;
    let host = ToolHost::attach(&ui, &root, ToolOptions::new("Test", HostKind::Headless))?;
    Ok((ui, host))
}

async fn send(client: &mut BufReader<DuplexStream>, message: Value) -> Checked {
    client.write_all(format!("{message}\n").as_bytes()).await?;
    Ok(())
}

async fn receive(
    client: &mut BufReader<DuplexStream>,
) -> Result<Value, Box<dyn std::error::Error>> {
    let mut line = String::new();
    client.read_line(&mut line).await?;
    Ok(serde_json::from_str(&line)?)
}

async fn initialize(client: &mut BufReader<DuplexStream>) -> Checked {
    let params = json!({
        "protocolVersion": "2025-06-18",
        "capabilities": {},
        "clientInfo": { "name": "test", "version": "0" },
    });
    let hello = json!({ "jsonrpc": "2.0", "id": 0, "method": "initialize", "params": params });
    send(client, hello).await?;
    assert_eq!(
        receive(client).await?["result"]["serverInfo"]["title"],
        "Test"
    );
    send(
        client,
        json!({ "jsonrpc": "2.0", "method": "notifications/initialized" }),
    )
    .await
}

fn on_a_runtime(test: impl Future<Output = Checked>) -> Checked {
    let runtime = tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .build()?;
    runtime.block_on(test)
}

/// The application ends while its client is connected and waits for an answer.
#[test]
fn the_server_ends_with_the_application() -> Checked {
    let (_ui, host) = host()?;
    let session = host.client().open_session(ToolGrants::new())?;
    on_a_runtime(async {
        let (near, far) = duplex(4096);
        let mut client = BufReader::new(near);
        let talk = async {
            initialize(&mut client).await?;
            let call = json!({ "name": "ui_info", "arguments": {} });
            let call = json!({ "jsonrpc": "2.0", "id": 1, "method": "tools/call", "params": call });
            send(&mut client, call).await?;
            tokio::time::sleep(std::time::Duration::from_millis(20)).await;
            drop(host);
            Checked::Ok(())
        };
        let (served, talked) = tokio::join!(serve_on(session, "Test", split(far)), talk);
        talked?;
        assert_eq!(served, Ok(()));
        Ok(())
    })
}

#[test]
fn a_client_that_leaves_at_once_is_told_from_one_that_starts_with_nonsense() -> Checked {
    let (_ui, host) = host()?;
    on_a_runtime(async {
        let session = host.client().open_session(ToolGrants::new())?;
        let (near, far) = duplex(4096);
        drop(near);
        let served = serve_on(session, "Test", split(far)).await;
        assert!(matches!(served, Err(StdioError::Handshake(_))));

        // Lines that are no messages do not end a session that follows.
        let session = host.client().open_session(ToolGrants::new())?;
        let (near, far) = duplex(4096);
        let mut client = BufReader::new(near);
        let talk = async {
            client.write_all(b"hello\n").await?;
            let result = initialize(&mut client).await;
            drop(client);
            result
        };
        let (served, talked) = tokio::join!(serve_on(session, "Test", split(far)), talk);
        talked?;
        assert_eq!(served, Ok(()));
        Ok(())
    })
}

/// A wait that would go on for long does not keep a client's session open.
#[test]
fn a_client_that_leaves_during_a_wait_is_not_waited_for() -> Checked {
    let (mut ui, host) = host()?;
    let session = host.client().open_session(ToolGrants::new())?;
    on_a_runtime(async {
        let (near, far) = duplex(4096);
        let mut client = BufReader::new(near);
        let talk = async {
            initialize(&mut client).await?;
            let arguments = json!({ "name": "Never", "timeout_ms": 50_000 });
            let call = json!({ "name": "ui_wait", "arguments": arguments });
            let call = json!({ "jsonrpc": "2.0", "id": 1, "method": "tools/call", "params": call });
            send(&mut client, call).await?;
            for _ in 0..20 {
                ui.flush(ui.now())?;
                tokio::time::sleep(Duration::from_millis(5)).await;
            }
            // Only its writing end: it could still read answers.
            client.shutdown().await?;
            Checked::Ok(std::time::Instant::now())
        };
        let (served, left) = tokio::join!(serve_on(session, "Test", split(far)), talk);
        assert_eq!(served, Ok(()));
        let waited = left?.elapsed();
        assert!(waited < LAST_ANSWERS + Duration::from_secs(2), "{waited:?}");
        Ok(())
    })
}

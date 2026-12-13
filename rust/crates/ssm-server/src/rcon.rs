use anyhow::{Context, Result, anyhow};
use std::time::Duration;
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::TcpStream;

const SERVERDATA_RESPONSE_VALUE: i32 = 0;
const SERVERDATA_EXECCOMMAND: i32 = 2;
const SERVERDATA_AUTH_RESPONSE: i32 = 2;
const SERVERDATA_AUTH: i32 = 3;
const MAX_PACKET_SIZE: usize = 65_536;

fn encode_packet(id: i32, packet_type: i32, body: &str) -> Vec<u8> {
    let body_bytes = body.as_bytes();
    let size = (4 + 4 + body_bytes.len() + 2) as i32;
    let mut buf = Vec::with_capacity((size + 4) as usize);
    buf.extend_from_slice(&size.to_le_bytes());
    buf.extend_from_slice(&id.to_le_bytes());
    buf.extend_from_slice(&packet_type.to_le_bytes());
    buf.extend_from_slice(body_bytes);
    buf.extend_from_slice(&[0u8, 0u8]);
    buf
}

async fn read_packet(stream: &mut TcpStream) -> Result<(i32, i32, String)> {
    let mut size_buf = [0u8; 4];
    stream
        .read_exact(&mut size_buf)
        .await
        .context("read RCON packet size")?;
    let size = i32::from_le_bytes(size_buf);
    if size < 10 || (size as usize) > MAX_PACKET_SIZE {
        return Err(anyhow!("invalid RCON packet length: {size}"));
    }
    let mut payload = vec![0u8; size as usize];
    stream
        .read_exact(&mut payload)
        .await
        .context("read RCON packet payload")?;
    let id = i32::from_le_bytes([payload[0], payload[1], payload[2], payload[3]]);
    let typ = i32::from_le_bytes([payload[4], payload[5], payload[6], payload[7]]);
    let body_slice = &payload[8..payload.len().saturating_sub(2)];
    let body = String::from_utf8_lossy(body_slice).to_string();
    Ok((id, typ, body))
}

/// Sends a single Source RCON command to `host:port` authenticated with `password`.
pub async fn send_rcon_command(
    host: &str,
    port: u16,
    password: &str,
    command: &str,
) -> Result<String> {
    let addr = format!("{host}:{port}");
    let mut stream = tokio::time::timeout(Duration::from_secs(5), TcpStream::connect(&addr))
        .await
        .map_err(|_| anyhow!("RCON connection to {addr} timed out"))?
        .with_context(|| format!("connect to RCON at {addr}"))?;

    // 1. Authenticate
    let auth_id = 101;
    stream
        .write_all(&encode_packet(auth_id, SERVERDATA_AUTH, password))
        .await
        .context("send RCON auth")?;

    let mut authed = false;
    for _ in 0..3 {
        let (resp_id, resp_type, _) =
            tokio::time::timeout(Duration::from_secs(5), read_packet(&mut stream))
                .await
                .map_err(|_| anyhow!("RCON authentication response timed out"))??;
        if resp_type == SERVERDATA_AUTH_RESPONSE {
            if resp_id == -1 {
                return Err(anyhow!("RCON authentication failed (wrong password)"));
            }
            if resp_id == auth_id {
                authed = true;
                break;
            }
        }
    }
    if !authed {
        return Err(anyhow!("RCON server did not acknowledge authentication"));
    }

    // 2. Execute command + sentinel empty packet to detect multi-packet response completion
    let cmd_id = 202;
    let sentinel_id = 203;
    stream
        .write_all(&encode_packet(cmd_id, SERVERDATA_EXECCOMMAND, command))
        .await
        .context("send RCON command")?;
    stream
        .write_all(&encode_packet(sentinel_id, SERVERDATA_RESPONSE_VALUE, ""))
        .await
        .context("send RCON sentinel")?;

    let mut output = String::new();
    let mut got_response = false;
    for _ in 0..32 {
        let wait = if got_response {
            Duration::from_millis(180)
        } else {
            Duration::from_millis(1500)
        };
        match tokio::time::timeout(wait, read_packet(&mut stream)).await {
            Ok(Ok((id, _typ, body))) => {
                if id == sentinel_id {
                    break;
                }
                if id == cmd_id {
                    got_response = true;
                    output.push_str(&body);
                }
            }
            Ok(Err(_)) | Err(_) => break,
        }
    }

    let _ = stream.shutdown().await;
    Ok(output.trim().to_string())
}

#[cfg(test)]
mod tests {
    use super::*;
    use tokio::net::TcpListener;

    #[tokio::test]
    async fn source_rcon_authenticates_and_returns_command_response() {
        let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let port = listener.local_addr().unwrap().port();

        let server = tokio::spawn(async move {
            let (mut sock, _) = listener.accept().await.unwrap();
            let (id, typ, body) = read_packet(&mut sock).await.unwrap();
            assert_eq!(typ, SERVERDATA_AUTH);
            assert_eq!(body, "secret");
            sock.write_all(&encode_packet(id, SERVERDATA_RESPONSE_VALUE, ""))
                .await
                .unwrap();
            sock.write_all(&encode_packet(id, SERVERDATA_AUTH_RESPONSE, ""))
                .await
                .unwrap();

            let (cmd_id, cmd_typ, cmd_body) = read_packet(&mut sock).await.unwrap();
            assert_eq!(cmd_typ, SERVERDATA_EXECCOMMAND);
            assert_eq!(cmd_body, "players");
            sock.write_all(&encode_packet(
                cmd_id,
                SERVERDATA_RESPONSE_VALUE,
                "Players connected (2): Alice, Bob",
            ))
            .await
            .unwrap();

            let (sent_id, _, _) = read_packet(&mut sock).await.unwrap();
            sock.write_all(&encode_packet(sent_id, SERVERDATA_RESPONSE_VALUE, ""))
                .await
                .unwrap();
        });

        let resp = send_rcon_command("127.0.0.1", port, "secret", "players")
            .await
            .unwrap();
        assert_eq!(resp, "Players connected (2): Alice, Bob");
        server.await.unwrap();
    }
}

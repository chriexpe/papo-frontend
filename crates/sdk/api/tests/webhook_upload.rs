//! Scoped webhook multipart is streamed, preserves fields, and never forwards an account cookie.

use bytes::Bytes;
use futures_util::stream;
use papo_api::{
    RestClient, StreamedMessageAttachment, Uuid, administration::StreamedWebhookMessageRequest,
};
use std::sync::Arc;
use tokio::{
    io::{AsyncReadExt, AsyncWriteExt},
    net::{TcpListener, TcpStream},
    sync::Semaphore,
};

async fn receive(socket: &mut TcpStream, first_file: Option<&Semaphore>) -> Vec<u8> {
    let mut request = Vec::new();
    let mut released = false;
    loop {
        let mut buffer = [0; 1024];
        let read = socket.read(&mut buffer).await.unwrap();
        assert!(read > 0 && request.len() < 64 * 1024);
        request.extend_from_slice(&buffer[..read]);
        if !released && request.windows(8).any(|part| part == b"part-one") {
            if let Some(first_file) = first_file {
                // The producer's next chunk is blocked until bytes arrive on this socket.
                first_file.add_permits(1);
            }
            released = true;
        }
        if let Some(end) = request.windows(4).position(|part| part == b"\r\n\r\n") {
            let headers = std::str::from_utf8(&request[..end]).unwrap();
            let length = headers
                .lines()
                .find_map(|line| {
                    let (name, value) = line.split_once(':')?;
                    name.eq_ignore_ascii_case("content-length")
                        .then(|| value.trim().parse::<usize>().unwrap())
                })
                .unwrap_or(0);
            if request.len() >= end + 4 + length {
                return request;
            }
        }
    }
}

#[tokio::test]
async fn scoped_stream_preserves_metadata_without_buffering_or_account_credentials() {
    tokio::time::timeout(std::time::Duration::from_secs(5), async {
        let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let client = RestClient::loopback(&format!("http://{}", listener.local_addr().unwrap())).unwrap();
        let first_file = Arc::new(Semaphore::new(0));
        let release = Arc::clone(&first_file);
        let server = tokio::spawn(async move {
            let (mut socket, _) = listener.accept().await.unwrap();
            let initial = receive(&mut socket, None).await;
            assert!(initial.starts_with(b"GET /server "));
            socket.write_all(b"HTTP/1.1 200 OK\r\nContent-Type: application/json\r\nSet-Cookie: Auth=SyntheticAccountCredentialOnly; Path=/\r\nContent-Length: 2\r\nConnection: close\r\n\r\n{}").await.unwrap();
            drop(socket);
            let (mut socket, _) = listener.accept().await.unwrap();
            let request = receive(&mut socket, Some(&release)).await;
            socket.write_all(b"HTTP/1.1 201 Created\r\nContent-Type: application/json\r\nContent-Length: 2\r\nConnection: close\r\n\r\n{}").await.unwrap();
            request
        });
        client.server().await.unwrap();
        let chunks = stream::unfold((0_u8, first_file), |(step, gate)| async move {
            match step {
                0 => Some((Ok::<_, std::io::Error>(Bytes::from_static(b"part-one")), (1, gate))),
                1 => {
                    gate.acquire().await.unwrap().forget();
                    Some((Ok(Bytes::from_static(b"part-two")), (2, gate)))
                }
                _ => None,
            }
        });
        let webhook = Uuid::from_u128(7);
        let author = r#"{"source":"fixture","id":"external-person"}"#;
        let embeds = r#"[{"title":"kept","image":{"attachment_name":"first.bin"}}]"#;
        client.execute_webhook_streamed(webhook, "synthetic-webhook-only", StreamedWebhookMessageRequest {
            content: Some("caption"), external_message_id: Some("foreign-message"),
            external_author: Some(author), reply_to: Some("00000000-0000-4000-8000-000000000001"),
            embeds: Some(embeds), spoiler_attachments: Some("[1]"),
            attachments: vec![
                StreamedMessageAttachment { filename: "first.bin".into(), size_bytes: 16, stream: Box::pin(chunks) },
                StreamedMessageAttachment { filename: "second.bin".into(), size_bytes: 4, stream: Box::pin(stream::once(std::future::ready(Ok(Bytes::from_static(b"last"))))) },
            ],
        }).await.unwrap();
        let request = String::from_utf8(server.await.unwrap()).unwrap();
        let (headers, body) = request.split_once("\r\n\r\n").unwrap();
        assert!(headers.starts_with(&format!("POST /webhooks/{webhook}/messages ")));
        assert!(headers.lines().any(|line| line.eq_ignore_ascii_case("authorization: Bearer synthetic-webhook-only")));
        assert!(!headers.lines().any(|line| line.to_ascii_lowercase().starts_with("cookie:")));
        assert!(!request.contains("SyntheticAccountCredentialOnly"));
        assert!(body.contains(author) && body.contains(embeds) && body.contains("foreign-message"));
        assert!(body.contains("name=\"spoiler_attachments\"\r\n\r\n[1]"));
        let first = body.find("filename=\"first.bin\"").unwrap();
        let second = body.find("filename=\"second.bin\"").unwrap();
        assert!(first < second && body[first..second].contains("part-onepart-two"));
        assert!(body[second..].contains("last"));
    }).await.unwrap();
}

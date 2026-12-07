use super::*;
use std::{io::{Read, Write}, net::TcpListener, thread};

fn response_server(statuses: &[u16]) -> (String, thread::JoinHandle<Vec<Vec<u8>>>) {
    response_server_marked(statuses, true)
}

fn response_server_marked(statuses: &[u16], marked: bool) -> (String, thread::JoinHandle<Vec<Vec<u8>>>) {
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    listener.set_nonblocking(true).unwrap();
    let url = format!("http://{}/verify", listener.local_addr().unwrap());
    let statuses = statuses.to_vec();
    let worker = thread::spawn(move || {
        let deadline = Instant::now() + Duration::from_secs(8);
        let mut bodies = Vec::new();
        while bodies.len() < statuses.len() && Instant::now() < deadline {
            let (mut socket, _) = match listener.accept() {
                Ok(value) => value,
                Err(error) if error.kind() == io::ErrorKind::WouldBlock => { thread::sleep(Duration::from_millis(5)); continue; }
                Err(error) => panic!("{error}"),
            };
            socket.set_read_timeout(Some(Duration::from_secs(2))).unwrap();
            let mut data = Vec::new();
            let (offset, length) = loop {
                let mut chunk = [0; 1024];
                let count = socket.read(&mut chunk).unwrap();
                assert!(count > 0);
                data.extend_from_slice(&chunk[..count]);
                if let Some(start) = data.windows(4).position(|bytes| bytes == b"\r\n\r\n") {
                    let headers = String::from_utf8_lossy(&data[..start]).to_lowercase();
                    let length: usize = headers.lines().find_map(|line| line.strip_prefix("content-length: ")).unwrap().parse().unwrap();
                    break (start + 4, length);
                }
            };
            while data.len() < offset + length {
                let mut chunk = [0; 1024];
                let count = socket.read(&mut chunk).unwrap();
                assert!(count > 0);
                data.extend_from_slice(&chunk[..count]);
            }
            bodies.push(data[offset..offset + length].to_vec());
            let status = statuses[bodies.len() - 1];
            let body = if status == 200 { "{\"ok\":true}" } else { "{\"error\":\"busy\"}" };
            let rejection = if marked { "X-Astrion-Rejection: workspace-pre-admission\r\n" } else { "" };
            write!(socket, "HTTP/1.1 {status} Test\r\nContent-Type: application/json\r\nContent-Length: {}\r\nRetry-After: 1\r\n{rejection}Connection: close\r\n\r\n{body}", body.len()).unwrap();
        }
        bodies
    });
    (url, worker)
}

#[tokio::test]
async fn rejected_verify_retries_with_identical_payload() {
    let (url, server) = response_server(&[429, 200]);
    let body = json!({"nonce":"synthetic-fixed-nonce","read":{"operation":"test"}});
    let response: Value = json_reply_with_busy_retry(Client::new().post(url).json(&body), 1024, 3).await.unwrap();
    assert_eq!(response["ok"], true);
    let sent = server.join().unwrap();
    assert_eq!(sent.len(), 2);
    assert_eq!(sent[0], sent[1]);
}

#[tokio::test]
async fn ambiguous_server_failure_is_not_replayed() {
    let (url, server) = response_server(&[503]);
    let response: io::Result<Value> = json_reply_with_busy_retry(Client::new().post(url).json(&json!({"nonce":"one"})), 1024, 3).await;
    assert!(response.unwrap_err().to_string().contains("503"));
    assert_eq!(server.join().unwrap().len(), 1);
}

#[tokio::test]
async fn unmarked_rate_limit_is_not_replayed() {
    let (url, server) = response_server_marked(&[429], false);
    let response: io::Result<Value> = json_reply_with_busy_retry(Client::new().post(url).json(&json!({"nonce":"one"})), 1024, 3).await;
    assert!(response.unwrap_err().to_string().contains("429"));
    assert_eq!(server.join().unwrap().len(), 1);
}

#[tokio::test]
async fn rejected_verify_retry_budget_is_finite() {
    let (url, server) = response_server(&[429, 429]);
    let response: io::Result<Value> = json_reply_with_busy_retry(Client::new().post(url).json(&json!({"nonce":"one"})), 1024, 1).await;
    assert!(response.unwrap_err().to_string().contains("429"));
    assert_eq!(server.join().unwrap().len(), 2);
}

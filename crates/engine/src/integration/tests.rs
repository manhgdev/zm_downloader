use super::*;
use tokio::io::{AsyncReadExt, AsyncWriteExt};
#[test]
fn api_error_inside_http_200() {
    for (code, expected) in [
        (204, "NO_MEDIA"),
        (401, "401"),
        (404, "404"),
        (429, "429"),
        (503, "SERVER"),
    ] {
        assert_eq!(
            check_envelope(&json!({"error":true,"status":code})),
            Err(expected)
        );
    }
    assert_eq!(check_envelope(&json!({"error":false,"data":[]})), Ok(()));
}
#[tokio::test]
async fn post_contract_and_redirect_refusal() {
    for (status, body, expected) in [
        (200, r#"{"error":true,"status":401}"#, Some("401")),
        (200, "not JSON", Some("API_JSON")),
        (302, "", Some("REDIRECT")),
        (429, "", Some("429")),
        (500, "", Some("SERVER")),
        (200, r#"{"error":false,"medias":[]}"#, None),
    ] {
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let target = Url::parse(&format!(
            "http://{}/v1/social/autolink",
            listener.local_addr().unwrap()
        ))
        .unwrap();
        let server = tokio::spawn(async move {
            let (mut socket, _) = listener.accept().await.unwrap();
            let mut req = Vec::new();
            let payload = json!({"url":config::TIKTOK_EXAMPLE}).to_string();
            while !req.ends_with(payload.as_bytes()) {
                let mut buf = [0; 1024];
                let count = socket.read(&mut buf).await.unwrap();
                assert!(count > 0 && req.len() < 8192);
                req.extend_from_slice(&buf[..count]);
            }
            let text = String::from_utf8(req).unwrap().to_ascii_lowercase();
            assert!(text.starts_with("post /v1/social/autolink http/1.1\r\n"));
            assert!(text.contains("apikey: fixture-key\r\n"));
            assert!(text.contains("content-type: application/json\r\n"));
            socket.write_all(format!("HTTP/1.1 {status} Test\r\nContent-Length: {}\r\nLocation: https://example.invalid/x\r\n\r\n{body}",body.len()).as_bytes()).await.unwrap();
        });
        let res = post(
            target,
            Config::default().key_header().unwrap(),
            &Secret::new("fixture-key".into()),
            json!({"url":config::TIKTOK_EXAMPLE}),
            true,
        )
        .await;
        assert_eq!(res.err(), expected);
        server.await.unwrap();
    }
}

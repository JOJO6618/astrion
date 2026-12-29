use super::*;
use base64::{Engine, engine::general_purpose::STANDARD};

#[tokio::test]
#[ignore = "requires ASTRION_TEST_VIDEO and local FFmpeg"]
async fn video_cover_http_keeps_original_ranges_and_returns_small_jpeg() {
    let path = std::env::var_os("ASTRION_TEST_VIDEO").unwrap();
    let bytes = std::fs::read(&path).unwrap();
    let mut headers = HeaderMap::new();
    headers.insert(header::RANGE, "bytes=0-0".parse().unwrap());
    let original = media_response(bytes.clone(), "m".into(), "video/mp4".into(), &headers).await;
    assert_eq!(original.status(), StatusCode::PARTIAL_CONTENT);
    assert_eq!(original.headers()[header::CONTENT_LENGTH], "1");
    headers.insert("x-requested-with", "Astrion-Video-Cover-1".parse().unwrap());
    for response in [
        media_response(bytes, "m".into(), "video/mp4".into(), &headers).await,
        attachment_response(File::open(path).unwrap(), "clip.mp4".into(), &headers).await,
    ] {
        assert_eq!(response.status(), StatusCode::OK);
        assert_eq!(response.headers()[header::CONTENT_TYPE], "application/json");
        let body = axum::body::to_bytes(response.into_body(), 512 * 1024)
            .await
            .unwrap();
        let value: serde_json::Value = serde_json::from_slice(&body).unwrap();
        assert!((value["seconds"].as_f64().unwrap() - 8.0).abs() < 0.1);
        let jpeg = STANDARD.decode(value["jpeg"].as_str().unwrap()).unwrap();
        let image = image::load_from_memory_with_format(&jpeg, image::ImageFormat::Jpeg).unwrap();
        assert_eq!((image.width(), image.height()), (512, 288));
        assert!(image.to_luma8().pixels().any(|p| p[0] > 120));
    }
}

#[tokio::test]
async fn video_cover_rejects_plain_document() {
    let mut headers = HeaderMap::new();
    headers.insert("x-requested-with", "Astrion-Video-Cover-1".parse().unwrap());
    let response = media_response(vec![1], "doc".into(), "text/plain".into(), &headers).await;
    assert_eq!(response.status(), StatusCode::UNSUPPORTED_MEDIA_TYPE);
}

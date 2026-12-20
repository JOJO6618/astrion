use super::*;
use std::time::Duration;

#[tokio::test]
async fn scoped_assets_deliver_mime_query_unicode_and_reject_private_paths() {
    let temp = std::env::temp_dir().join(format!("astrion-assets-{}", Uuid::new_v4()));
    let root = temp.join("workspace");
    let data = root.join("runtime");
    std::fs::create_dir_all(&data).unwrap();
    let root = root.canonicalize().unwrap();
    std::fs::write(root.join("中文 空格.js"), "export const ok = true;").unwrap();
    std::fs::write(root.join("style.css"), "p { color: red }").unwrap();
    std::fs::write(root.join(".env.local"), "private").unwrap();
    std::fs::write(data.join("private.js"), "private").unwrap();
    std::fs::write(temp.join("outside.js"), "outside").unwrap();
    std::fs::hard_link(root.join("style.css"), root.join("hard.css")).unwrap();
    std::fs::write(root.join("style.css"), "p { color: red }").unwrap();
    let assets = BrowserAssets::new(&root, &data, false).unwrap();
    let url = |path: &Path| {
        let file = reqwest::Url::from_file_path(path_spelling(path)).unwrap();
        format!("{}{}", assets.base, file.path().trim_start_matches('/'))
    };
    let client = reqwest::Client::builder().no_proxy().build().unwrap();
    let js = client
        .get(format!("{}?build=1", url(&root.join("中文 空格.js"))))
        .send()
        .await
        .unwrap();
    assert_eq!(js.status(), StatusCode::OK);
    assert!(
        js.headers()["content-type"]
            .to_str()
            .unwrap()
            .contains("javascript")
    );
    assert_eq!(js.headers()["cache-control"], "no-store");
    assert_eq!(js.text().await.unwrap(), "export const ok = true;");
    for path in [
        root.join(".env.local"),
        data.join("private.js"),
        temp.join("outside.js"),
        root.join("hard.css"),
        root.clone(),
    ] {
        assert_eq!(
            client.get(url(&path)).send().await.unwrap().status(),
            StatusCode::FORBIDDEN,
            "{path:?}"
        );
    }
    #[cfg(unix)]
    {
        std::os::unix::fs::symlink(temp.join("outside.js"), root.join("link.js")).unwrap();
        assert_eq!(
            client
                .get(url(&root.join("link.js")))
                .send()
                .await
                .unwrap()
                .status(),
            StatusCode::FORBIDDEN
        );
    }
    // A valid CSS file, with no second name, has a usable MIME type.
    std::fs::write(root.join("single.css"), "p {}").unwrap();
    let css = client
        .get(url(&root.join("single.css")))
        .send()
        .await
        .unwrap();
    assert_eq!(css.status(), StatusCode::OK);
    assert_eq!(css.headers()["content-type"], "text/css");
    let endpoint = url(&root.join("single.css"));
    assert_eq!(
        client.post(&endpoint).send().await.unwrap().status(),
        StatusCode::METHOD_NOT_ALLOWED
    );
    assets.contact(false);
    assert_eq!(
        client.get(&endpoint).send().await.unwrap().status(),
        StatusCode::GONE
    );
    assets.contact(true);
    assert_eq!(
        client.get(&endpoint).send().await.unwrap().status(),
        StatusCode::OK
    );
    *assets.state.contact.lock().unwrap() = Some(Instant::now() - Duration::from_secs(61));
    assert_eq!(
        client.get(&endpoint).send().await.unwrap().status(),
        StatusCode::GONE
    );
    drop(assets);
    tokio::task::yield_now().await;
    assert!(client.get(endpoint).send().await.is_err());
    std::fs::remove_dir_all(temp).unwrap();
}

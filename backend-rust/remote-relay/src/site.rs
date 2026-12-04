use axum::{
    http::header::CONTENT_TYPE,
    response::{Html, IntoResponse},
};

pub(crate) async fn index() -> Html<&'static str> {
    Html(include_str!("../site/index.html"))
}
pub(crate) async fn script() -> impl IntoResponse {
    (
        [(CONTENT_TYPE, "text/javascript; charset=utf-8")],
        include_str!("../site/relay.js"),
    )
}
pub(crate) async fn style() -> impl IntoResponse {
    (
        [(CONTENT_TYPE, "text/css; charset=utf-8")],
        include_str!("../site/relay.css"),
    )
}

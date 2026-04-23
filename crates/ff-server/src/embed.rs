use axum::{
    body::Body,
    extract::Request,
    http::{header, StatusCode, Uri},
    response::{IntoResponse, Response},
};
use rust_embed::RustEmbed;

#[derive(RustEmbed)]
#[folder = "../../frontend/dist/"]
struct Frontend;

pub async fn handler(req: Request) -> Response {
    let uri: &Uri = req.uri();
    let path = uri.path().trim_start_matches('/');

    if let Some(resp) = serve(path) {
        return resp;
    }

    // SPA fallback: route unknown paths to index.html.
    if let Some(resp) = serve("index.html") {
        return resp;
    }

    (
        StatusCode::NOT_FOUND,
        "frontend not built — run `npm run build` in frontend/",
    )
        .into_response()
}

fn serve(path: &str) -> Option<Response> {
    let path = if path.is_empty() { "index.html" } else { path };
    let file = Frontend::get(path)?;
    let mime = mime_guess::from_path(path).first_or_octet_stream();
    Some(
        Response::builder()
            .status(StatusCode::OK)
            .header(header::CONTENT_TYPE, mime.as_ref())
            .body(Body::from(file.data.into_owned()))
            .unwrap(),
    )
}

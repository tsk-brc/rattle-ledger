use std::path::Path;
use crate::Response;

pub fn serve_file(root: &Path, url_path: &str) -> Option<Response> {
    let mut relative = String::new();
    for part in url_path.split('/') {
        if part.is_empty() {
            continue;
        }
        // rootの外を読まれないよう、上の階層や隠しファイルへの参照は断る。
        if part.starts_with('.') || part.contains('\\') || part.contains('\0') {
            return None;
        }
        if !relative.is_empty() {
            relative.push('/');
        }
        relative.push_str(part);
    }
    if relative.is_empty() || url_path.ends_with('/') {
        if !relative.is_empty() {
            relative.push('/');
        }
        relative.push_str("index.html");
    }

    let path = root.join(&relative);
    let body = std::fs::read(&path).ok()?;
    let response = Response::new(200, content_type(&relative), body);
    if relative.ends_with(".html") {
        Some(response.with_header(
            "Content-Security-Policy",
            "default-src 'self'; img-src 'self' data:",
        ))
    } else {
        Some(response)
    }
}

fn content_type(path: &str) -> &'static str {
    let extension = match path.rsplit_once('.') {
        Some((_, extension)) => extension,
        None => "",
    };
    match extension {
        "html" => "text/html; charset=utf-8",
        "css" => "text/css; charset=utf-8",
        "js" => "text/javascript; charset=utf-8",
        "json" => "application/json; charset=utf-8",
        "svg" => "image/svg+xml",
        "png" => "image/png",
        "ico" => "image/x-icon",
        _ => "application/octet-stream",
    }
}

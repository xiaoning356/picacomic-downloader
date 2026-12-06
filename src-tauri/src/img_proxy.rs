use anyhow::{anyhow, Context};
use tauri::{
    http::{header, Method, Request, Response, StatusCode, Uri},
    AppHandle, Manager, UriSchemeResponder, Url,
};

use crate::{extensions::AnyhowErrorToStringChain, pica_client::PicaClient};

pub const IMG_PROTOCOL_SCHEME: &str = "pica-img";

pub fn handle_pica_img_request(
    app: AppHandle,
    request: Request<Vec<u8>>,
    responder: UriSchemeResponder,
) {
    if request.method() == Method::OPTIONS {
        responder.respond(
            Response::builder()
                .status(StatusCode::NO_CONTENT)
                .header(header::ACCESS_CONTROL_ALLOW_ORIGIN, "*")
                .header(header::ACCESS_CONTROL_ALLOW_METHODS, "GET, OPTIONS")
                .header(header::ACCESS_CONTROL_ALLOW_HEADERS, "*")
                .body(Vec::new())
                .unwrap(),
        );
        return;
    }

    let target_url = match extract_target_url(request.uri()) {
        Ok(url) => url,
        Err(err) => {
            responder.respond(error_response(
                StatusCode::BAD_REQUEST,
                err.to_string().into_bytes(),
            ));
            return;
        }
    };

    tauri::async_runtime::spawn(async move {
        let Some(pica_client) = app.try_state::<PicaClient>() else {
            responder.respond(error_response(
                StatusCode::SERVICE_UNAVAILABLE,
                b"PicaClient not initialized".to_vec(),
            ));
            return;
        };

        match pica_client.get_img_bytes_and_content_type(&target_url).await {
            Ok((image_data, content_type)) => {
                responder.respond(
                    Response::builder()
                        .status(StatusCode::OK)
                        .header(header::CONTENT_TYPE, content_type)
                        .header(header::CACHE_CONTROL, "public, max-age=86400")
                        .header(header::ACCESS_CONTROL_ALLOW_ORIGIN, "*")
                        .body(image_data.to_vec())
                        .unwrap(),
                );
            }
            Err(err) => {
                let string_chain = err.to_string_chain();
                tracing::warn!(url = target_url, message = string_chain, "代理加载前端图片失败");
                responder.respond(error_response(
                    StatusCode::BAD_GATEWAY,
                    string_chain.into_bytes(),
                ));
            }
        }
    });
}

fn error_response(status: StatusCode, body: Vec<u8>) -> Response<Vec<u8>> {
    Response::builder()
        .status(status)
        .header(header::CONTENT_TYPE, "text/plain; charset=utf-8")
        .header(header::CACHE_CONTROL, "no-store")
        .header(header::ACCESS_CONTROL_ALLOW_ORIGIN, "*")
        .body(body)
        .unwrap()
}

fn extract_target_url(uri: &Uri) -> anyhow::Result<String> {
    let encoded = uri.path().trim_start_matches('/');
    if encoded.is_empty() {
        return Err(anyhow!("缺少目标图片URL"));
    }

    let decoded = percent_decode(encoded)?;
    let parsed = Url::parse(&decoded).context(format!("无效的目标图片URL: {decoded}"))?;
    if !matches!(parsed.scheme(), "http" | "https") {
        return Err(anyhow!("不支持的URL协议: {}", parsed.scheme()));
    }

    Ok(decoded)
}

fn percent_decode(input: &str) -> anyhow::Result<String> {
    let bytes = input.as_bytes();
    let mut decoded = Vec::with_capacity(bytes.len());
    let mut i = 0;

    while i < bytes.len() {
        if bytes[i] == b'%' {
            let hi = bytes.get(i + 1).copied().and_then(hex_val);
            let lo = bytes.get(i + 2).copied().and_then(hex_val);
            match (hi, lo) {
                (Some(h), Some(l)) => {
                    decoded.push((h << 4) | l);
                    i += 3;
                }
                _ => return Err(anyhow!("无效的百分号编码: {input}")),
            }
        } else {
            decoded.push(bytes[i]);
            i += 1;
        }
    }

    String::from_utf8(decoded).context("URL解码为UTF-8失败")
}

fn hex_val(b: u8) -> Option<u8> {
    match b {
        b'0'..=b'9' => Some(b - b'0'),
        b'a'..=b'f' => Some(b - b'a' + 10),
        b'A'..=b'F' => Some(b - b'A' + 10),
        _ => None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn extracts_encoded_https_url_from_custom_protocol_uri() {
        let uri: Uri = "pica-img://localhost/https%3A%2F%2Fstorage-b.picacomic.com%2Fstatic%2Fabc.jpg?r=1"
            .parse()
            .unwrap();
        let target = extract_target_url(&uri).unwrap();
        assert_eq!(target, "https://storage-b.picacomic.com/static/abc.jpg");
    }

    #[test]
    fn preserves_encoded_query_in_target_url() {
        let uri: Uri = "pica-img://localhost/https%3A%2F%2Fexample.com%2Fimg.png%3Ffoo%3D1%26bar%3D2?r=3"
            .parse()
            .unwrap();
        let target = extract_target_url(&uri).unwrap();
        assert_eq!(target, "https://example.com/img.png?foo=1&bar=2");
    }

    #[test]
    fn rejects_non_http_schemes_and_empty_paths() {
        let file_uri: Uri = "pica-img://localhost/file%3A%2F%2F%2Fetc%2Fpasswd"
            .parse()
            .unwrap();
        assert!(extract_target_url(&file_uri).is_err());

        let empty_uri: Uri = "pica-img://localhost/".parse().unwrap();
        assert!(extract_target_url(&empty_uri).is_err());
    }
}

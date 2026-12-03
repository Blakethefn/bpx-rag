use super::*;
use std::io;

type Response = ureq::http::Response<ureq::Body>;

fn ok_response(payload: &'static str) -> Response {
    ureq::http::Response::builder()
        .status(200)
        .body(ureq::Body::builder().data(payload))
        .unwrap()
}

struct FailingReader;

impl io::Read for FailingReader {
    fn read(&mut self, _buf: &mut [u8]) -> io::Result<usize> {
        Err(io::Error::new(io::ErrorKind::ConnectionReset, "reset"))
    }
}

#[test]
fn text_returns_body_for_ok_response() {
    let body = text(Ok(ok_response("{\"ok\":true}")), "claude usage");
    assert_eq!(body, Ok("{\"ok\":true}".to_string()));
}

#[test]
fn text_reports_unreadable_body_with_label() {
    let reader = ureq::http::Response::builder()
        .status(200)
        .body(ureq::Body::builder().reader(FailingReader))
        .unwrap();
    let error = text(Ok(reader), "cursor usage");
    assert_eq!(error, Err("cursor usage response was not text".to_string()));
}

#[test]
fn text_maps_status_code_error_with_label() {
    let error = text(Err(ureq::Error::StatusCode(401)), "claude usage");
    assert_eq!(error, Err("claude usage http 401".to_string()));
}

#[test]
fn text_maps_status_code_429_with_cursor_label() {
    let error = text(Err(ureq::Error::StatusCode(429)), "cursor usage");
    assert_eq!(error, Err("cursor usage http 429".to_string()));
}

#[test]
fn text_maps_other_errors_to_request_failed() {
    let error = text(Err(ureq::Error::ConnectionFailed), "claude usage");
    assert_eq!(error, Err("claude usage request failed".to_string()));
}

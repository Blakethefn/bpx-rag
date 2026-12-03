use std::time::Duration;

pub fn agent() -> ureq::Agent {
    ureq::Agent::config_builder()
        .timeout_connect(Some(Duration::from_secs(10)))
        .timeout_recv_response(Some(Duration::from_secs(20)))
        .timeout_global(Some(Duration::from_secs(30)))
        .build()
        .into()
}

pub fn text(
    result: Result<ureq::http::Response<ureq::Body>, ureq::Error>,
    label: &str,
) -> Result<String, String> {
    match result {
        Ok(mut response) => response
            .body_mut()
            .read_to_string()
            .map_err(|_| format!("{label} response was not text")),
        Err(ureq::Error::StatusCode(code)) => Err(format!("{label} http {code}")),
        Err(_) => Err(format!("{label} request failed")),
    }
}

#[cfg(test)]
mod tests;

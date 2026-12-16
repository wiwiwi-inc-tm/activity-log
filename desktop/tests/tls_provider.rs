#[test]
fn desktop_tls_has_one_implicit_provider() {
    reqwest::Client::builder()
        .no_proxy()
        .build()
        .expect("the desktop's HTTP client can use the enabled TLS backend");

    // Reqwest can pick its own provider. Rustls consumers using its implicit builder still
    // need the linked features to select one provider in a process without app startup.
    let _ = rustls::ClientConfig::builder();
}

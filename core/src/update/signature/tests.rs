use super::*;

// A prehashed Ed25519 minisign fixture with a disposable key and a signed version.
const PAYLOAD: &[u8] = b"activity-log test payload\n";
const PUBLIC: &str = "RWTvzauJZ0UjAejXaAbgPgnVxYCRXEsAPbWtse+R3eq+dI8l/pGTeq8C";
const OTHER_PUBLIC: &str = "RWQAESIzRFVmdzpUh6XrRm6Ls4+sBdHS+gyg0rAjcYsdXKqQkO3HYYu1";
const PAYLOAD_SIGNATURE: &str = "RUTvzauJZ0UjASvAAzlUXBDSdyHVD9roCXHVNnjxAfBjxTM+kZQa8BJy9QL+Z1JEjznE0eGYIRWVpK21FftrN5qbOjZEYYJxvQk=";
const VERSION_SIGNATURE: &str =
    "zM2nsn6NvbcHrFRgkdUXjVlPohvTkC3sdsedBdRBvbqaJlARGeodq1NWxkDWcODMSssfWm1vlFkUzvGdsrl2Dw==";
const NO_VERSION_SIGNATURE: &str =
    "M1/inIktmUalmGPPN0SdpUVvHJ+ulH4GGZL9fXrY0SaYLkvg/qUolp377vKC7Hx9xDWiW35L4Gs79pg+uimXBA==";

fn wrapped_key(line: &str) -> String {
    STANDARD.encode(format!("untrusted comment: key FFFFFFFFFFFFFFFF\n{line}\n"))
}

fn wrapped_signature(trusted: &str, global: &str) -> String {
    STANDARD.encode(format!(
        "untrusted comment: signature\n{PAYLOAD_SIGNATURE}\ntrusted comment: {trusted}\n{global}\n"
    ))
}

#[test]
fn key_id_decodes_the_little_endian_bytes_instead_of_reading_the_comment() {
    assert_eq!(
        key_id(&wrapped_key(PUBLIC)).unwrap().to_string(),
        "0123456789ABCDEF"
    );
    assert!(matches!(key_id("!"), Err(SignatureError::Base64(_))));
    assert!(matches!(
        key_id(&wrapped_key("YWJj")),
        Err(SignatureError::Minisign(_))
    ));
}

#[test]
fn signature_authenticates_the_payload_and_its_signed_version() {
    let key = wrapped_key(PUBLIC);
    let comment = "timestamp:1700000000\tfile:fixture\tversion:2.1.0";
    let signature = wrapped_signature(comment, VERSION_SIGNATURE);
    assert_eq!(
        check(PAYLOAD, &signature, &key).unwrap().version(),
        &Version::new(2, 1, 0)
    );
    assert!(matches!(
        check(b"activity-log test payloaD\n", &signature, &key),
        Err(SignatureError::Minisign(
            minisign_verify::Error::InvalidSignature
        ))
    ));
    assert!(matches!(
        check(PAYLOAD, &signature, &wrapped_key(OTHER_PUBLIC)),
        Err(SignatureError::Minisign(
            minisign_verify::Error::UnexpectedKeyId
        ))
    ));
    let claimed = wrapped_signature(&comment.replace("2.1.0", "2.2.0"), VERSION_SIGNATURE);
    assert!(matches!(
        check(PAYLOAD, &claimed, &key),
        Err(SignatureError::Minisign(
            minisign_verify::Error::InvalidSignature
        ))
    ));
    let unversioned = wrapped_signature("timestamp:1700000000\tfile:fixture", NO_VERSION_SIGNATURE);
    assert!(matches!(
        check(PAYLOAD, &unversioned, &key),
        Err(SignatureError::MissingVersion)
    ));
}

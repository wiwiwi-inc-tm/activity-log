use super::*;

fn package() -> Vec<u8> {
    [
        include_bytes!("../../../resources/univo/tokenizer.json").as_slice(),
        include_bytes!("../../../resources/univo/model.safetensors").as_slice(),
        include_bytes!("../../../resources/univo/config.json").as_slice(),
    ]
    .concat()
}

#[test]
fn allows_only_model_hosts_over_https_without_credentials() {
    for host in [
        "huggingface.co",
        "us.aws.cdn.hf.co",
        "cas-bridge.xethub.hf.co",
    ] {
        assert!(allowed(
            &Url::parse(&format!("https://{host}/file")).unwrap()
        ));
    }
    for addr in [
        "http://huggingface.co",
        "https://huggingface.co:8443",
        "https://huggingface.co.example.org",
        "https://huggingface.co@example.org",
        "https://user:pass@huggingface.co",
        "https://localhost",
        "https://other.hf.co",
    ] {
        assert!(!allowed(&Url::parse(addr).unwrap()));
    }
}

#[test]
fn only_a_published_model_can_load_and_removal_is_idempotent() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("model");
    assert!(!installed(&path));
    assert!(load(&path).is_err());
    let bytes = package();
    assert_eq!(bytes.len(), TOTAL);
    let (file, _) = stage(&path, &bytes).unwrap();
    assert!(!installed(&path));
    drop(file);
    assert_eq!(fs::read_dir(dir.path()).unwrap().count(), 0);
    let (file, _) = stage(&path, &bytes).unwrap();
    file.persist(&path).unwrap();
    assert!(installed(&path));
    assert!(load(&path).is_ok());
    remove(&path).unwrap();
    remove(&path).unwrap();
    assert!(!installed(&path));
}

#[test]
fn refuses_damaged_resources_before_writing_and_on_reopen() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("private-path");
    let mut bytes = package();
    for at in [0, TOKENIZER, TOKENIZER + WEIGHTS] {
        bytes[at] ^= 1;
        assert!(stage(&path, &bytes).is_err());
        assert!(!installed(&path));
        fs::write(&path, &bytes).unwrap();
        assert!(installed(&path));
        assert!(load(&path).is_err());
        remove(&path).unwrap();
        bytes[at] ^= 1;
    }
    for size in [TOTAL - 1, TOTAL + 1] {
        fs::write(&path, &bytes).unwrap();
        File::options()
            .write(true)
            .open(&path)
            .unwrap()
            .set_len(size as u64)
            .unwrap();
        assert!(load(&path).is_err());
    }
}

#[tokio::test]
#[ignore = "contacts Hugging Face to verify the pinned model download"]
async fn download_pinned_univo() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("model");
    download(path.clone()).await.unwrap();
    assert_eq!(fs::metadata(&path).unwrap().len(), TOTAL as u64);
    load(&path).unwrap();
}

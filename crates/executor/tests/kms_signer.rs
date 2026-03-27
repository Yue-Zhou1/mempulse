use executor::kms_signer::kms_test_signer;
use executor::signer::Signer;

#[tokio::test]
async fn kms_signer_trait_supports_remote_signing_without_local_private_key_access() {
    let signature = kms_test_signer().sign(sample_digest()).await.unwrap();
    assert!(!signature.is_empty());
}

fn sample_digest() -> [u8; 32] {
    [0xAB; 32]
}

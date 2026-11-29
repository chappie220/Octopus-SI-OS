#![cfg(windows)]

use octopus_file_storage::publication::{
    DigestAlgorithm, DirectoryMove, PublicationOutcome, publish, publish_directory_moves, remove,
    snapshot_directory,
};

#[test]
fn publishes_and_replays_on_an_absolute_windows_volume() {
    let home = tempfile::Builder::new().prefix("octopus home ").tempdir().unwrap();
    let path = home.path().canonicalize().unwrap().join("registry").join("descriptor.json");
    let contents = br#"{"enabled":true}"#;

    let receipt = publish(&path, "create-descriptor", None, contents).unwrap();
    assert_eq!(receipt.outcome, PublicationOutcome::Applied);
    assert_eq!(receipt.path, path);
    assert_eq!(std::fs::read(&path).unwrap(), contents);
    assert_eq!(publish(&path, "create-descriptor", None, contents).unwrap(), receipt);

    let updated = br#"{"enabled":false}"#;
    let replacement = publish(&path, "update-descriptor", receipt.after_hash.as_deref(), updated).unwrap();
    assert_eq!(replacement.outcome, PublicationOutcome::Applied);
    assert_eq!(std::fs::read(&path).unwrap(), updated);

    let removed = remove(&path, "remove-descriptor", replacement.after_hash.as_deref().unwrap()).unwrap();
    assert_eq!(removed.outcome, PublicationOutcome::Applied);
    assert!(!path.exists());

    let root = home.path().canonicalize().unwrap();
    let staging = root.join("staging");
    let destination = root.join("state");
    std::fs::create_dir(&staging).unwrap();
    std::fs::write(staging.join("root.json"), contents).unwrap();
    let expected = snapshot_directory(&staging, DigestAlgorithm::Sha256).unwrap();
    let result = publish_directory_moves("publish-state", &[DirectoryMove {
        source: staging,
        destination: destination.clone(),
        expected,
    }]).unwrap();
    assert_eq!(result.error, None);
    assert_eq!(result.receipts[0].outcome, PublicationOutcome::Applied);
    assert_eq!(std::fs::read(destination.join("root.json")).unwrap(), contents);
}

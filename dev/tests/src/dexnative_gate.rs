//! The native layer must stay off for builds that were never verified.

use dexnative::NativeLayer;

#[test]
fn unverified_build_is_refused_before_scanning() {
    let dir = tempfile::tempdir().unwrap();
    let binary = dir.path().join("Discord.exe");
    // Not a PE file: reaching the scanner would report a parse error instead.
    std::fs::write(&binary, b"not a verified build").unwrap();

    let error = NativeLayer::initialize(&binary).err().unwrap();

    assert!(error.to_string().contains("unverified Discord build"));
}

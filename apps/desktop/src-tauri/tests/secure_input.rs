use ptyra_desktop::secure_input_wanted;

#[test]
fn secure_input_follows_shown_secret_pane() {
    assert!(!secure_input_wanted(false, false));
    assert!(!secure_input_wanted(true, false));
    assert!(!secure_input_wanted(false, true));
    assert!(secure_input_wanted(true, true));
}

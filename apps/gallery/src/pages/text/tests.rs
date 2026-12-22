use super::*;

#[test]
fn simulated_interrupt_trace_wraps_and_accounts_for_slow_passes() {
    let text = interrupt_document();
    assert!(!text.contains('\r'));
    assert!(pert_ui_extras::document::TextDocument::new(&text).is_ok());
    let mut trace = text
        .lines()
        .skip_while(|line| !line.starts_with("    00001"));
    assert_eq!(
        trace.next(),
        Some("    00001       $FFFE     $FFFF         1")
    );
    assert_eq!(
        trace.next(),
        Some("    00002       $FFFF     $0000         1")
    );
    assert_eq!(
        trace.nth(125),
        Some("    00128       $007D     $0080         3")
    );
    assert_eq!(
        trace.last(),
        Some("    36000       $8ECF     $8ED0         1")
    );
}

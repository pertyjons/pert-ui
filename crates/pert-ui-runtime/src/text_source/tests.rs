use super::*;

#[test]
fn only_library_defaults_show_text_before_the_first_read() {
    let ui = crate::text::fonts::test_runtime();
    let table = ui.signal("Close".to_owned());
    let role = StringRole::WindowClose;
    let library = TextSource::library(role, "Close".into());
    assert_eq!(library.initial_content().plain_text(), "Close");
    assert_eq!(
        TextSource::from(table.read_only())
            .initial_content()
            .plain_text(),
        ""
    );
    assert_eq!(
        TextSource::from(role).initial_content().plain_text(),
        "",
        "an application role is read first"
    );
}

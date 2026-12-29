use super::*;

fn parse(arguments: &[&str]) -> Result<Option<Options>, String> {
    options(arguments.iter().map(OsString::from))
}

#[test]
fn the_page_and_the_size_can_be_chosen() {
    let options = |page: Option<&str>, size| {
        let page = page.map(str::to_owned);
        Ok(Some(Options { page, size }))
    };
    assert_eq!(parse(&[]), options(None, (1280.0, 800.0)));
    assert_eq!(
        parse(&["--size", "640x480", "--page", "gradients"]),
        options(Some("gradients"), (640.0, 480.0))
    );
    assert_eq!(parse(&["--page", "gradients", "--help"]), Ok(None));
}

#[test]
fn wrong_arguments_are_refused() {
    for arguments in [
        &["--size"][..],
        &["--size", "640"],
        &["--size", "0x480"],
        &["--size", "axb"],
        &["--page"],
        &["--page", ""],
        &["--page", "--help"],
        &["--page", "plot", "--page", "gradients"],
        &["--size", "640x480", "--size", "800x600"],
        &["gradients"],
    ] {
        assert!(parse(arguments).is_err(), "{arguments:?}");
    }
}

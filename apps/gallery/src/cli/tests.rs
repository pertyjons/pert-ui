use super::*;

fn parse(arguments: &[&str]) -> Result<Mode, String> {
    mode(arguments.iter().map(OsString::from))
}

fn gallery(page: Option<&str>, software: bool, fonts: FontChoice) -> NativeGallery {
    NativeGallery {
        page: page.map(str::to_owned),
        software,
        fonts,
    }
}

#[test]
fn each_mode_parses_and_none_opens_the_gallery() {
    let opens = |page, software, fonts| Ok(Mode::Gallery(gallery(page, software, fonts)));
    assert_eq!(parse(&[]), opens(None, false, FontChoice::System));
    assert_eq!(
        parse(&["--fonts", "noto"]),
        opens(None, false, FontChoice::Noto)
    );
    assert_eq!(
        parse(&["--cpu", "--fonts", "noto"]),
        opens(None, true, FontChoice::Noto)
    );
    assert_eq!(
        parse(&["--page", "fonts-and-icons", "--fonts", "system"]),
        opens(Some("fonts-and-icons"), false, FontChoice::System)
    );
    assert_eq!(parse(&["--headless"]), Ok(Mode::Headless));
    assert_eq!(parse(&["--multi-window"]), Ok(Mode::MultiWindow));
    assert_eq!(parse(&["--live-benchmark"]), Ok(Mode::LiveBenchmark));
    assert_eq!(parse(&["--live-smoke"]), Ok(Mode::LiveSmoke));
    assert_eq!(parse(&["--zoom-benchmark"]), Ok(Mode::ZoomBenchmark));
    assert_eq!(
        parse(&["--interaction-check"]),
        Ok(Mode::InteractionCheck { software: false })
    );
    assert_eq!(
        parse(&["--workspace-check-save", "a.txt"]),
        Ok(Mode::WorkspaceSave("a.txt".into()))
    );
    assert_eq!(
        parse(&["--workspace-check-restore", "a.txt"]),
        Ok(Mode::WorkspaceRestore("a.txt".into()))
    );
    assert_eq!(parse(&["--help"]), Ok(Mode::Help));
    assert_eq!(parse(&["--headless", "--help"]), Ok(Mode::Help));
}

#[cfg(feature = "mcp")]
#[test]
fn a_native_gallery_can_be_served_to_a_client() {
    let served = |page, software| Ok(Mode::Mcp(gallery(page, software, FontChoice::System)));
    assert_eq!(parse(&["--mcp"]), served(None, false));
    assert_eq!(
        parse(&["--page", "plot", "--mcp", "--cpu"]),
        served(Some("plot"), true)
    );
    for refused in [&["--mcp", "--mcp"][..], &["--mcp", "--headless"]] {
        assert!(parse(refused).is_err());
    }
}

#[cfg(not(feature = "mcp"))]
#[test]
fn a_gallery_without_the_feature_says_so() {
    let refused = parse(&["--mcp"]);
    assert!(refused.is_err_and(|message| message.contains("mcp feature")));
}

#[test]
fn unknown_conflicting_and_incomplete_arguments_are_usage_errors() {
    for arguments in [
        &["--headless", "--bogus"][..],
        &["--headlesss"],
        &["headless"],
        &["--multi-window", "--headless"],
        &["--headless", "--headless"],
        &["--headless", "--workspace-check-save", "a.txt"],
        &["--workspace-check-save"],
        &["--workspace-check-save", "a.txt", "b.txt"],
        &["--cpu", "--headless"],
        &["--cpu", "--cpu"],
        &["--fonts"],
        &["--fonts", "invalid"],
        &["--fonts", "system", "--fonts", "noto"],
        &["--fonts", "system", "--headless"],
    ] {
        assert!(parse(arguments).is_err(), "{arguments:?} was accepted");
    }
}

#[test]
fn cpu_selects_software_rendering_for_the_native_windows() {
    assert_eq!(
        parse(&["--cpu"]),
        Ok(Mode::Gallery(gallery(None, true, FontChoice::System)))
    );
    assert_eq!(
        parse(&["--interaction-check", "--cpu"]),
        Ok(Mode::InteractionCheck { software: true })
    );
    assert_eq!(
        parse(&["--cpu", "--interaction-check"]),
        Ok(Mode::InteractionCheck { software: true })
    );
}

#[test]
fn screenshot_theme_and_scale_options_parse_in_either_order() {
    for options in [
        ["--theme", "violet", "--scale", "2"],
        ["--scale", "2", "--theme", "violet"],
    ] {
        assert_eq!(
            parse(&[
                "--screenshot",
                options[0],
                options[1],
                options[2],
                options[3],
                "toolbar",
                "window",
                "toolbar.png",
            ]),
            Ok(Mode::Screenshot {
                page: "toolbar".to_owned(),
                target: "window".to_owned(),
                path: "toolbar.png".into(),
                scale: 2.0,
                theme: checks::screenshot::ScreenshotTheme::Violet,
            })
        );
    }
    for (name, theme) in checks::screenshot::ScreenshotTheme::NAMES {
        assert_eq!(
            parse(&["--screenshot", "--theme", name, "-", "window", "a.png"]),
            Ok(Mode::Screenshot {
                page: "-".to_owned(),
                target: "window".to_owned(),
                path: "a.png".into(),
                scale: 1.0,
                theme,
            })
        );
    }
    for options in [
        &["--theme", "red"][..],
        &["--theme", "violet", "--theme", "violet"],
        &["--theme"],
        &["--palette", "violet"],
    ] {
        let mut args = vec!["--screenshot"];
        args.extend_from_slice(options);
        args.extend(["toolbar", "window", "toolbar.png"]);
        assert!(parse(&args).is_err(), "{args:?} was accepted");
    }
}

#[cfg(unix)]
#[test]
fn a_path_need_not_be_unicode_but_a_flag_must_be() {
    use std::os::unix::ffi::OsStringExt;
    let path = OsString::from_vec(vec![b'a', 0xff]);
    assert_eq!(
        mode([OsString::from("--workspace-check-save"), path.clone()]),
        Ok(Mode::WorkspaceSave(path.clone().into()))
    );
    assert!(mode([path]).is_err());
}

/// The headless half of the native interaction check: the same steps, in
/// the same order, pass on a gallery without a window.
#[test]
fn the_interaction_steps_pass_headlessly() {
    let passed = checks::interaction::run_headless().unwrap_or_else(|error| panic!("{error}"));
    assert_eq!(passed.len(), checks::interaction::steps().len());
}

#[test]
fn the_headless_contracts_hold() {
    let summary = headless().expect("every headless contract holds");
    assert!(summary.contains("2 controls refreshed"), "{summary}");
    assert!(summary.contains("idle = true"), "{summary}");
}

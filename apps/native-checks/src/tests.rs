use super::*;

/// The markers are matched against output that other packages print. The
/// sources are read at compile time, so a moved file fails the build and a
/// reworded message fails here instead of silently misclassifying checks.
#[test]
fn markers_match_the_texts_the_checks_print() {
    let facade = include_str!("../../../crates/ui/src/platform/smoke.rs");
    let renderer = include_str!("../../../crates/wgpu/src/tests/native_smoke.rs");
    for (file, source) in [("smoke.rs", facade), ("native_smoke.rs", renderer)] {
        assert!(
            source.contains(MAIN_THREAD_REQUIRED),
            "{file} no longer prints {MAIN_THREAD_REQUIRED:?}"
        );
    }
    let timing = include_str!("../../../crates/wgpu/src/tests/pass_timing_probe.rs");
    assert!(
        timing.contains(TIMESTAMPS_REQUIRED),
        "pass_timing_probe.rs no longer prints {TIMESTAMPS_REQUIRED:?}"
    );
    let text_modes = include_str!("../../../crates/wgpu/src/tests/cpu_parity.rs");
    for (file, source) in [("native_smoke.rs", renderer), ("cpu_parity.rs", text_modes)] {
        assert!(
            source.contains(&format!("\"{HARDWARE}{{:?}}; ")),
            "{file} no longer prints the adapter as {HARDWARE:?} followed by `;`"
        );
    }
}

#[test]
fn adapters_are_read_from_every_check_that_prints_one() {
    let output: Vec<String> = [
        "running 1 test",
        "Hardware: AdapterInfo { name: \"GPU A\" }; pixel (1, 2) RGBA [0, 0, 0, 255]",
        "LineMask: 12 differing pixels",
        "Hardware: AdapterInfo { name: \"GPU B\" }; text modes",
        "test result: ok",
    ]
    .map(String::from)
    .into();
    let found: Vec<String> = adapters(&output).collect();
    assert_eq!(
        found,
        [
            "AdapterInfo { name: \"GPU A\" }",
            "AdapterInfo { name: \"GPU B\" }"
        ]
    );
    assert_eq!(adapters(&["no adapter here".to_owned()]).count(), 0);
}

fn test_check(name: &str) -> Check {
    Check::Test {
        binary: TestBinary {
            package: "pert-ui".into(),
            kind: "lib".into(),
            target: "pert_ui".into(),
            executable: PathBuf::from("/w/target/debug/deps/pert_ui-1"),
            directory: PathBuf::from("/w/crates/ui"),
        },
        name: name.into(),
    }
}

fn selected(arguments: &[&str]) -> Option<(Vec<String>, Vec<String>)> {
    let checks = vec![
        test_check("platform::smoke::clipboard_round_trip"),
        test_check("platform::smoke::resize"),
        Check::WorkspaceRestart,
        Check::GalleryInteractions,
    ];
    let options = parse(arguments).expect("valid arguments");
    select(checks, &options).map(|(run, skipped)| (run.iter().map(Check::label).collect(), skipped))
}

#[test]
fn without_filters_every_check_is_selected() {
    let (run, skipped) = selected(&[]).expect("checks selected");
    assert_eq!(
        run,
        [
            "pert-ui::platform::smoke::clipboard_round_trip",
            "pert-ui::platform::smoke::resize",
            WORKSPACE_RESTART,
            INTERACTIONS,
        ]
    );
    assert!(skipped.is_empty(), "{skipped:?}");
}

#[test]
fn name_filters_select_matching_labels_and_skip_the_rest_with_a_reason() {
    let (run, skipped) = selected(&["resize", "workspace"]).expect("checks selected");
    assert_eq!(run, ["pert-ui::platform::smoke::resize", WORKSPACE_RESTART]);
    assert_eq!(
        skipped,
        [
            "SKIPPED     pert-ui::platform::smoke::clipboard_round_trip: \
                 not selected by the name filters",
            "SKIPPED     pert-ui-gallery::interaction_check: \
                 not selected by the name filters",
        ]
    );
}

#[test]
fn skip_clipboard_leaves_out_the_clipboard_check_with_its_reason() {
    let (run, skipped) = selected(&["--skip-clipboard"]).expect("checks selected");
    assert_eq!(
        run,
        [
            "pert-ui::platform::smoke::resize",
            WORKSPACE_RESTART,
            INTERACTIONS
        ]
    );
    assert_eq!(
        skipped,
        [
            "SKIPPED     pert-ui::platform::smoke::clipboard_round_trip: \
                 left out by --skip-clipboard"
        ]
    );
}

#[test]
fn no_matching_check_selects_nothing() {
    assert_eq!(selected(&["no-such-check"]), None);
    assert_eq!(selected(&["--skip-clipboard", "clipboard"]), None);
}

fn parse(arguments: &[&str]) -> Result<Options, String> {
    options(arguments.iter().map(OsString::from))
}

#[test]
fn options_default_and_combine() {
    assert_eq!(
        parse(&[]),
        Ok(Options {
            help: false,
            list: false,
            skip_clipboard: false,
            timeout: DEFAULT_TIMEOUT,
            filters: Vec::new(),
        })
    );
    let options = parse(&[
        "--list",
        "resize",
        "--skip-clipboard",
        "--timeout",
        "7",
        "gpu",
    ])
    .expect("valid arguments");
    assert!(options.list && options.skip_clipboard && !options.help);
    assert_eq!(options.timeout, Duration::from_secs(7));
    assert_eq!(options.filters, ["resize", "gpu"]);
    assert!(parse(&["--help"]).expect("help").help);
}

#[test]
fn options_reject_invalid_arguments() {
    for arguments in [
        &["--timeout"][..],
        &["--timeout", "0"],
        &["--timeout", "-3"],
        &["--timeout", "soon"],
        &["--bogus"],
    ] {
        assert!(parse(arguments).is_err(), "{arguments:?} was accepted");
    }
    assert_eq!(
        parse(&["--verbose"]),
        Err("unknown option --verbose".into())
    );
}

#[cfg(unix)]
#[test]
fn options_reject_arguments_that_are_not_unicode() {
    use std::os::unix::ffi::OsStringExt;
    let argument = OsString::from_vec(vec![b'x', 0xff]);
    assert!(options([argument]).is_err());
}

/// A command that runs `script` in the platform shell.
fn shell(script: &str) -> Command {
    if cfg!(windows) {
        let mut command = Command::new("cmd");
        command.args(["/C", script]);
        command
    } else {
        let mut command = Command::new("sh");
        command.args(["-c", script]);
        command
    }
}

/// A process that waits far longer than any timeout in these tests, itself
/// rather than through a shell, so killing it ends it.
fn sleeper() -> Command {
    if cfg!(windows) {
        let mut command = Command::new("ping");
        command.args(["-n", "60", "127.0.0.1"]);
        command
    } else {
        let mut command = Command::new("sleep");
        command.arg("60");
        command
    }
}

const LONG: Duration = Duration::from_secs(30);

#[test]
fn a_successful_process_passes_with_its_output() {
    let execution = execute(&mut shell("echo ready"), LONG).expect("runs");
    assert!(matches!(execution.finish, Finish::Exited(status) if status.success()));
    assert_eq!(execution.output, ["ready"]);
    assert!(matches!(process_outcome(&execution), Outcome::Passed(_)));
}

#[test]
fn a_failing_process_fails() {
    let outcome = run(&mut shell("exit 1"), LONG, process_outcome);
    assert!(matches!(outcome, Outcome::Failed(_)), "{outcome:?}");
}

#[test]
fn a_process_past_its_timeout_is_killed_and_never_passes() {
    let limit = Duration::from_millis(300);
    let start = Instant::now();
    let execution = execute(&mut sleeper(), limit).expect("runs");
    assert!(start.elapsed() < LONG, "the sleeper was not killed");
    assert!(matches!(execution.finish, Finish::TimedOut(at) if at == limit));
    assert_eq!(process_outcome(&execution), Outcome::TimedOut(limit));
    assert_eq!(test_outcome(&execution, false), Outcome::TimedOut(limit));
    let outcome = run(&mut sleeper(), limit, process_outcome);
    assert_eq!(outcome, Outcome::TimedOut(limit));
}

#[cfg(unix)]
#[test]
fn a_hidden_gallery_probe_fails_immediately_with_its_cause() {
    let start = Instant::now();
    let execution = execute(
        &mut shell("echo 'Interaction interrupted: hidden window'; while :; do :; done"),
        LONG,
    )
    .expect("runs");
    assert!(start.elapsed() < Duration::from_secs(5));
    assert!(matches!(
        process_outcome(&execution),
        Outcome::Failed(reason) if reason == "Interaction interrupted: hidden window"
    ));
}

#[test]
fn a_missing_program_fails_to_start() {
    let mut command = Command::new("pert-ui-native-checks-no-such-program");
    assert!(execute(&mut command, LONG).is_err());
    let outcome = run(&mut command, LONG, process_outcome);
    assert!(
        matches!(&outcome, Outcome::Failed(reason) if reason.starts_with("could not run")),
        "{outcome:?}"
    );
}

fn exited(script: &str, output: &[&str]) -> Execution {
    let mut execution = execute(&mut shell(script), LONG).expect("runs");
    execution.output = output.iter().map(|line| (*line).to_owned()).collect();
    execution
}

#[test]
fn a_test_passes_only_when_exactly_one_test_passed() {
    let one = exited(
        "exit 0",
        &[
            "running 1 test",
            "test result: ok. 1 passed; 0 failed; 0 ignored; 0 measured; 4 filtered out; finished in 0.20s",
        ],
    );
    assert!(matches!(test_outcome(&one, false), Outcome::Passed(_)));
    let none = exited(
        "exit 0",
        &[
            "running 0 tests",
            "test result: ok. 0 passed; 0 failed; 0 ignored; 0 measured; 5 filtered out; finished in 0.00s",
        ],
    );
    assert!(matches!(test_outcome(&none, false), Outcome::Failed(_)));
    let silent = exited("exit 0", &[]);
    assert!(matches!(test_outcome(&silent, false), Outcome::Failed(_)));
    let failed = exited(
        "exit 101",
        &["test result: FAILED. 0 passed; 1 failed; 0 ignored; 0 measured; 4 filtered out"],
    );
    assert!(matches!(test_outcome(&failed, false), Outcome::Failed(_)));
}

#[test]
fn the_main_thread_limitation_is_unsupported_only_on_macos() {
    let denied = exited(
        "exit 101",
        &[
            "Error: EventLoop(\"macOS native tests need the process main thread, which libtest does not provide\")",
            "test result: FAILED. 0 passed; 1 failed; 0 ignored; 0 measured; 4 filtered out",
        ],
    );
    assert!(matches!(
        test_outcome(&denied, true),
        Outcome::Unsupported(_)
    ));
    assert!(matches!(test_outcome(&denied, false), Outcome::Failed(_)));
}

#[test]
fn a_probe_without_timestamp_queries_is_unsupported_not_failed() {
    let failed = "test result: FAILED. 0 passed; 1 failed; 0 ignored; 0 measured; 4 filtered out";
    let missing = exited(
        "exit 101",
        &[&format!("Error: \"{TIMESTAMPS_REQUIRED}\""), failed],
    );
    assert!(matches!(
        test_outcome(&missing, false),
        Outcome::Unsupported(_)
    ));
    let other = exited(
        "exit 101",
        &[
            "Error: \"the pass's end timestamp precedes its beginning\"",
            failed,
        ],
    );
    assert!(matches!(test_outcome(&other, false), Outcome::Failed(_)));
}

#[test]
fn build_messages_yield_test_binaries_and_dependency_versions() {
    let mut build = Build::default();
    for line in [
        r#"{"reason":"compiler-artifact","package_id":"registry+https://github.com/rust-lang/crates.io-index#winit@0.30.13","manifest_path":"/r/winit/Cargo.toml","target":{"kind":["lib"],"name":"winit"},"executable":null}"#,
        r#"{"reason":"compiler-artifact","package_id":"path+file:///w/crates/ui#pert-ui@0.2.22","manifest_path":"/w/crates/ui/Cargo.toml","target":{"kind":["lib"],"name":"pert_ui"},"executable":"/w/target/debug/deps/pert_ui-1"}"#,
        r#"{"reason":"compiler-artifact","package_id":"path+file:///w/crates/ui#pert-ui@0.2.22","manifest_path":"/w/crates/ui/Cargo.toml","target":{"kind":["test"],"name":"windows"},"executable":"/w/target/debug/deps/windows-2"}"#,
        r#"{"reason":"build-finished","success":true}"#,
    ] {
        build.record(&serde_json::from_str(line).expect("valid JSON"));
    }
    assert_eq!(
        build.versions,
        BTreeMap::from([("winit".into(), BTreeSet::from(["0.30.13".into()]))])
    );
    let labels: Vec<_> = build
        .executables
        .iter()
        .map(|binary| {
            assert_eq!(binary.package, "pert-ui");
            assert_eq!(binary.directory, Path::new("/w/crates/ui"));
            Check::Test {
                binary: binary.clone(),
                name: "case".into(),
            }
            .label()
        })
        .collect();
    assert_eq!(labels, ["pert-ui::case", "pert-ui/tests/windows::case"]);
}

#[test]
fn package_names_come_from_either_package_id_form() {
    assert_eq!(
        package_name("path+file:///w/apps/gallery#pert-ui-gallery@0.2.22").as_deref(),
        Some("pert-ui-gallery")
    );
    assert_eq!(
        package_name("path+file:///w/crates/wgpu#pert-ui-wgpu@0.2.22").as_deref(),
        Some("pert-ui-wgpu")
    );
    assert_eq!(
        package_name("path+file:///w/crates/example#0.2.22").as_deref(),
        Some("example")
    );
    assert_eq!(package_name("no fragment"), None);
}

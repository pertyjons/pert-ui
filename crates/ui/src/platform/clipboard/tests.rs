use super::*;

#[test]
fn arboard_failures_keep_their_class() {
    let unknown = || arboard::Error::Unknown {
        description: "X11 server connection timed out".into(),
    };
    for (error, reading, expected) in [
        (
            arboard::Error::ContentNotAvailable,
            true,
            ClipboardError::NoText,
        ),
        (
            arboard::Error::ConversionFailure,
            true,
            ClipboardError::NoText,
        ),
        (
            arboard::Error::ConversionFailure,
            false,
            ClipboardError::Failed(arboard::Error::ConversionFailure.to_string()),
        ),
        (
            arboard::Error::ClipboardNotSupported,
            false,
            ClipboardError::Unavailable,
        ),
        (
            arboard::Error::ClipboardOccupied,
            true,
            ClipboardError::Busy,
        ),
        (
            arboard::Error::ClipboardOccupied,
            false,
            ClipboardError::Busy,
        ),
        (
            unknown(),
            true,
            ClipboardError::Failed("X11 server connection timed out".into()),
        ),
    ] {
        assert_eq!(classify(&error, reading), expected, "{error:?}");
    }
}

#[test]
fn connection_failures_keep_their_cause() {
    assert_eq!(
        connection_failure(&arboard::Error::ClipboardNotSupported),
        ClipboardError::Unavailable
    );
    assert_eq!(
        connection_failure(&arboard::Error::Unknown {
            description: "could not connect to the X11 server".into(),
        }),
        ClipboardError::Failed("could not connect to the X11 server".into())
    );
}

/// Round-trips the real desktop clipboard through the installed adapter.
///
/// Opt-in, because it needs a desktop session and takes ownership of the
/// user's clipboard for the duration of the test. It is the only check that
/// distinguishes a working backend from one whose protocol the compositor
/// does not implement, which compiles and silently does nothing.
#[test]
#[ignore = "requires a native desktop session and takes over the clipboard"]
fn native_clipboard_round_trips_text() {
    let mut clipboard = NativeClipboard::new();
    let payload = "pert-ui clipboard round trip";
    clipboard
        .write_text(payload)
        .expect("the desktop clipboard must accept text");
    assert_eq!(
        clipboard
            .read_text()
            .expect("written text must be readable back"),
        payload
    );
}

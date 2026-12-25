//! Checks an application's tests can make about an interactive layout, written
//! with the public API only.
//!
//! Each module answers one question and holds helpers a test can copy:
//!
//! - `placement`: is a control in view, scrolled away, covered or not laid
//!   out yet, and which component receives a press there?
//! - `gestures`: does a cancelled or abandoned drag leave anything behind, and
//!   do hover and scrolling reach only what is under the pointer?
//! - `alignment`: are two controls aligned and spaced as intended, at any
//!   zoom?
//! - `painted`: do the rectangles reported for parts a component paints
//!   itself match where it reacts, when zoomed, cut off and detached?
//! - `text`: does a label fit, wrap, end in an ellipsis or get cut off?
//! - `snapshots`: which values changed between two inspections, and which
//!   components were replaced?
//! - `captures`: is the image of one component the same as before? Needs the
//!   `cpu` feature and is skipped without it.
//! - `replay`: can recorded input be replayed in a fresh interface without
//!   going to the wrong control or revealing concealed text?
//!
//! What a good layout is remains the application's decision: the helpers
//! report facts, and the tolerance and the accepted kinds of text are the
//! caller's.
//!
//! The example runs without a window:
//! `cargo run -p pert-ui --example layout_checks --features cpu`.
mod alignment;
#[cfg(feature = "cpu")]
mod captures;
mod fixture;
mod gestures;
mod painted;
mod placement;
mod replay;
mod snapshots;
mod text;

/// The result of a check, with whichever error stopped it.
type Checked<T = ()> = Result<T, Box<dyn std::error::Error>>;

/// A check's name and the function that makes it.
type Check = (&'static str, fn() -> Checked);

fn main() -> Checked {
    let checks: &[Check] = &[
        ("placement", placement::check),
        ("gestures", gestures::check),
        ("alignment", alignment::check),
        ("painted", painted::check),
        ("text", text::check),
        ("snapshots", snapshots::check),
        #[cfg(feature = "cpu")]
        ("captures", captures::check),
        ("replay", replay::check),
    ];
    for (name, check) in checks {
        check().map_err(|error| format!("{name}: {error}"))?;
        println!("{name}: passed");
    }
    if cfg!(not(feature = "cpu")) {
        println!("captures: skipped, needs the cpu feature");
    }
    Ok(())
}

//! The decimals a person's edit of a continuous value keeps.
//!
//! Control positions are `f32`, so a value computed from one carries digits that
//! nobody chose. These functions leave those digits out.

/// Most decimals a value can be rounded to.
pub(crate) const MAX: u8 = 15;
/// Digits of an `f32` that a computed value can rely on, as a share of it.
const RELIABLE: f64 = 1e-6;
/// A scaled value from here on has no digits left to round.
const WHOLE: f64 = 1e12;

/// `value` as the decimal it is written as: 0.8 rather than 0.800000011920929,
/// which is the same `f32`.
pub(crate) fn written(value: f32) -> f64 {
    value.to_string().parse().unwrap_or(f64::from(value))
}

fn scale(decimals: u8) -> f64 {
    10_u64.pow(u32::from(decimals.min(MAX))) as f64
}

/// The largest error of `scaled`, which has been parsed and multiplied: 1.005
/// scales to 100.49999999999999.
fn error(scaled: f64) -> f64 {
    scaled.abs() * 4.0 * f64::EPSILON
}

/// `value` moved to the number with this many decimals that `whole` picks when
/// it is given the value in units of the last one. Never `-0`.
fn on_grid(value: f64, decimals: u8, whole: impl Fn(f64) -> f64) -> f64 {
    let scale = scale(decimals);
    let scaled = value * scale;
    if !scaled.is_finite() || scaled.abs() >= WHOLE {
        return value;
    }
    whole(scaled) / scale + 0.0
}

/// `value` with this many decimals, a half away from zero.
pub(crate) fn round(value: f64, decimals: u8) -> f64 {
    on_grid(value, decimals, |scaled| {
        let whole = (scaled.abs() + error(scaled) + 0.5).floor();
        whole.copysign(scaled)
    })
}

/// The nearest number with this many decimals above `value`, or below it.
pub(crate) fn next(value: f64, decimals: u8, up: bool) -> f64 {
    on_grid(value, decimals, |scaled| {
        if up {
            (scaled + error(scaled)).floor() + 1.0
        } else {
            (scaled - error(scaled)).ceil() - 1.0
        }
    })
}

/// The value a pointer sets near `value`, in a domain where `change` gives the
/// distance from a value to that of the neighboring position. It has the fewest
/// decimals that keep such neighbors apart.
///
/// The number of decimals is chosen for a whole rounding interval, not for the
/// value in it. The ends of an interval are numbers of the next finer grid, so
/// what is rounded finer inside one stays inside it, and a greater value never
/// gives a smaller result where the number of decimals changes.
pub(crate) fn for_pointer(value: f64, change: impl Fn(f64) -> f64) -> f64 {
    for decimals in 0..=MAX {
        let unit = 1.0 / scale(decimals);
        let rounded = round(value, decimals);
        let apart = |edge: f64| {
            let size = change(edge).max(edge.abs() * RELIABLE);
            size >= unit * (1.0 - 1e-6)
        };
        if apart(rounded - unit / 2.0) && apart(rounded + unit / 2.0) {
            return rounded;
        }
    }
    value
}

/// Decimals for a step of its own size to `value`: one digit more than the
/// step's first. `None` if that is more than [`MAX`], and for no step at zero.
pub(crate) fn for_step(step: f64, value: f64) -> Option<u8> {
    let size = (step.abs() / 10.0).max(value.abs() * RELIABLE);
    if !size.is_finite() || size <= 0.0 {
        return None;
    }
    // The margin keeps 0.01, whose logarithm may round either way, at two.
    let decimals = (-size.log10() - 1e-6).ceil().max(0.0);
    (decimals <= f64::from(MAX)).then_some(decimals as u8)
}

/// Decimals for a step that is as large everywhere in the range: those of
/// [`for_step`], and up to two more if they write it exactly, as 1.25 needs.
pub(crate) fn for_even_step(step: f64, value: f64) -> Option<u8> {
    let decimals = for_step(step, value)?;
    let exact = (decimals..=decimals.saturating_add(2).min(MAX)).find(|decimals| {
        if value.abs() * RELIABLE > 1.0 / scale(*decimals) {
            return false;
        }
        let scaled = step.abs() * scale(*decimals);
        (scaled - scaled.round()).abs() <= scaled * RELIABLE
    });
    Some(exact.unwrap_or(decimals))
}

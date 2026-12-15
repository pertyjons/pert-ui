//! What a tick means in this application: bars of four beats. The grid only
//! sees the numbers that come out of here.
use crate::timeline::Mark;
use pert_ui::AxisMapping;

pub const BEAT: i64 = 960;
pub const BAR: i64 = 4 * BEAT;
pub const SIXTEENTH: i64 = BEAT / 4;
/// The document's length in ticks, far below the 2^53 where `f64` stops
/// telling neighbouring integers apart.
pub const LENGTH: i64 = 256 * BAR;

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum Snap {
    Bar,
    Beat,
    Sixteenth,
    Off,
}

impl Snap {
    pub const ALL: [(Self, &str, &str); 4] = [
        (Self::Bar, "bar", "Bar"),
        (Self::Beat, "beat", "Beat"),
        (Self::Sixteenth, "sixteenth", "Sixteenth"),
        (Self::Off, "off", "Off"),
    ];
    /// The nearest position of this grid; halfway rounds later.
    pub fn apply(self, tick: i64) -> i64 {
        if self == Self::Off {
            return tick;
        }
        let step = self.step();
        (tick + step / 2).div_euclid(step) * step
    }
    /// How far a step command moves the playhead.
    pub fn step(self) -> i64 {
        match self {
            Self::Bar => BAR,
            Self::Beat => BEAT,
            Self::Sixteenth | Self::Off => SIXTEENTH,
        }
    }
    /// The first step after a position, or the last one before it.
    pub fn beside(self, position: f64, forward: bool) -> i64 {
        let step = self.step();
        let steps = position / step as f64;
        let index = if forward {
            steps.floor() as i64 + 1
        } else {
            steps.ceil() as i64 - 1
        };
        (index * step).clamp(0, LENGTH)
    }
}

/// Bar, beat and sixteenth, each counted from one, and the ticks past it.
pub fn position(tick: i64) -> String {
    let rest = tick % SIXTEENTH;
    let rest = if rest == 0 {
        String::new()
    } else {
        format!("+{rest}")
    };
    format!(
        "{}.{}.{}{rest}",
        tick / BAR + 1,
        tick % BAR / BEAT + 1,
        tick % BEAT / SIXTEENTH + 1
    )
}

/// The same with a fixed width, for a readout that runs.
pub fn clock(tick: i64) -> String {
    format!(
        "{:03}.{}.{}.{:03}",
        tick / BAR + 1,
        tick % BAR / BEAT + 1,
        tick % BEAT / SIXTEENTH + 1,
        tick % SIXTEENTH
    )
}

/// A length in the musician's terms: whole bars, or a fraction of one.
pub fn length(ticks: i64) -> String {
    if ticks > 0 && ticks % BAR == 0 {
        return match ticks / BAR {
            1 => "1 bar".into(),
            bars => format!("{bars} bars"),
        };
    }
    let (mut divisor, mut rest) = (BAR, ticks);
    while rest != 0 {
        (divisor, rest) = (rest, divisor % rest);
    }
    match BAR / divisor {
        parts @ 1..=64 => format!("{}/{parts}", ticks / divisor),
        _ => format!("{ticks} ticks"),
    }
}

/// Ticks per second at a tempo in beats per minute.
pub fn rate(tempo: i64) -> f64 {
    tempo as f64 * BEAT as f64 / 60.0
}

/// Lines at least 10 pixels apart, labelled at least 56 pixels apart.
/// Keep the right boundary exclusive where adjacent pages meet.
pub fn marks(axis: AxisMapping, width: f64) -> Vec<Mark> {
    let steps = [
        SIXTEENTH,
        BEAT,
        BAR,
        2 * BAR,
        4 * BAR,
        8 * BAR,
        16 * BAR,
        32 * BAR,
        64 * BAR,
        128 * BAR,
        LENGTH,
    ]
    .map(|step| step as f64);
    let label = axis.tick_step_from(56., &steps).unwrap_or(LENGTH as f64) as i64;
    let (_, end) = axis.visible(width);
    axis.ticks_from(width, 10., &steps)
        .map(|tick| tick as i64)
        .take_while(|tick| *tick <= LENGTH && (*tick as f64) < end)
        .map(|tick| Mark {
            tick,
            strong: tick % label.max(BEAT) == 0,
            label: (tick % label == 0).then(|| match label {
                SIXTEENTH => position(tick),
                BEAT => format!("{}.{}", tick / BAR + 1, tick % BAR / BEAT + 1),
                _ => (tick / BAR + 1).to_string(),
            }),
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn ruler_spacing_and_page_boundaries() {
        for step in [SIXTEENTH, BEAT, BAR, 2 * BAR] {
            let origin = LENGTH - 4 * step;
            let axis = AxisMapping::new(origin as f64, 10.0 / step as f64).unwrap();
            let ticks: Vec<_> = marks(axis, 40.).into_iter().map(|mark| mark.tick).collect();
            assert_eq!(
                ticks,
                [origin, origin + step, origin + 2 * step, origin + 3 * step]
            );
        }
    }

    #[test]
    fn snapping_rounds_to_the_nearest_position() {
        assert_eq!(Snap::Sixteenth.apply(119), 0);
        assert_eq!(Snap::Sixteenth.apply(120), 240);
        assert_eq!(Snap::Bar.apply(BAR + 1), BAR);
        assert_eq!(Snap::Off.apply(7), 7);
    }

    #[test]
    fn steps_go_to_the_neighbouring_positions() {
        assert_eq!(Snap::Beat.beside(0.0, true), BEAT);
        assert_eq!(Snap::Beat.beside(BEAT as f64, true), 2 * BEAT);
        assert_eq!(Snap::Beat.beside(BEAT as f64, false), 0);
        assert_eq!(Snap::Beat.beside(BEAT as f64 + 0.5, false), BEAT);
        assert_eq!(Snap::Bar.beside(0.0, false), 0);
        assert_eq!(Snap::Off.beside(LENGTH as f64, true), LENGTH);
        assert_eq!(clock(BAR + 241), "002.1.2.001");
        assert_eq!(rate(120), 1920.0);
    }

    #[test]
    fn lengths_are_named_like_notes() {
        let names = [2 * BAR, BAR, BEAT, BEAT / 2, 3 * SIXTEENTH, BAR + BEAT, 7].map(length);
        let expected = ["2 bars", "1 bar", "1/4", "1/8", "3/16", "5/4", "7 ticks"];
        assert_eq!(names, expected);
    }

    #[test]
    fn marks_keep_their_distance_at_every_zoom() {
        for scale in [0.0005, 0.004, 0.03, 0.4] {
            let axis = AxisMapping::new(1234.5, scale).unwrap();
            let marks = marks(axis, 900.0);
            assert!(marks.len() <= 91, "{scale}: {}", marks.len());
            for pair in marks.windows(2) {
                assert!((pair[1].tick - pair[0].tick) as f64 * scale >= 10.0);
            }
            assert!(marks.iter().any(|mark| mark.label.is_some()));
        }
        assert_eq!(position(BAR + BEAT + SIXTEENTH), "2.2.2");
        assert_eq!(position(BAR + 1), "2.1.1+1");
    }
}

use super::*;

#[test]
fn accepts_the_documented_range_and_rejects_everything_else() {
    for hertz in [1.0, 59.94, 1000.0] {
        assert_eq!(
            PresentationRate::new(hertz).map(PresentationRate::hertz),
            Ok(hertz)
        );
    }
    for hertz in [
        0.0,
        0.999,
        -60.0,
        1000.001,
        f64::NAN,
        f64::INFINITY,
        f64::NEG_INFINITY,
    ] {
        assert_eq!(
            PresentationRate::new(hertz),
            Err(RuntimeError::InvalidPresentationRate),
            "{hertz}"
        );
    }
    let interval = PresentationRate::new(1000.0).map(PresentationRate::interval);
    assert_eq!(interval, Ok(Duration::from_millis(1)));
}

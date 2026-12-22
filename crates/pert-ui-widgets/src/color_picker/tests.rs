use super::*;

#[test]
fn hsv_round_trips_every_primary_and_keeps_open_components() {
    for hex in [
        "#ff0000", "#00ff00", "#0000ff", "#ffff00", "#00ffff", "#ff00ff", "#808080",
    ] {
        let color = Color::from_hex(hex).unwrap();
        let hsva = Hsva::from_color(color, DEFAULT_HSVA);
        assert_eq!(hsva.color().unwrap().to_hex(), hex);
    }
    let hint = Hsva {
        hue: 200.0,
        saturation: 0.7,
        value: 0.5,
        alpha: 1.0,
    };
    let black = Hsva::from_color(Color::from_hex("#000000").unwrap(), hint);
    assert_eq!(
        (black.hue, black.saturation, black.value),
        (200.0, 0.7, 0.0)
    );
    let gray = Hsva::from_color(Color::from_hex("#808080").unwrap(), hint);
    assert_eq!((gray.hue, gray.saturation), (200.0, 0.0));
}

#[test]
fn images_have_their_documented_extents() {
    assert_eq!(hue_image().unwrap().width(), STRIP_PIXELS);
    assert_eq!(area_image(120.0).unwrap().height(), AREA_PIXELS);
}

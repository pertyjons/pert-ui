use super::*;

fn canvas(width: u32, height: u32, scale: f64) -> Result<Canvas, FrameError> {
    let rgba = vec![0; width as usize * height as usize * 4];
    Ok(Canvas::new(&FrameImage::new(width, height, rgba)?, scale))
}

fn color(image: &FrameImage, x: u32, y: u32) -> [u8; 3] {
    let at = (y as usize * image.width() as usize + x as usize) * 4;
    let pixels = image.pixels();
    [pixels[at], pixels[at + 1], pixels[at + 2]]
}

#[test]
fn a_frame_is_drawn_where_its_component_is() -> Result<(), FrameError> {
    let mut canvas = canvas(200, 100, 2.0)?;
    let place = canvas.place([20.0, 20.0, 50.0, 15.0]);
    assert_eq!(place, [40, 40, 100, 30]);
    canvas.frame(place, 7);
    canvas.label();
    let image = canvas.finish()?;
    for (x, y) in [(40, 40), (139, 40), (40, 69), (139, 69)] {
        assert_eq!(color(&image, x, y), COLORS[0], "{x}, {y}");
    }
    for (x, y) in [(39, 45), (140, 45), (90, 55), (90, 70)] {
        assert_eq!(color(&image, x, y), [0; 3], "{x}, {y}");
    }
    // The label is above, with the top line of a 7 in white.
    assert_eq!(color(&image, 41, 13), COLORS[0]);
    assert_eq!(color(&image, 45, 17), [255; 3]);
    assert_eq!(color(&image, 45, 30), COLORS[0]);
    Ok(())
}

/// Whatever is asked for, drawing stays inside the image.
#[test]
fn marks_at_the_edges_stay_inside() -> Result<(), FrameError> {
    let mut canvas = canvas(30, 20, 1.0)?;
    for area in [
        [-10.0, -10.0, 100.0, 100.0],
        [29.5, 19.5, 5.0, 5.0],
        [0.0, 0.0, 0.2, 0.2],
        [500.0, 500.0, 10.0, 10.0],
    ] {
        let place = canvas.place(area);
        assert!(place[0] + place[2] <= 30 && place[1] + place[3] <= 20);
        canvas.frame(place, u64::MAX);
    }
    canvas.label();
    canvas.finish().map(drop)
}

#[test]
fn numbers_avoid_each_other() {
    assert!(overlap([0, 0, 10, 10], [9, 9, 10, 10]));
    assert!(!overlap([0, 0, 10, 10], [10, 0, 10, 10]));
}

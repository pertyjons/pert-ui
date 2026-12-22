use super::*;
#[test]
fn clipping_interpolates_in_screen_space_before_narrowing() -> Result<(), DrawError> {
    let x = Window::new(Scale::Log, 10., 100.)?.map(100.)?;
    let y = Window::new(Scale::Linear, -1., 1.)?.map(300.)?;
    let rect = Rect::new(0., 0., 100., 300.)?;
    let points = vertices(&[(1., -1.), (1000., 1.)], x, y, rect, 4.)?;
    assert_eq!(points, [Point::new(-4., 204.)?, Point::new(104., 96.)?]);
    let offset = Rect::new(20., 10., 100., 300.)?;
    let points = vertices(&[(1., -1.), (1000., 1.)], x, y, offset, 6.5)?;
    assert_eq!(
        points,
        [Point::new(13.5, 216.5)?, Point::new(126.5, 103.5)?]
    );
    Ok(())
}

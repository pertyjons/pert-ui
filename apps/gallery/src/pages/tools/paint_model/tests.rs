use super::*;

#[test]
fn every_surface_has_one_place_in_the_table() {
    for &role in PaintRole::ALL {
        let places: Vec<_> = FAMILIES
            .iter()
            .flat_map(|(group, rows)| rows.iter().map(move |row| (*group, row)))
            .filter(|(_, (_, states))| states.contains(&Some(role)))
            .collect();
        assert_eq!(places.len(), 1, "{role:?}");
        if let Some(group) = role.group() {
            assert_eq!(places[0].0, group, "{role:?}");
        }
    }
}
#[test]
fn quick_starts_survive_the_theme_and_keep_state_feedback() {
    for (key, _, recipe) in quick_starts().unwrap() {
        assert_eq!(Recipe::read(&recipe.paint().unwrap()), recipe, "{key}");
        assert!(
            recipe
                .stops
                .iter()
                .any(|(_, source)| matches!(source.kind(), ThemeSourceKind::Base(_))),
            "{key} follows the state's color somewhere"
        );
    }
}
#[test]
fn stops_stay_ordered_when_dragged_past_each_other() {
    let tone = |v| ThemeSource::base_tone(v).unwrap();
    let mut recipe = Recipe::new(
        Shape::across(1., 0.),
        [(0., tone(0.1)), (0.5, tone(0.2)), (1., tone(0.3))],
    );
    assert_eq!(recipe.move_stop(0, 0.7), 1);
    assert_eq!(
        recipe.stops,
        [(0.5, tone(0.2)), (0.7, tone(0.1)), (1., tone(0.3))]
    );
    assert_eq!(recipe.move_stop(1, -4.), 0);
    assert_eq!(recipe.add_stop(0.9), 2);
    assert_eq!(recipe.stops[2], (0.9, tone(0.3)));
    recipe.reverse();
    assert!(recipe.stops.windows(2).all(|pair| pair[0].0 <= pair[1].0));
    assert!(recipe.paint().is_ok());
}
#[test]
fn a_fixed_angle_is_recognized_and_rebuilt() {
    let center = Place::at(0.5, 0.25);
    let shape = Shape::from_fixed(center, [30., -12.]);
    assert_eq!(shape.fixed(), Some((center, [30., -12.])));
    assert_eq!(Shape::across(1., 1.).fixed(), None);
}

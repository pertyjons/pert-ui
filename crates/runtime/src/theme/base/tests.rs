use super::*;

fn srgb([red, green, blue]: [u8; 3]) -> OpaqueColor {
    OpaqueColor::try_from(Color::from_srgb8(red, green, blue, 255)).unwrap()
}

/// Every role gets a color of its own, so the built-in fallback, whose
/// luminance need not fit the base, is never used.
#[test]
fn every_role_is_solved_for_any_accepted_base() {
    let mut solved = 0;
    for ground in (0..=255).step_by(15) {
        for tint in [[0, 0, 0], [0, 0, 40], [40, 0, 0]] {
            let background = srgb(tint.map(|add: u8| add.max(ground)));
            for text in (0..=255).step_by(5) {
                let text = srgb([text; 3]);
                if background.contrast_ratio(text) < MINIMUM_CONTRAST {
                    continue;
                }
                let mode = mode(background, text);
                for accent in [[0; 3], [128; 3], [255, 0, 0], [0, 0, 255], [255; 3]] {
                    let colors = try_generate(mode, background, text, srgb(accent));
                    assert!(
                        colors.iter().all(Option::is_some),
                        "{background:?} {accent:?}"
                    );
                    solved += 1;
                }
            }
        }
    }
    assert!(solved > 500, "{solved}");
}

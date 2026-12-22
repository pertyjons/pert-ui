use super::*;
use crate::tooling::validation::development::take_test_log;

#[test]
fn the_reference_laid_out_in_a_viewport_reports_no_overlap() {
    struct Caption;
    impl crate::Component for Caption {
        fn update(&mut self, _: &mut crate::UpdateContext) -> Result<(), RuntimeError> {
            Ok(())
        }
        fn measure(
            &self,
            _: &crate::MeasureContext<'_>,
            _: crate::Constraints,
        ) -> Result<crate::Size, RuntimeError> {
            Ok(crate::Size::new(60.0, 20.0)?)
        }
    }
    let _ = take_test_log();
    let mut ui = crate::text::fonts::test_runtime();
    ui.set_viewport(crate::Viewport::new(200.0, 100.0, 1.0).unwrap())
        .unwrap();
    let caption = || Element::new("caption", Caption);
    let result = check_redescription(&mut ui, caption(), caption(), caption()).unwrap();
    assert_eq!(ui.key(&result.component).unwrap(), "caption");
    assert_eq!(take_test_log(), "", "no validation output");
}

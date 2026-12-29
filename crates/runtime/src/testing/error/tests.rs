use super::{RefusedReveal, TestError};
use crate::ApplicationError;

#[test]
fn an_application_error_carries_a_driver_error() {
    let error = TestError::NotRevealed {
        key: "save".into(),
        refusal: RefusedReveal::Hidden { component: 7 },
    };
    // Compiles only while `TestError` is `Send + Sync`.
    let carried = ApplicationError::new(error.clone());
    assert_eq!(carried.downcast_ref::<TestError>(), Some(&error));
    assert_eq!(
        error.to_string(),
        "`save` could not be revealed: component 7 is hidden explicitly"
    );
}

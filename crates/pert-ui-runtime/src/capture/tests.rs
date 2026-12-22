use super::*;

/// The refusal a test meets without a capture host names the call that
/// declares support and the CPU renderer's route.
#[test]
fn unsupported_names_the_declaration_and_the_cpu_route() {
    assert_eq!(
        CaptureError::Unsupported.to_string(),
        "this host does not render captures; a host that renders them calls \
             `Runtime::set_capture_support(true)`, and a test without a display does that \
             and then serves them with `CpuRenderer::serve_captures` (the `cpu` feature)"
    );
}

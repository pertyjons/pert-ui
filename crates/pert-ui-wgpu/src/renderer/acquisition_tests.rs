use crate::{Frame, renderer::acquired};

#[test]
fn acquisition_device_error_allows_notification_before_retry() {
    assert!(matches!(
        acquired(wgpu::CurrentSurfaceTexture::Validation),
        Err(Frame::Retry)
    ));
    assert!(matches!(
        acquired(wgpu::CurrentSurfaceTexture::Occluded),
        Err(Frame::Occluded)
    ));
    assert!(matches!(
        acquired(wgpu::CurrentSurfaceTexture::Lost),
        Err(Frame::Recreate)
    ));
}

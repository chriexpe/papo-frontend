//! Profile photo and banner from a staged picture: re-encoded from pixels at the fixed size.

use image::{ExtendedColorType, ImageEncoder};
use papo_sdk::{ImageError, OperationError, RefreshStatus};
use std::{
    future::Future,
    sync::Arc,
    task::{Context, Poll, Wake, Waker},
    thread::{self, Thread},
};

use super::{Fixture, Result, setup};

fn photo() -> Vec<u8> {
    let pixels: Vec<u8> = (0..64_u32 * 48 * 3)
        .map(|n| u8::try_from(n % 251).unwrap())
        .collect();
    let mut file = Vec::new();
    image::codecs::jpeg::JpegEncoder::new_with_quality(&mut file, 90)
        .write_image(&pixels, 64, 48, ExtendedColorType::Rgb8)
        .unwrap();
    file
}

/// Polls the public future like a foreign host, without entering any Tokio runtime.
fn on_host_thread<F: Future>(future: F) -> F::Output {
    struct HostWake(Thread);
    impl Wake for HostWake {
        fn wake(self: Arc<Self>) {
            self.0.unpark();
        }
    }
    let waker = Waker::from(Arc::new(HostWake(thread::current())));
    let mut context = Context::from_waker(&waker);
    let mut future = std::pin::pin!(future);
    loop {
        match future.as_mut().poll(&mut context) {
            Poll::Ready(value) => return value,
            Poll::Pending => thread::park(),
        }
    }
}

#[test]
fn a_host_without_a_runtime_can_prepare_and_upload_profile_images() -> Result {
    let f = Fixture::new(papo_test_server::Config::default())?;
    let (first, staged) = f.run(async {
        let (first, _, _) = setup(&f).await?;
        let staged = first
            .outgoing()
            .stage_attachment(std::io::Cursor::new(photo()))
            .await?;
        Ok::<_, Box<dyn std::error::Error>>((first, staged))
    })??;
    assert!(tokio::runtime::Handle::try_current().is_err());
    let operations = first.operations();
    let receipt = on_host_thread(operations.update_avatar_from_image(&staged, 1, None))?;
    assert_eq!(receipt.refresh, RefreshStatus::Updated);
    let user = first.account().user();
    let resources = first.subscribe_resources().borrow().clone();
    let profile = resources.profiles.get(user).ok_or("missing profile")?;
    assert_eq!(profile.avatar_format.as_deref(), Some("jpeg"));
    on_host_thread(operations.update_banner_from_image(&staged, 0, None))?;
    drop((operations, first, staged));
    f.finish()
}

/// A looping GIF of `frames` 24 × 16 frames, each a different colour.
fn animation(frames: u8) -> Vec<u8> {
    let mut file = Vec::new();
    {
        let mut encoder = image::codecs::gif::GifEncoder::new(&mut file);
        for index in 0..frames {
            let frame = image::RgbaImage::from_pixel(24, 16, image::Rgba([index * 60, 0, 0, 255]));
            encoder.encode_frame(image::Frame::new(frame)).unwrap();
        }
    }
    file
}

#[test]
fn an_animated_profile_photo_is_uploaded_as_a_gif_that_keeps_its_frames() -> Result {
    let f = Fixture::new(papo_test_server::Config::default())?;
    f.run(async {
        let (first, _, _) = setup(&f).await?;
        let staged = first
            .outgoing()
            .stage_attachment(std::io::Cursor::new(animation(3)))
            .await?;
        let crop = papo_sdk::CropRect {
            x: 4,
            y: 0,
            width: 16,
            height: 16,
        };
        first
            .operations()
            .update_avatar_from_image(&staged, 0, Some(crop))
            .await?;
        let user = first.account().user();
        let resources = first.subscribe_resources().borrow().clone();
        let profile = resources.profiles.get(user).ok_or("missing profile")?;
        assert_eq!(profile.avatar_format.as_deref(), Some("gif"));
        // What reached the server: the request's base64 picture.
        let sent = f
            .server()
            .take_operation_requests()
            .await
            .into_iter()
            .find_map(|(_, _, _, body)| body["avatar"].as_str().map(str::to_owned))
            .ok_or("no avatar request")?;
        let stored = {
            use base64::Engine;
            base64::engine::general_purpose::STANDARD.decode(sent)?
        };
        let frames = {
            use image::AnimationDecoder;
            image::codecs::gif::GifDecoder::new(std::io::Cursor::new(stored))?
                .into_frames()
                .collect_frames()?
        };
        assert_eq!(frames.len(), 3);
        assert_eq!(frames[0].buffer().dimensions(), (512, 512));
        Ok::<_, Box<dyn std::error::Error>>(())
    })??;
    f.finish()
}

#[test]
fn a_picture_that_cannot_be_prepared_sends_nothing() -> Result {
    let f = Fixture::new(papo_test_server::Config::default())?;
    f.run(async {
        let (first, _, _) = setup(&f).await?;
        let staged = first
            .outgoing()
            .stage_attachment(std::io::Cursor::new(b"%PDF-1.7".to_vec()))
            .await?;
        let refused = first
            .operations()
            .update_avatar_from_image(&staged, 0, None)
            .await;
        assert!(matches!(
            refused,
            Err(OperationError::Image(ImageError::NotAnImage))
        ));
        Ok::<_, Box<dyn std::error::Error>>(())
    })??;
    f.finish()
}

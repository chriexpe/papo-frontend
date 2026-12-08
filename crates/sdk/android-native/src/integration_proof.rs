//! Opt-in Android instrumentation input, linked into the same final image as the real SDK.
//!
//! This offers one fixed native NV12 sample to the production destination and Surface writer.
//! The Android consumer reads its `ImageReader` output, replaces destinations and call attempts,
//! and awaits the unmodified native release observer. No frame crosses `UniFFI`, no independent
//! SDK or destination registry is introduced, and no release or drain is synthesized here.
//! Capture devices, encoded transport and `MediaProjection` remain separate acceptance work.

use gstreamer as gst;
use jni::{
    JNIEnv,
    objects::JClass,
    sys::{jboolean, jlong},
};
use papo_call::CpuVideoDestination;
use papo_ffi::call_native::FfiVideoDestination;
use std::panic::catch_unwind;
use uniffi::{FfiConverterArc, ffi::Handle};

/// Consumes a guarded generated destination clone and offers a fixed dark or bright gray frame.
/// A revoked destination returns false; it can never regain the ability to publish pixels.
#[unsafe(no_mangle)]
pub extern "system" fn Java_com_papo_sdk_NativeSurfaceProof_nativeOffer(
    mut env: JNIEnv<'_>,
    _: JClass<'_>,
    destination: jlong,
    bright: jboolean,
) -> jboolean {
    if destination == 0 || (destination.cast_unsigned() & 1) != 0 {
        let _ = env.throw_new(
            "java/lang/IllegalArgumentException",
            "invalid native destination capability",
        );
        return 0;
    }
    let offered = catch_unwind(|| {
        // The private Kotlin hook transfers exactly the clone created by callWithHandle.
        // Consume it before initialization checks or any other fallible native operation.
        let handle = Handle::from_raw_unchecked(destination.cast_unsigned());
        let destination =
            <FfiVideoDestination as FfiConverterArc<papo_ffi::UniFfiTag>>::try_lift(handle)
                .map_err(|_| "invalid native destination capability")?;
        if crate::INITIALIZED.get() != Some(&true) {
            return Err("native media tools not initialized");
        }
        let native = destination
            .native_for_proof()
            .as_any()
            .downcast_ref::<CpuVideoDestination>()
            .ok_or("destination is not owned by this native image")?;
        let sample = gray_sample(bright != 0);
        Ok(native.offer(native.generation(), &sample))
    });
    match offered {
        Ok(Ok(kept)) => u8::from(kept),
        Ok(Err(reason)) => {
            let _ = env.throw_new("java/lang/IllegalStateException", reason);
            0
        }
        Err(_) => {
            let _ = env.throw_new(
                "java/lang/IllegalStateException",
                "native proof sample failed",
            );
            0
        }
    }
}

fn gray_sample(bright: bool) -> gst::Sample {
    // Width 16 has no stride padding in GStreamer's ordinary NV12 allocation layout.
    // Limited-range BT.709 maps Y=64 and Y=192 to approximately RGB 56 and RGB 205.
    let mut pixels = vec![128; 16 * 16 * 3 / 2];
    pixels[..16 * 16].fill(if bright { 192 } else { 64 });
    let buffer = gst::Buffer::from_mut_slice(pixels);
    let caps = gst::Caps::builder("video/x-raw")
        .field("format", "NV12")
        .field("width", 16i32)
        .field("height", 16i32)
        .field("framerate", gst::Fraction::new(30, 1))
        .field("colorimetry", "bt709")
        .build();
    gst::Sample::builder().buffer(&buffer).caps(&caps).build()
}

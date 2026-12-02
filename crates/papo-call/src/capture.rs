//! One open microphone, in two parts. The head is the device and its conversion. The tail is the
//! line's format, then audio processing, into the line's mixer. The tail can be rebuilt while the
//! device stays open, for a fresh processor: after the speaker changes, what it learnt of the
//! echo is wrong, and it reads noise suppression only when it starts. Which device opens, and
//! when, is `mic.rs`'s; what the processor is, `audio_processing.rs`'s.

use crate::{
    audio_processing::Processing,
    mic::pcm_caps,
    pipeline::{Branch, MediaResult, PadProbe, RequestedPad, element, filter, queue},
};
use gst::prelude::*;
use gstreamer as gst;

const CAPTURE_QUEUE_NS: u64 = 80_000_000;

pub(crate) struct Capture {
    // Dropped before the head: the tail lets go of the line (which may hold the head's thread
    // in a parked push) and of the echo reference before the device stops.
    // `None` only after a failed renewal, which the owner answers by closing the capture.
    tail: Option<Tail>,
    head: Branch,
}

/// The tail and the processor in it, if any.
struct Tail {
    branch: Branch,
    processor: Option<gst::Element>,
}

impl Capture {
    /// Opens `source` into the line's `mixer`, with processing. If only the processor fails, the
    /// microphone opens without it and `processor_failed` says so: a device must not count as
    /// failed for an optional feature.
    pub fn open(
        graph: &gst::Pipeline,
        mixer: &gst::Element,
        source: gst::Element,
        processing: &Processing,
        processor_failed: &mut bool,
    ) -> MediaResult<Self> {
        if source.has_property("preset") {
            source.set_property_from_str("preset", "voice-communication");
        }
        if source.has_property("do-timestamp") {
            source.set_property("do-timestamp", true);
        }
        let head = Branch::assemble(
            graph,
            vec![
                source,
                queue(0, CAPTURE_QUEUE_NS)?,
                element("audioconvert")?,
                element("audioresample")?,
            ],
            None,
            None,
        )?;
        let tail = Tail::attach(graph, &head.output()?, mixer, processing, processor_failed)?;
        head.start()?;
        Ok(Self {
            tail: Some(tail),
            head,
        })
    }

    /// Replaces the tail, so a fresh processor starts on the open device. Holds the device's
    /// sound meanwhile, which needs it flowing: 2 s at most.
    ///
    /// # Errors
    /// `DeviceError` if the sound never held (the capture is unchanged) or no tail could be
    /// built (the capture is cut from the line); either way the owner opens the device anew.
    pub async fn renew(
        &mut self,
        graph: &gst::Pipeline,
        mixer: &gst::Element,
        processing: &Processing,
        processor_failed: &mut bool,
    ) -> MediaResult<()> {
        let output = self.head.output()?;
        let held = PadProbe::blocked(&output).await?;
        // The old processor lets go of the echo reference before the next one takes it.
        self.tail = None;
        self.tail = Some(Tail::attach(
            graph,
            &output,
            mixer,
            processing,
            processor_failed,
        )?);
        drop(held);
        Ok(())
    }

    pub fn owns(&self, source: &gst::Object) -> bool {
        self.head.owns(source) || self.tail().is_some_and(|tail| tail.branch.owns(source))
    }

    /// The capture's processor, which also detects speech, if it has one.
    pub fn processor(&self) -> Option<&gst::Element> {
        self.tail().and_then(|tail| tail.processor.as_ref())
    }

    pub fn owns_processor(&self, source: &gst::Object) -> bool {
        let processor = self.tail().and_then(|tail| tail.processor.as_ref());
        processor.is_some_and(|processor| {
            source == processor.upcast_ref::<gst::Object>() || source.has_as_ancestor(processor)
        })
    }
}

impl Capture {
    fn tail(&self) -> Option<&Tail> {
        self.tail.as_ref()
    }
}

impl Tail {
    /// The tail from `output` into a new input of `mixer`. A processor that fails to start is
    /// left out.
    fn attach(
        graph: &gst::Pipeline,
        output: &gst::Pad,
        mixer: &gst::Element,
        processing: &Processing,
        processor_failed: &mut bool,
    ) -> MediaResult<Self> {
        let processor = processing.processor().unwrap_or_else(|_| {
            *processor_failed = true;
            None
        });
        if let Some(processor) = processor {
            match Self::with(graph, output, mixer, Some(processor)) {
                Ok(tail) => return Ok(tail),
                Err(_) => *processor_failed = true,
            }
        }
        Self::with(graph, output, mixer, None)
    }

    fn with(
        graph: &gst::Pipeline,
        output: &gst::Pad,
        mixer: &gst::Element,
        processor: Option<gst::Element>,
    ) -> MediaResult<Self> {
        // The processor runs at the echo reference's format, which is this one.
        let mut elements = vec![filter(&pcm_caps())?];
        elements.extend(processor.clone());
        let branch = Branch::attach(
            graph,
            elements,
            Some(output),
            Some(RequestedPad::new(mixer, "sink_%u")?),
        )?;
        Ok(Self { branch, processor })
    }
}

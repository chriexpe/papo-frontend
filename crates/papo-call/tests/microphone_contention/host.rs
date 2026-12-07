//! One exclusive physical device represented by a real GStreamer source bin. Ownership begins
//! at NULL → READY and ends only after READY → NULL succeeds, independently of SDK reports.
use gst::glib;
use gst::prelude::*;
use gst::subclass::prelude::*;
use gstreamer as gst;
use papo_call::MediaDevices;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{Arc, Mutex, OnceLock};

#[derive(Default)]
pub(super) struct Host {
    device: Arc<Mutex<Device>>,
    speaker: Mutex<Option<glib::WeakRef<gst::Element>>>,
}
#[derive(Default)]
struct Device {
    owner: Option<(glib::WeakRef<gst::Element>, Arc<AtomicUsize>)>,
    opens: usize,
    closes: usize,
    collisions: usize,
    slow_close: bool,
    closing: bool,
}

impl Host {
    /// The next owner's actual native release takes longer than the old 200 ms grace.
    pub(super) fn delay_next_release(&self) {
        self.device.lock().unwrap().slow_close = true;
    }

    pub(super) fn closing_slowly(&self) -> bool {
        self.device.lock().unwrap().closing
    }

    pub(super) fn counts(&self) -> (usize, usize, usize) {
        let device = self.device.lock().unwrap();
        (device.opens, device.closes, device.collisions)
    }

    /// Which graph holds the device, and how many buffers from its current tone carried sound.
    pub(super) fn active(&self) -> Option<(bool, usize)> {
        let speaker = self
            .speaker
            .lock()
            .unwrap()
            .as_ref()
            .and_then(glib::WeakRef::upgrade);
        let (mic, heard) = self.device.lock().unwrap().owner.clone()?;
        let graph = mic.upgrade()?.parent()?;
        let in_call = speaker.and_then(|s| s.parent()).as_ref() == Some(&graph);
        Some((in_call, heard.load(Ordering::Acquire)))
    }
}

mod imp {
    use super::*;

    #[derive(Default)]
    pub struct Exclusive {
        pub(super) device: OnceLock<Arc<Mutex<Device>>>,
        pub(super) heard: Arc<AtomicUsize>,
    }
    #[glib::object_subclass]
    impl ObjectSubclass for Exclusive {
        const NAME: &'static str = "PapoTestExclusiveMicrophone";
        type Type = super::Source;
        type ParentType = gst::Bin;
    }
    impl ObjectImpl for Exclusive {}
    impl GstObjectImpl for Exclusive {}
    impl BinImpl for Exclusive {}
    impl ElementImpl for Exclusive {
        fn change_state(
            &self,
            transition: gst::StateChange,
        ) -> Result<gst::StateChangeSuccess, gst::StateChangeError> {
            let state = self.device.get().unwrap();
            if transition == gst::StateChange::NullToReady {
                let mut device = state.lock().unwrap();
                if device.owner.is_some() {
                    device.collisions += 1;
                    return Err(gst::StateChangeError);
                }
                let source = self.obj();
                device.owner = Some((
                    source.upcast_ref::<gst::Element>().downgrade(),
                    self.heard.clone(),
                ));
                device.opens += 1;
            }
            if transition == gst::StateChange::ReadyToNull
                && std::mem::take(&mut state.lock().unwrap().slow_close)
            {
                state.lock().unwrap().closing = true;
                std::thread::sleep(std::time::Duration::from_millis(500));
            }
            let result = self.parent_change_state(transition);
            if (transition == gst::StateChange::ReadyToNull && result.is_ok())
                || (transition == gst::StateChange::NullToReady && result.is_err())
            {
                let mut device = state.lock().unwrap();
                device.closing = false;
                device.closes += 1;
                device.owner = None;
            }
            result
        }
    }
}

glib::wrapper! {
    pub struct Source(ObjectSubclass<imp::Exclusive>) @extends gst::Bin, gst::Element, gst::Object;
}

impl MediaDevices for Host {
    fn microphone(&self) -> Option<gst::Element> {
        let source = glib::Object::new::<Source>();
        let imp = source.imp();
        imp.device.set(self.device.clone()).ok()?;
        let tone = gst::parse::bin_from_description("audiotestsrc is-live=true volume=0.5 ! audio/x-raw,format=S16LE,rate=48000,channels=1 ! identity", true).ok()?;
        source.add(&tone).ok()?;
        let pad = gst::GhostPad::with_target(&tone.static_pad("src")?).ok()?;
        let heard = imp.heard.clone();
        pad.add_probe(gst::PadProbeType::BUFFER, move |_, info| {
            if info
                .buffer()
                .and_then(|b| b.map_readable().ok())
                .is_some_and(|map| {
                    map.as_chunks::<2>()
                        .0
                        .iter()
                        .any(|sample| i16::from_le_bytes(*sample).unsigned_abs() > 1_000)
                })
            {
                heard.fetch_add(1, Ordering::Release);
            }
            gst::PadProbeReturn::Ok
        });
        source.add_pad(&pad).ok()?;
        Some(source.upcast())
    }
    fn speaker(&self) -> Option<gst::Element> {
        let sink = gst::ElementFactory::make("fakesink")
            .property("sync", true)
            .property("async", false)
            .build()
            .ok()?;
        *self.speaker.lock().unwrap() = Some(sink.downgrade());
        Some(sink)
    }
}

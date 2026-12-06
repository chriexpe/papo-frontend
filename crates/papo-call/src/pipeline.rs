//! Owns graph construction and rollback. A branch owns its elements and any requested sink pad.

use gst::prelude::*;
use gstreamer as gst;
use papo_sdk::MediaFatalError;

pub(crate) type MediaResult<T> = Result<T, MediaFatalError>;

pub(crate) fn element(name: &str) -> MediaResult<gst::Element> {
    gst::ElementFactory::make(name)
        .build()
        .map_err(|_| MediaFatalError::DeviceError)
}

pub(crate) fn filter(caps: &gst::Caps) -> MediaResult<gst::Element> {
    let filter = element("capsfilter")?;
    filter.set_property("caps", caps);
    Ok(filter)
}

pub(crate) fn queue(max_buffers: u32, max_time_ns: u64) -> MediaResult<gst::Element> {
    let queue = element("queue")?;
    queue.set_property("max-size-buffers", max_buffers);
    queue.set_property("max-size-time", max_time_ns);
    queue.set_property("max-size-bytes", 0u32);
    queue.set_property_from_str("leaky", "downstream");
    Ok(queue)
}

/// Live silence in 10 ms buffers: a mixer's period. A live source declares one buffer of
/// latency, and a mixer waits on its slowest input, so `audiotestsrc`'s default 1024 samples
/// (21.3 ms) made the microphone's line wait 11 ms longer than it needs to before sending.
pub(crate) fn live_silence() -> MediaResult<gst::Element> {
    let silence = element("audiotestsrc")?;
    silence.set_property("is-live", true);
    silence.set_property_from_str("wave", "silence");
    silence.set_property("samplesperbuffer", 480i32);
    Ok(silence)
}

pub(crate) fn pad(element: &gst::Element, name: &str) -> MediaResult<gst::Pad> {
    element.static_pad(name).ok_or(MediaFatalError::Internal)
}

pub(crate) struct RequestedPad {
    owner: gst::Element,
    pub pad: gst::Pad,
}

impl RequestedPad {
    pub fn new(owner: &gst::Element, template: &str) -> MediaResult<Self> {
        Ok(Self {
            pad: owner
                .request_pad_simple(template)
                .ok_or(MediaFatalError::DeviceError)?,
            owner: owner.clone(),
        })
    }
}

impl Drop for RequestedPad {
    fn drop(&mut self) {
        self.owner.release_request_pad(&self.pad);
    }
}

/// A GStreamer source element opened in `Ready` that returns itself to `Null` on drop unless
/// ownership is explicitly transferred into a running [`Branch`].
pub(crate) struct ReadySource(Option<gst::Element>);

impl ReadySource {
    /// Wraps an element already transitioned to `Ready`.
    pub(crate) fn new(element: gst::Element) -> Self {
        Self(Some(element))
    }

    /// Borrows the underlying element while this guard still owns it.
    pub(crate) fn element(&self) -> &gst::Element {
        self.0
            .as_ref()
            .expect("ReadySource holds its element until disarmed or dropped")
    }

    /// Disarms automatic `Null` teardown once ownership has transferred to a [`Branch`].
    pub(crate) fn disarm(mut self) {
        self.0 = None;
    }
}

impl Drop for ReadySource {
    fn drop(&mut self) {
        if let Some(element) = self.0.take() {
            let _ = element.set_state(gst::State::Null);
        }
    }
}

pub(crate) struct Branch {
    graph: gst::Pipeline,
    elements: Vec<gst::Element>,
    inlet: Option<(gst::Pad, gst::Pad)>,
    outlet: Option<(gst::Pad, gst::Pad)>,
    requested: Option<RequestedPad>,
}

impl Branch {
    pub fn owns(&self, source: &gst::Object) -> bool {
        self.elements.iter().any(|element| {
            source == element.upcast_ref::<gst::Object>() || source.has_as_ancestor(element)
        })
    }

    pub fn attach(
        graph: &gst::Pipeline,
        elements: Vec<gst::Element>,
        source: Option<&gst::Pad>,
        target: Option<RequestedPad>,
    ) -> MediaResult<Self> {
        let branch = Self::assemble(graph, elements, source, target)?;
        branch.start()?;
        Ok(branch)
    }

    /// Like [`Branch::attach`], linking the last element's `src` into an existing static sink pad
    /// instead of requesting one from a mixer.
    pub fn attach_to_pad(
        graph: &gst::Pipeline,
        elements: Vec<gst::Element>,
        source: Option<&gst::Pad>,
        target: &gst::Pad,
    ) -> MediaResult<Self> {
        let mut branch = Self::assemble(graph, elements, source, None)?;
        if let Some(last) = branch.elements.last() {
            let src = pad(last, "src")?;
            src.link(target).map_err(|_| MediaFatalError::DeviceError)?;
            branch.outlet = Some((src, target.clone()));
        }
        branch.start()?;
        Ok(branch)
    }

    /// Like [`Branch::attach`], but leaves the elements stopped until [`Branch::start`]: a live
    /// source must not push before what it feeds is linked.
    pub fn assemble(
        graph: &gst::Pipeline,
        elements: Vec<gst::Element>,
        source: Option<&gst::Pad>,
        target: Option<RequestedPad>,
    ) -> MediaResult<Self> {
        let mut branch = Self {
            graph: graph.clone(),
            elements: Vec::with_capacity(elements.len()),
            inlet: None,
            outlet: None,
            requested: target,
        };
        for element in elements {
            graph
                .add(&element)
                .map_err(|_| MediaFatalError::DeviceError)?;
            branch.elements.push(element);
        }
        gst::Element::link_many(&branch.elements).map_err(|_| MediaFatalError::DeviceError)?;
        if let Some((target, last)) = branch.requested.as_ref().zip(branch.elements.last()) {
            let src = pad(last, "src")?;
            src.link(&target.pad)
                .map_err(|_| MediaFatalError::DeviceError)?;
            branch.outlet = Some((src, target.pad.clone()));
        }
        if let Some((source, first)) = source.zip(branch.elements.first()) {
            let sink = pad(first, "sink")?;
            source
                .link(&sink)
                .map_err(|_| MediaFatalError::DeviceError)?;
            branch.inlet = Some((source.clone(), sink));
        }
        Ok(branch)
    }

    /// Brings the elements to the graph's state, downstream first.
    pub fn start(&self) -> MediaResult<()> {
        for element in self.elements.iter().rev() {
            element
                .sync_state_with_parent()
                .map_err(|_| MediaFatalError::DeviceError)?;
        }
        Ok(())
    }

    /// The last element's output, for a branch that continues it.
    pub fn output(&self) -> MediaResult<gst::Pad> {
        let last = self.elements.last().ok_or(MediaFatalError::Internal)?;
        pad(last, "src")
    }
}

impl Branch {
    /// Takes and drops whatever `source` produces, never holding it up.
    pub fn discard(graph: &gst::Pipeline, source: &gst::Pad) -> MediaResult<Self> {
        let sink = element("fakesink")?;
        sink.set_property("async", false);
        sink.set_property("sync", false);
        Self::attach(graph, vec![sink], Some(source), None)
    }
}

impl Drop for Branch {
    fn drop(&mut self) {
        if let Some((src, sink)) = self.inlet.take() {
            let _ = src.unlink(&sink);
        }
        // The branch is cut from its target before its elements stop. A target that takes no
        // data (the send line before negotiation) parks the branch's streaming threads in a push
        // or a serialized query, holding their stream locks, so stopping would wait forever.
        // Releasing the requested pad flushes it and lets them return.
        if let Some((src, sink)) = self.outlet.take() {
            let _ = src.unlink(&sink);
        }
        drop(self.requested.take());
        for element in &self.elements {
            // Locked first, so a state change the graph is still finishing (an async start, a
            // sink prerolling) can't set it back to playing before it is removed.
            element.set_locked_state(true);
            let _ = element.set_state(gst::State::Null);
        }
        for element in self.elements.iter().rev() {
            let _ = self.graph.remove(element);
        }
    }
}

pub(crate) fn ready_codec(name: &str, direction: &str, caps: &gst::Caps) -> Option<gst::Element> {
    let codec = element(name).ok()?;
    let ready = codec.set_state(gst::State::Ready).is_ok();
    let usable = ready
        && codec
            .static_pad(direction)
            .is_some_and(|pad| pad.query_caps(Some(caps)).can_intersect(caps));
    let _ = codec.set_state(gst::State::Null);
    usable.then_some(codec)
}

/// How long an idle or blocking probe waits for the pad.
const PROBE_WAIT: std::time::Duration = std::time::Duration::from_secs(2);

/// The Android hardware codecs whose factory name starts with `prefix` (`amcvidenc-`,
/// `amcviddec-`), H.264 only, best first as the registry lists them.
pub(crate) fn android_codecs(prefix: &str) -> impl Iterator<Item = String> {
    gst::Registry::get()
        .features(gst::ElementFactory::static_type())
        .into_iter()
        .filter_map(move |feature| {
            let name = feature.name();
            (name.starts_with(prefix) && name.contains("avc") && feature.rank() != gst::Rank::NONE)
                .then(|| name.to_string())
        })
}

pub(crate) struct PadProbe {
    pad: gst::Pad,
    id: Option<gst::PadProbeId>,
}

impl PadProbe {
    pub fn block(pad: &gst::Pad) -> Self {
        let id = pad.add_probe(
            gst::PadProbeType::BLOCK | gst::PadProbeType::BUFFER | gst::PadProbeType::BUFFER_LIST,
            |_, _| gst::PadProbeReturn::Ok,
        );
        Self {
            pad: pad.clone(),
            id,
        }
    }

    pub async fn idle(pad: &gst::Pad) -> MediaResult<Self> {
        Self::engaged(pad, gst::PadProbeType::IDLE, PROBE_WAIT).await
    }

    /// Holds `pad`'s data flow once a buffer or event is stopped on it, so what lies downstream
    /// can be unlinked and replaced. Needs data flowing (a live branch); waits 2 s at most.
    pub async fn blocked(pad: &gst::Pad) -> MediaResult<Self> {
        Self::engaged(pad, gst::PadProbeType::BLOCK_DOWNSTREAM, PROBE_WAIT).await
    }

    /// Returns once a buffer passes `pad`, letting it through; fails after `within`.
    pub async fn flowing(pad: &gst::Pad, within: std::time::Duration) -> MediaResult<()> {
        let kind = gst::PadProbeType::BUFFER | gst::PadProbeType::BUFFER_LIST;
        Self::engaged(pad, kind, within).await.map(drop)
    }

    async fn engaged(
        pad: &gst::Pad,
        kind: gst::PadProbeType,
        within: std::time::Duration,
    ) -> MediaResult<Self> {
        let (send, ready) = tokio::sync::oneshot::channel();
        let send = std::sync::Mutex::new(Some(send));
        let id = pad.add_probe(kind, move |_, _| {
            let sender = send
                .lock()
                .unwrap_or_else(std::sync::PoisonError::into_inner)
                .take();
            if let Some(sender) = sender {
                let _ = sender.send(());
            }
            gst::PadProbeReturn::Ok
        });
        let probe = Self {
            pad: pad.clone(),
            id,
        };
        tokio::time::timeout(within, ready)
            .await
            .map_err(|_| MediaFatalError::DeviceError)?
            .map_err(|_| MediaFatalError::DeviceError)?;
        Ok(probe)
    }
}

impl Drop for PadProbe {
    fn drop(&mut self) {
        if let Some(id) = self.id.take() {
            self.pad.remove_probe(id);
        }
    }
}

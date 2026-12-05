//! Which element a recording keeps, without a sound server: the `pulsesrc` maker is a stand-in.

use super::choose;
use gst::prelude::*;
use gstreamer as gst;
use std::cell::Cell;

/// A `pipewiresrc` as the route opens it, `None` when the plugin isn't here.
fn pipewire(node: Option<&str>) -> Option<gst::Element> {
    crate::init_gstreamer().ok()?;
    let Ok(source) = gst::ElementFactory::make("pipewiresrc").build() else {
        eprintln!("not run: pipewiresrc is not installed");
        return None;
    };
    if let Some(node) = node {
        source.set_property("target-object", node);
    }
    Some(source)
}

/// A stand-in for `pulsesrc`, made by any factory that exists everywhere.
fn stand_in() -> gst::Element {
    gst::ElementFactory::make("fakesrc").build().unwrap()
}

#[test]
fn a_chosen_microphone_is_read_through_pulse_by_its_node() {
    let Some(source) = pipewire(Some("alsa_input.usb-mic")) else {
        return;
    };
    let asked = Cell::new(None);
    let pulse = stand_in();
    let chosen = choose(source, |device| {
        asked.set(Some(device.map(str::to_owned)));
        Some(pulse.clone())
    });
    assert_eq!(asked.take(), Some(Some("alsa_input.usb-mic".to_owned())));
    assert_eq!(chosen, pulse);
}

#[test]
fn system_default_stays_the_default() {
    let Some(source) = pipewire(None) else {
        return;
    };
    let asked = Cell::new(None);
    choose(source, |device| {
        asked.set(Some(device.map(str::to_owned)));
        Some(stand_in())
    });
    assert_eq!(asked.take(), Some(None), "no device: the server's default");
}

#[test]
fn without_pulse_the_route_s_source_stays() {
    let Some(source) = pipewire(Some("alsa_input.usb-mic")) else {
        return;
    };
    let chosen = choose(source.clone(), |_| None);
    assert_eq!(chosen, source);
}

#[test]
fn any_other_source_is_left_as_it_is() {
    crate::init_gstreamer().unwrap();
    let tone = gst::ElementFactory::make("audiotestsrc").build().unwrap();
    let called = Cell::new(false);
    let chosen = choose(tone.clone(), |_| {
        called.set(true);
        Some(stand_in())
    });
    assert_eq!(chosen, tone);
    assert!(!called.get());
}

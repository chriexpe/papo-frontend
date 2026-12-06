//! The call pill's shedding: the least that fits the room the header leaves, in the designed
//! order, and nothing while the room is unknown.

use std::collections::HashMap;

use papo_sdk::{CallAttemptId, LocalAudio, Uuid};

use super::{PillRoom, Shed, shed, width_pt};
use crate::call::pill::PillCall;
use crate::call::shown::{Person, PersonAudio};
use crate::design::{Look, SPACE_LG, Theme};

fn call(talkers: usize) -> PillCall {
    let account = crate::call::fixtures::me();
    PillCall {
        account,
        attempt: CallAttemptId::from_raw(7),
        channel: Uuid::from_u128(1001),
        talkers: (0..talkers)
            .map(|n| Person {
                user: Uuid::from_u128(2 + n as u128),
                name: Some(format!("P{n}")),
                you: false,
                talking: n == 0,
                audio: PersonAudio::Heard,
                camera: false,
                sharing: false,
            })
            .collect(),
        people: 16,
        ringed: talkers > 0,
        problem: None,
        mic: crate::call::shown::YourMic {
            audio: LocalAudio::Live,
            pushing: false,
        },
        camera_on: false,
        video_available: false,
        elsewhere: crate::call_presentation::Elsewhere::Pill,
        stage_layout: crate::call_arrangement::CallLayout::Automatic,
    }
}

/// A header whose room for the pill is `available` points.
fn room(available: f32, look: &Look) -> PillRoom {
    let gap = look.space(SPACE_LG);
    PillRoom {
        header: Some([0.0, 0.0, available + 4.0 * gap + 200.0 + 100.0, 52.0]),
        title_pt: Some(200.0),
        actions_pt: Some(100.0),
        pill: None,
    }
}

fn slots(look: &Look) -> HashMap<String, f32> {
    HashMap::from([(super::slot_key(&call(0), "Hangout", look), 70.0)])
}

#[test]
fn the_pill_sheds_the_name_then_the_talkers_then_its_views_then_everything_but_the_call_icon() {
    let look = Look::new(Theme::Graphite);
    let call = call(2);
    let at = |shed: Shed| width_pt(&call, shed.parts(), 70.0, &look);
    assert!(at(Shed::Nothing) > at(Shed::Name));
    assert!(at(Shed::Name) > at(Shed::Talkers));
    assert!(at(Shed::Talkers) > at(Shed::Views));
    for (available, expected) in [
        (at(Shed::Nothing), Shed::Nothing),
        (at(Shed::Nothing) - 1.0, Shed::Name),
        (at(Shed::Name) - 1.0, Shed::Talkers),
        (at(Shed::Talkers) - 1.0, Shed::Views),
        (at(Shed::Views) - 1.0, Shed::Everything),
    ] {
        assert_eq!(
            shed(
                &call,
                "Hangout",
                &room(available, &look),
                &slots(&look),
                &look
            ),
            expected,
            "{available} pt"
        );
    }
}

#[test]
fn nothing_is_shed_before_the_header_is_laid_out_or_a_name_measured() {
    let look = Look::new(Theme::Graphite);
    let call = call(3);
    assert_eq!(
        shed(&call, "Hangout", &PillRoom::default(), &slots(&look), &look),
        Shed::Nothing
    );
    // An unmeasured name fits for the frame it is measured in.
    let fits = width_pt(&call, Shed::Nothing.parts(), 0.0, &look);
    assert_eq!(
        shed(&call, "Hangout", &room(fits, &look), &HashMap::new(), &look),
        Shed::Nothing
    );
}

#[test]
fn a_kept_width_holds_the_shed_name_out_so_the_pill_does_not_flip() {
    let look = Look::new(Theme::Graphite);
    let call = call(1);
    let tight = room(
        width_pt(&call, Shed::Name.parts(), 0.0, &look) + 10.0,
        &look,
    );
    // The name was laid out once, 70 pt: it stays shed in a room that can't take it.
    assert_eq!(
        shed(&call, "Hangout", &tight, &slots(&look), &look),
        Shed::Name
    );
    assert_eq!(
        shed(&call, "Hangout", &tight, &slots(&look), &look),
        Shed::Name
    );
}

/// "Weak connection" replaces the talkers and has no ring: the pill is as wide as the line and
/// the buttons, whoever is talking; a ringed problem leaves room for its ring only.
#[test]
fn a_problem_line_is_measured_without_the_talkers_it_replaces() {
    use crate::call::pill::Problem;
    let look = Look::new(Theme::Graphite);
    let everything = Shed::Nothing.parts();
    let mut weak = call(3);
    weak.problem = Some(Problem::Weak);
    let mut alone = call(0);
    alone.problem = Some(Problem::Weak);
    assert_eq!(
        width_pt(&weak, everything, 70.0, &look),
        width_pt(&alone, everything, 70.0, &look)
    );
    let mut reconnecting = call(3);
    reconnecting.problem = Some(Problem::Reconnecting);
    assert!(
        width_pt(&reconnecting, everything, 70.0, &look) > width_pt(&weak, everything, 70.0, &look)
    );
}

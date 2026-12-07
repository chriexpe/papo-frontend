//! Voice and video and the devices in the shell, headless (`docs/design.md` §17.3, §17.6,
//! §17.9): the page and Test microphone's lifetime, a device picked from a menu (saved with its
//! name, passed on to the call), a device list change reaching the call, a volume heard while
//! dragged and saved once let go, a call's notices and where they sit, and the card's Go to on
//! another account. No SDK, catalog or GStreamer runs: the shell takes the lists and the call's
//! views by hand and the tests read the commands it sends.

use papo_sdk::{
    AudioDeviceKind, CallAttemptId, CallPhase, CallWarning, FallbackReason, LocalAudio,
};
use papo_sdk_ui::ClientCall;
use rune::{Runtime, Side};

use super::calls::{hangout, lumen, open_hangout, post_call, sent, with_room};
use super::composer::channel_id;
use super::navigation::{ana, click, named};
use super::settings::open;
use super::{FRAME_S, Shell, tree};
use crate::call::Control;
use crate::call::control::Command;
use crate::call::fixtures::active;
use crate::call_card::{CALL_CARD_KEY, CARD_GO_KEY};
use crate::call_devices::{Device, DeviceLists};
use crate::call_stage::CONTROLS_KEY;
use crate::server_list::AccountEntry;
use crate::settings::{Change, PageId, RowId};
use crate::shell::SettingChoice;
use crate::shell::device_menu::STAGE_DEVICES_KEY;
use crate::voice_settings::ChosenDevice;

fn lists() -> DeviceLists {
    DeviceLists {
        microphones: vec![
            Device {
                id: "alsa_input.builtin".to_owned(),
                name: "Built-in Audio".to_owned(),
            },
            Device {
                id: "alsa_input.usb-yeti".to_owned(),
                name: "Yeti Stereo Microphone".to_owned(),
            },
        ],
        speakers: vec![Device {
            id: "alsa_output.builtin".to_owned(),
            name: "Built-in Speakers".to_owned(),
        }],
    }
}

/// The devices listed now, as the catalog posts them (`first`: with its first listing).
fn listed(rt: &mut Runtime<Shell>, lists: DeviceLists, first: bool) {
    let capabilities = first.then_some((true, true));
    rt.update(move |shell, tx| {
        shell.call_devices_listed(lists, capabilities, tx);
    });
    rt.frame(FRAME_S);
}

fn controls(commands: &[Command]) -> Vec<Control> {
    commands
        .iter()
        .filter_map(|command| match command {
            Command::Control {
                account,
                attempt,
                control,
            } => {
                assert_eq!(
                    (*account, *attempt),
                    (lumen(), CallAttemptId::from_raw(7)),
                    "fenced to the call"
                );
                Some(control.clone())
            }
            _ => None,
        })
        .collect()
}

/// In hangout's call, attempt 7, on its stage, with the devices listed.
fn on_stage() -> (
    Runtime<Shell>,
    tokio::sync::mpsc::UnboundedReceiver<Command>,
) {
    let (mut rt, mut inbox) = with_room(&[2, 3], &[]);
    listed(&mut rt, lists(), true);
    post_call(&mut rt, 7, CallPhase::Connected, LocalAudio::Live);
    open_hangout(&mut rt);
    sent(&mut inbox);
    (rt, inbox)
}

#[test]
fn losing_window_visibility_releases_the_microphone_test_on_its_own_page() {
    let mut rt = super::app();
    open(&mut rt);
    click(&mut rt, "settings-nav-Voice");
    listed(&mut rt, lists(), true);
    click(&mut rt, "settings-mic-test");
    assert!(rt.state.voice.mic_test.is_some());
    rt.update(|shell, tx| shell.window_visibility(false, tx));
    assert!(rt.state.voice.mic_test.is_none());
    rt.update(|shell, tx| shell.window_visibility(true, tx));
    assert!(rt.state.voice.mic_test.is_none());
}

#[test]
fn test_microphone_runs_only_while_pressed_and_stops_when_its_page_goes() {
    let mut rt = super::app();
    open(&mut rt);
    click(&mut rt, "settings-nav-Voice");
    assert!(
        !tree(&rt).contains("Test microphone"),
        "the tests wait for the devices to be listed"
    );
    listed(&mut rt, lists(), true);
    assert!(
        rt.state.voice.mic_test.is_none(),
        "opening the page opens no microphone"
    );
    assert!(tree(&rt).contains("Test microphone"));
    click(&mut rt, "settings-mic-test");
    assert!(rt.state.voice.mic_test.is_some());
    assert!(tree(&rt).contains("Stop the test"));
    click(&mut rt, "settings-mic-test");
    assert!(rt.state.voice.mic_test.is_none(), "Stop the test ends it");
    click(&mut rt, "settings-mic-test");
    rt.update(|shell, tx| shell.settings_page(PageId::General, tx));
    assert!(
        rt.state.voice.mic_test.is_none(),
        "leaving the page ends it"
    );
    rt.update(|shell, tx| shell.settings_page(PageId::Voice, tx));
    rt.update(|shell, _tx| shell.start_microphone_test());
    rt.update(|shell, _tx| shell.close_settings());
    assert!(
        rt.state.voice.mic_test.is_none(),
        "closing the panel ends it"
    );
    open(&mut rt);
    rt.update(|shell, tx| shell.settings_page(PageId::Voice, tx));
    rt.update(|shell, _tx| shell.start_microphone_test());
    assert!(rt.state.voice.mic_test.is_some());
    rt.update(|shell, _tx| {
        if let Some(panel) = shell.settings.as_mut() {
            panel.search = rune::TextEdit::new("level");
        }
    });
    rt.poll = Some(Shell::poll);
    rt.frame(FRAME_S);
    assert!(
        rt.state.voice.mic_test.is_none(),
        "a search typed over its page ends it"
    );
}

#[test]
fn a_device_picked_on_the_stage_is_saved_with_its_name_and_reaches_the_call() {
    let (mut rt, mut inbox) = on_stage();
    click(&mut rt, STAGE_DEVICES_KEY);
    let menu = tree(&rt);
    for shown in [
        "Yeti Stereo Microphone",
        "Built-in Speakers",
        "Voice and video settings",
    ] {
        assert!(menu.contains(shown), "{shown}: {menu}");
    }
    let yeti = crate::trusted_domains::host_id("alsa_input.usb-yeti");
    rt.update(move |shell, tx| {
        shell.settings_chosen(
            SettingChoice::Device(AudioDeviceKind::Microphone, Some(yeti)),
            tx,
        );
    });
    assert_eq!(
        rt.state.voice_settings().microphone,
        Some(ChosenDevice {
            id: "alsa_input.usb-yeti".to_owned(),
            name: "Yeti Stereo Microphone".to_owned(),
        })
    );
    assert_eq!(controls(&sent(&mut inbox)), [Control::DevicesChanged]);
}

#[test]
fn a_chosen_device_that_isn_t_connected_stays_ticked_and_the_list_s_changes_reach_the_call() {
    let (mut rt, mut inbox) = on_stage();
    let yeti = crate::trusted_domains::host_id("alsa_input.usb-yeti");
    rt.update(move |shell, tx| {
        shell.settings_chosen(
            SettingChoice::Device(AudioDeviceKind::Microphone, Some(yeti)),
            tx,
        );
    });
    sent(&mut inbox);
    let mut unplugged = lists();
    unplugged.microphones.pop();
    listed(&mut rt, unplugged, false);
    assert_eq!(
        controls(&sent(&mut inbox)),
        [Control::DevicesChanged],
        "the call reopens what should change"
    );
    click(&mut rt, STAGE_DEVICES_KEY);
    let menu = tree(&rt);
    assert!(menu.contains("Yeti Stereo Microphone"), "{menu}");
    assert!(menu.contains("Not connected"), "{menu}");
}

#[test]
fn a_volume_is_heard_while_dragged_and_saved_once_let_go() {
    let (mut rt, mut inbox) = on_stage();
    rt.update(|shell, tx| {
        shell.settings_change(
            Change::Slider {
                row: RowId::OutputVolume,
                value: 1.5,
                done: false,
            },
            tx,
        );
    });
    assert_eq!(controls(&sent(&mut inbox)), [Control::OutputVolume(150)]);
    assert_eq!(
        rt.state.voice.store.settings().output_percent,
        100,
        "not saved while dragged"
    );
    rt.update(|shell, tx| {
        shell.settings_change(
            Change::Slider {
                row: RowId::OutputVolume,
                value: 1.5,
                done: true,
            },
            tx,
        );
    });
    assert_eq!(rt.state.voice.store.settings().output_percent, 150);
    // A drag let go of elsewhere puts the volume back.
    rt.update(|shell, tx| {
        shell.settings_change(
            Change::Slider {
                row: RowId::OutputVolume,
                value: 0.5,
                done: false,
            },
            tx,
        );
    });
    rt.update(|shell, _tx| shell.settings_drag_cancelled());
    assert_eq!(rt.state.voice_settings().output_percent, 150);
}

/// The call, attempt 7 on hangout, holding `warnings`.
fn warned(rt: &mut Runtime<Shell>, warnings: &[CallWarning]) {
    let mut call = active(
        lumen(),
        7,
        hangout(),
        CallPhase::Connected,
        LocalAudio::Live,
        &[2, 3],
        &[],
    );
    if let ClientCall::Active(view) = &mut call {
        view.warnings = warnings.to_vec();
    }
    rt.update(move |shell, tx| {
        shell.client_call_posted(Some(call), tx);
    });
    rt.frame(FRAME_S);
}

#[test]
fn a_call_s_notice_sits_by_its_controls() {
    let (mut rt, _inbox) = on_stage();
    warned(&mut rt, &[CallWarning::MicrophoneUnavailable]);
    assert!(tree(&rt).contains("No microphone found. You can listen."));
    let notice = rt.state.notice.clone().expect("a notice");
    let at = rt.state.notice_at(&notice);
    assert_eq!(
        (at.key, at.side),
        (CONTROLS_KEY, Side::Top),
        "above the stage's controls"
    );
    // Elsewhere, under the floating pill.
    click(&mut rt, &crate::channel_pane::channel_key(&channel_id(1)));
    let at = rt.state.notice_at(&notice);
    assert_eq!(
        (at.key, at.side),
        (crate::call_pill::CALL_PILL_KEY, Side::Bottom)
    );
}

#[test]
fn a_chosen_device_s_notice_names_it_as_it_was_chosen() {
    let (mut rt, _inbox) = on_stage();
    let yeti = crate::trusted_domains::host_id("alsa_input.usb-yeti");
    rt.update(move |shell, tx| {
        shell.settings_chosen(
            SettingChoice::Device(AudioDeviceKind::Microphone, Some(yeti)),
            tx,
        );
    });
    warned(
        &mut rt,
        &[CallWarning::MicrophoneFellBack(
            FallbackReason::Disconnected,
        )],
    );
    assert!(tree(&rt).contains("Yeti Stereo Microphone was disconnected."));
}

fn bia() -> AccountEntry {
    AccountEntry {
        id: papo_sdk::AccountId::new(named("Lumen"), papo_sdk::Uuid::from_u128(0xb1a)),
        name: "Bia".to_owned(),
        username: "bia".to_owned(),
    }
}

/// Lumen's server list showing `shown`, with Ana and Bia saved there.
fn lumen_showing(rt: &Runtime<Shell>, shown: &AccountEntry) -> crate::server_list::ServerList {
    let mut list = rt.state.nav.servers().clone();
    for server in &mut list.servers {
        if server.id == named("Lumen") {
            server.account = Some(shown.clone());
            server.accounts = vec![ana("Lumen"), bia()];
        }
    }
    list
}

#[test]
fn go_to_on_another_account_waits_for_it_to_show_and_never_touches_the_call() {
    let (mut rt, mut inbox) = with_room(&[2, 3], &[]);
    post_call(&mut rt, 7, CallPhase::Connected, LocalAudio::Live);
    // Bia shows on Lumen now; the call is Ana's.
    let list = lumen_showing(&rt, &bia());
    rt.update(move |shell, tx| {
        shell.servers_changed(list, tx);
    });
    rt.frame(FRAME_S);
    sent(&mut inbox);
    click(&mut rt, "call-pill-body");
    assert!(rt.find(CALL_CARD_KEY).is_some());
    assert!(
        tree(&rt).contains("Go to hangout"),
        "one press away, whichever account shows"
    );
    click(&mut rt, CARD_GO_KEY);
    assert_eq!(rt.state.calls.go_waiting, Some((lumen(), hangout())));
    let list = lumen_showing(&rt, &ana("Lumen"));
    rt.update(move |shell, tx| {
        shell.servers_changed(list, tx);
    });
    rt.frame(FRAME_S);
    assert_eq!(
        rt.state.nav.selected_channel(),
        Some(channel_id(3).as_str())
    );
    assert_eq!(rt.state.calls.go_waiting, None);
    assert!(
        sent(&mut inbox).is_empty(),
        "no Leave, no Join: the call goes on"
    );
}

/// Posts the call holding `warnings`, returning whether the window redraws for it.
fn redraws(rt: &mut Runtime<Shell>, warnings: &[CallWarning]) -> bool {
    let mut call = active(
        lumen(),
        7,
        hangout(),
        CallPhase::Connected,
        LocalAudio::Live,
        &[2, 3],
        &[],
    );
    if let ClientCall::Active(view) = &mut call {
        view.warnings = warnings.to_vec();
    }
    let changed = std::rc::Rc::new(std::cell::Cell::new(false));
    let seen = std::rc::Rc::clone(&changed);
    rt.update(move |shell, tx| seen.set(shell.client_call_posted(Some(call), tx)));
    rt.frame(FRAME_S);
    changed.get()
}

#[test]
fn a_notice_redraws_even_when_nothing_else_drawn_changes_and_the_one_saying_most_wins() {
    let (mut rt, _inbox) = with_room(&[2, 3], &[]);
    listed(&mut rt, lists(), true);
    post_call(&mut rt, 7, CallPhase::Connected, LocalAudio::Live);
    assert!(
        redraws(
            &mut rt,
            &[
                CallWarning::AudioProcessingUnavailable,
                CallWarning::MicrophoneUnavailable
            ]
        ),
        "the notice is drawn"
    );
    assert!(tree(&rt).contains("No microphone found. You can listen."));
    assert!(
        !redraws(
            &mut rt,
            &[
                CallWarning::AudioProcessingUnavailable,
                CallWarning::MicrophoneUnavailable
            ]
        ),
        "said once"
    );
}

#[test]
fn moving_the_call_controls_folds_the_card_and_drops_a_waiting_go_to_when_going_elsewhere() {
    let (mut rt, _inbox) = with_room(&[2, 3], &[]);
    post_call(&mut rt, 7, CallPhase::Connected, LocalAudio::Live);
    click(&mut rt, "call-pill-body");
    assert!(rt.find(CALL_CARD_KEY).is_some());
    rt.update(|shell, tx| {
        shell.settings_change(
            Change::CallControls(crate::voice_settings::CallControls::AboveAccount),
            tx,
        );
    });
    rt.frame(FRAME_S);
    assert!(
        rt.state.calls.card.is_none(),
        "the card's pill no longer shows"
    );
    rt.state.calls.go_waiting = Some((lumen(), hangout()));
    click(&mut rt, &crate::channel_pane::channel_key(&channel_id(1)));
    assert_eq!(rt.state.calls.go_waiting, None);
}

#[test]
fn a_catalog_that_cannot_start_says_so_and_calls_keep_the_system_s_devices() {
    let (mut rt, _inbox) = with_room(&[2, 3], &[]);
    post_call(&mut rt, 7, CallPhase::Connected, LocalAudio::Live);
    let yeti = ChosenDevice {
        id: "alsa_input.usb-yeti".to_owned(),
        name: "Yeti Stereo Microphone".to_owned(),
    };
    rt.update(move |shell, tx| {
        let mut settings = shell.voice_settings().clone();
        settings.microphone = Some(yeti);
        shell.set_voice(settings, None, tx);
        shell.call_devices_unavailable();
    });
    let facts = rt.state.voice_facts();
    assert!(
        facts.devices_unavailable && !facts.tests_ready,
        "no tests without GStreamer"
    );
    assert!(
        rt.state.voice_settings().microphone.is_some(),
        "the choice stays saved for when the devices can be listed"
    );
    open_hangout(&mut rt);
    click(&mut rt, STAGE_DEVICES_KEY);
    let menu = tree(&rt);
    assert!(menu.contains("System default"), "{menu}");
    assert!(!menu.contains("Yeti Stereo Microphone"), "{menu}");
}

#[test]
fn microphone_meter_updates_keep_paint_consistent_with_and_without_sensitivity_mark() {
    let mut rt = super::app();
    rt.set_paint_keep_strict(true);
    open(&mut rt);
    click(&mut rt, "settings-nav-Voice");
    listed(&mut rt, lists(), true);
    click(&mut rt, "settings-mic-test");
    for auto in [true, false] {
        rt.update(move |shell, tx| {
            shell.settings_change(Change::Switch(RowId::AutoSensitivity, auto), tx);
        });
        rt.frame(FRAME_S);
        for level in [
            Some(-45),
            Some(-30),
            Some(-18),
            Some(-42),
            Some(-60),
            Some(-24),
            None,
            Some(-15),
        ] {
            rt.update(move |shell, _tx| {
                if let Some(test) = shell.voice.mic_test.as_mut() {
                    test.level_dbov = level;
                }
            });
            rt.frame(0.05);
            assert_eq!(
                rt.paint_keep_mismatches(),
                0,
                "paint-keep mismatch on auto={auto} level={level:?}"
            );
        }
    }
}

#[test]
fn speech_detection_unavailability_is_shown_truthfully_in_settings_and_call_notices() {
    let mut rt = super::app();
    open(&mut rt);
    click(&mut rt, "settings-nav-Voice");
    rt.update(|shell, tx| {
        shell.call_devices_listed(lists(), Some((true, false)), tx);
    });
    rt.frame(FRAME_S);
    let page = tree(&rt);
    assert!(
        page.contains("Not available on this system. Turn off to set a level by hand."),
        "{page}"
    );
    assert!(
        !page.contains("Papo decides when you are speaking."),
        "must not claim speech gating when detector is unavailable: {page}"
    );

    let (mut rt, _inbox) = on_stage();
    warned(&mut rt, &[CallWarning::SpeechDetectionUnavailable]);
    let stage = tree(&rt);
    assert!(
        stage.contains(
            "Automatic speech detection failed; your microphone is sending continuously."
        ),
        "{stage}"
    );
    assert!(
        !stage.contains("Noise suppression and echo cancellation are off"),
        "detector-only failure must not claim EC/NS failed: {stage}"
    );
}

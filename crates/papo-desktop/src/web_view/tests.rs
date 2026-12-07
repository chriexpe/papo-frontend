//! The WebView against the system's WPE WebKit: ignored, since CI has none. Run with
//! `cargo test -p papo-desktop web_view -- --ignored` on a machine that has it.

use std::sync::mpsc;
use std::time::Duration;

use super::*;

/// WPE binds process-global state to its first UI thread. Production keeps that owner for
/// the life of the shell. Give each native test the same lifetime, including in a suite.
pub(super) fn in_web_process() -> bool {
    const CASE: &str = "PAPO_WPE_NATIVE_TEST";
    let thread = std::thread::current();
    let test = thread.name().expect("named native test");
    if std::env::var(CASE).as_deref() == Ok(test) {
        return true;
    }
    let result = std::process::Command::new(std::env::current_exe().unwrap())
        .args(["--exact", test, "--ignored", "--nocapture"])
        .env(CASE, test)
        .status()
        .expect("start isolated WebKit host");
    assert!(result.success(), "{test}: {result}");
    false
}

fn start(root: &std::path::Path) -> (WebViews, mpsc::Receiver<WebEvent>) {
    let (sender, events) = mpsc::channel();
    let sender = std::sync::Mutex::new(sender);
    let sink: Events = Arc::new(move |event| {
        let _ = sender.lock().map(|sender| sender.send(event));
    });
    (WebViews::start(root.to_owned(), None, sink), events)
}

fn wait_for(events: &mpsc::Receiver<WebEvent>, wanted: &WebEvent) -> Vec<WebEvent> {
    let mut seen = Vec::new();
    let deadline = std::time::Instant::now() + Duration::from_secs(20);
    while let Some(left) = deadline.checked_duration_since(std::time::Instant::now()) {
        let Ok(event) = events.recv_timeout(left) else {
            break;
        };
        let done = &event == wanted;
        seen.push(event);
        if done {
            return seen;
        }
    }
    panic!("{wanted:?} never came: {seen:?}");
}

#[test]
#[ignore = "needs WPE WebKit and a GPU"]
fn a_page_draws_its_first_frame_into_its_surface_at_the_boxs_pixels() {
    if !in_web_process() {
        return;
    }
    let root = tempfile::tempdir().unwrap();
    let (views, events) = start(root.path());
    wait_for(&events, &WebEvent::Ready);
    let surface = NativeSurface::new();
    views.open(
        1,
        PageSpec {
            address: "data:text/html,<body style='background:%23c00'>papo</body>".into(),
            keeps: Arc::new(|_| true),
            site: "test".into(),
            size_pt: [320.0, 180.0],
            scale: 2.0,
            surface: surface.clone(),
            muted: true,
        },
    );
    wait_for(&events, &WebEvent::Page(1, PageEvent::Painted));
    let frame = surface.latest().expect("a frame in the surface");
    assert_eq!(frame.size, [640, 360]);
    views.close(1);
    drop(views);
}

#[test]
#[ignore = "needs WPE WebKit and a GPU"]
fn a_clicked_main_document_opens_in_the_browser_while_the_player_keeps_its_frame() {
    use std::io::{BufRead, BufReader, Write};
    use std::net::TcpListener;
    use std::sync::atomic::{AtomicUsize, Ordering};

    if !in_web_process() {
        return;
    }
    let listener = TcpListener::bind(("127.0.0.1", 0)).unwrap();
    let base = format!("http://{}", listener.local_addr().unwrap());
    let address = format!("{base}/player");
    let external = format!("{base}/browser");
    let hits = Arc::new(AtomicUsize::new(0));
    let requests = Arc::clone(&hits);
    let (frames, loaded) = mpsc::channel();
    let (release, held) = mpsc::channel();
    let server = std::thread::spawn(move || {
        for stream in listener.incoming() {
            let mut stream = stream.unwrap();
            let mut request = String::new();
            // WebKit can open a speculative connection without sending a request.
            stream
                .set_read_timeout(Some(Duration::from_secs(1)))
                .unwrap();
            if BufReader::new(&stream).read_line(&mut request).is_err() {
                continue;
            }
            let path = request.split_ascii_whitespace().nth(1).unwrap_or_default();
            let body = match path {
                "/player" => {
                    r#"<style>*{margin:0}a{display:block;height:80px}</style><a href="/browser" onclick="document.querySelector('iframe').src='/second-child'">Browser</a><iframe src="/child"></iframe>"#
                }
                "/child" => {
                    let _ = frames.send(());
                    let _ = held.recv_timeout(Duration::from_secs(20));
                    "<p>Provider frame</p>"
                }
                "/browser" => {
                    requests.fetch_add(1, Ordering::SeqCst);
                    "<p>Browser destination</p>"
                }
                "/stop" => break,
                _ => "",
            };
            let _ = write!(
                stream,
                "HTTP/1.1 200 OK\r\nContent-Type: text/html\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}",
                body.len()
            );
        }
    });
    let root = tempfile::tempdir().unwrap();
    let (views, events) = start(root.path());
    wait_for(&events, &WebEvent::Ready);
    views.open(
        1,
        PageSpec {
            address: address.clone(),
            keeps: Arc::new(move |uri| uri == address),
            site: "fixture".into(),
            size_pt: [320.0, 180.0],
            scale: 1.0,
            surface: NativeSurface::new(),
            muted: true,
        },
    );
    wait_for(&events, &WebEvent::Page(1, PageEvent::Painted));
    loaded.recv_timeout(Duration::from_secs(5)).unwrap();
    views.focus(1, true);
    views.input(1, PageInput::Move { x: 30.0, y: 20.0 });
    views.input(
        1,
        PageInput::Down {
            x: 30.0,
            y: 20.0,
            button: PointerButton::Primary,
        },
    );
    views.input(
        1,
        PageInput::Up {
            x: 30.0,
            y: 20.0,
            button: PointerButton::Primary,
        },
    );
    release.send(()).unwrap();
    wait_for(
        &events,
        &WebEvent::Page(1, PageEvent::OpenInBrowser(external)),
    );
    views.close(1);
    drop(views);
    let mut done = std::net::TcpStream::connect(base.strip_prefix("http://").unwrap()).unwrap();
    done.write_all(b"GET /stop HTTP/1.0\r\n\r\n").unwrap();
    server.join().unwrap();
    assert_eq!(hits.load(Ordering::SeqCst), 0);
}

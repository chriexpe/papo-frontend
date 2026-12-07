//! Synthetic first-party sessions served over loopback through the installed WPE network
//! process. Keeps provider identity, disk growth, and cache reclamation reproducible.

use super::{Events, PageHost, PageSpec, WebEvent, WebViews, site_storage};
use rune::NativeSurface;
use std::{
    io::{BufRead, BufReader, Write},
    net::{TcpListener, TcpStream},
    sync::{Arc, mpsc},
    time::{Duration, Instant},
};

const ASSET_BYTES: usize = 256 * 1024;
const TIMEOUT: Duration = Duration::from_secs(20);

struct Server {
    address: String,
    receipts: mpsc::Receiver<String>,
    serving: Option<std::thread::JoinHandle<()>>,
}

impl Server {
    fn new() -> std::io::Result<Self> {
        let listener = TcpListener::bind(("127.0.0.1", 0))?;
        let address = listener.local_addr()?.to_string();
        let (sent, receipts) = mpsc::channel();
        let serving = std::thread::spawn(move || {
            let mut jobs = Vec::new();
            for incoming in listener.incoming() {
                let Ok(stream) = incoming else { break };
                if sent.send(String::new()).is_err() {
                    break;
                }
                let sent = sent.clone();
                jobs.push(std::thread::spawn(move || respond(stream, &sent)));
                jobs.retain(|job| !job.is_finished());
            }
            for job in jobs {
                let _ = job.join();
            }
        });
        Ok(Self {
            address,
            receipts,
            serving: Some(serving),
        })
    }

    fn received(&self, target: &str) -> bool {
        let start = Instant::now();
        while let Ok(path) = self
            .receipts
            .recv_timeout(TIMEOUT.saturating_sub(start.elapsed()))
        {
            if path == target {
                return true;
            }
        }
        false
    }
}

impl Drop for Server {
    fn drop(&mut self) {
        drop(std::mem::replace(&mut self.receipts, mpsc::channel().1));
        let _ = TcpStream::connect(&self.address);
        if let Some(serving) = self.serving.take() {
            let _ = serving.join();
        }
    }
}

fn respond(mut stream: TcpStream, sent: &mpsc::Sender<String>) {
    if stream
        .set_read_timeout(Some(Duration::from_secs(1)))
        .is_err()
    {
        return;
    }
    let mut request = String::new();
    if BufReader::new(&stream).read_line(&mut request).is_err() {
        return;
    }
    let Some(path) = request.split_ascii_whitespace().nth(1) else {
        return;
    };
    let _ = sent.send(path.to_owned());
    let (cache, kind, body) = match path {
        "/seed" => ("no-store", "text/html", br"<body>storage<script>
            document.cookie='fixture=browser; Path=/; Max-Age=3600';
            localStorage.setItem('fixture','browser');
            (async()=>{for(let i=0;i<16;i++){await (await fetch('/asset'+i)).arrayBuffer();}
            await fetch('/seeded');})()</script>".to_vec()),
        "/isolated" => ("no-store", "text/html", br"<body>isolation<script>fetch(!document.cookie && localStorage.getItem('fixture')===null ? '/isolated-site' : '/shared-site')</script>".to_vec()),
        "/check" => ("no-store", "text/html", br"<body>identity<script>
            fetch(document.cookie.includes('fixture=browser') && localStorage.getItem('fixture')==='browser'
                ? '/identity-present' : '/identity-missing');</script>".to_vec()),
        p if p.starts_with("/asset") => {
            let Ok(n) = p.trim_start_matches("/asset").parse::<u8>() else {return};
            ("public, max-age=3600", "application/octet-stream", vec![n; ASSET_BYTES])
        }
        _ => ("no-store", "text/plain", Vec::new()),
    };
    if write!(stream, "HTTP/1.1 200 OK\r\nCache-Control: {cache}\r\nContent-Type: {kind}\r\nContent-Length: {}\r\nConnection: close\r\n\r\n", body.len()).is_ok() {
        let _ = stream.write_all(&body);
    }
}

fn open(views: &WebViews, server: &Server, id: u64, site: &str, path: &str) {
    views.open(
        id,
        PageSpec {
            address: format!("http://{}{path}", server.address),
            keeps: Arc::new(|_| true),
            site: site.into(),
            size_pt: [320.0, 180.0],
            scale: 1.0,
            surface: NativeSurface::new(),
            muted: true,
        },
    );
}

fn storage_event(
    events: &mpsc::Receiver<WebEvent>,
    predicate: impl Fn(site_storage::Usage) -> bool,
) -> Result<site_storage::Usage, mpsc::RecvTimeoutError> {
    let until = Instant::now() + TIMEOUT;
    loop {
        let event = events.recv_timeout(until.saturating_duration_since(Instant::now()))?;
        if let WebEvent::Storage(usage) = event
            && predicate(usage)
        {
            return Ok(usage);
        }
    }
}

#[test]
#[ignore = "needs WPE WebKit and a GPU"]
#[expect(
    clippy::print_stderr,
    reason = "native fixture records advisory before and after allocation"
)]
fn closing_the_last_page_of_an_over_budget_site_reclaims_cache_and_preserves_identity() {
    if !super::tests::in_web_process() {
        return;
    }
    let test_dir = tempfile::tempdir().expect("native storage fixture");
    let (sender, events) = mpsc::channel();
    let sink: Events = Arc::new(move |event| {
        let _ = sender.send(event);
    });
    let views = WebViews::with_storage_target(test_dir.path().to_owned(), None, sink, 1024 * 1024);
    assert_eq!(
        events
            .recv_timeout(TIMEOUT)
            .expect("native storage fixture"),
        WebEvent::Ready
    );
    let server = Server::new().expect("native storage fixture");
    open(&views, &server, 1, "youtube", "/seed");
    assert!(server.received("/seeded"));
    open(&views, &server, 2, "youtube", "/check");
    assert!(server.received("/identity-present"));
    open(&views, &server, 3, "spotify", "/isolated");
    assert!(server.received("/isolated-site"));
    let deadline = Instant::now() + Duration::from_secs(5);
    while site_storage::measure(test_dir.path())
        .unwrap()
        .usage
        .cache_bytes
        < 2 * 1024 * 1024
        && Instant::now() < deadline
    {
        std::thread::sleep(Duration::from_millis(20));
    }
    views.close(1);
    views.close(3);
    // A second Papo account showing the same provider shares the device's session.
    // Closing the first one's page must not revoke that session or clear its active cache.
    let live = storage_event(&events, |usage| usage.cache_bytes >= 2 * 1024 * 1024)
        .expect("active cache accounting");
    views.close(2);
    let after = storage_event(&events, |usage| {
        usage.persistent_bytes != 0 && usage.cache_bytes < 1024 * 1024
    })
    .expect("inactive cache accounting");
    open(&views, &server, 4, "youtube", "/check");
    assert!(server.received("/identity-present"));
    views.close(4);
    views.clear_site("youtube".into());
    let until = Instant::now() + TIMEOUT;
    loop {
        let event = events
            .recv_timeout(until.saturating_duration_since(Instant::now()))
            .expect("explicit site clear");
        if let WebEvent::SiteData { site, has_data } = event
            && site == "youtube"
        {
            assert!(!has_data);
            break;
        }
    }
    open(&views, &server, 5, "youtube", "/isolated");
    assert!(server.received("/isolated-site"));
    views.close(5);
    drop(views);
    eprintln!(
        "native_web_cache_before_close={} native_web_cache_after_close={} protected_bytes={}",
        live.cache_bytes, after.cache_bytes, after.persistent_bytes
    );
}

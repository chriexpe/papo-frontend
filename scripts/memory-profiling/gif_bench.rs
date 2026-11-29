use std::io::Cursor;
use std::time::Instant;
use image::{AnimationDecoder, ImageDecoder};

fn main() {
    let dir = std::env::args().nth(1).expect("dir");
    let mut gifs: Vec<(usize, String, Vec<u8>)> = Vec::new();
    visit(std::path::Path::new(&dir), &mut gifs);
    // Sort by estimated full-res decoded size descending
    gifs.sort_by(|a, b| b.0.cmp(&a.0));
    gifs.truncate(10);

    println!("{:>9} {:>4} {:>5} | {:>7} {:>7} | {:>8} {:>8} {:>7} {:>6} | {:>8} {:>8} {:>6}",
        "WxH", "Fr", "FPS",
        "FullMs", "FullMB",
        "StrmP50", "StrmP95", "StrmMax", "CPU%",
        "400P50", "400P95", "400CPU%");
    println!("{}", "-".repeat(105));

    for (_, _, bytes) in &gifs {
        let dec = match image::codecs::gif::GifDecoder::new(Cursor::new(bytes.as_slice())) {
            Ok(d) => d,
            Err(_) => continue,
        };
        let (w, h) = dec.dimensions();

        // 1. Streaming full-res: decode each frame + premultiply (mimicking mip 0)
        let mut frame_us_full = Vec::new();
        let mut delays_ms = Vec::new();
        let t_all = Instant::now();
        let dec1 = image::codecs::gif::GifDecoder::new(Cursor::new(bytes.as_slice())).unwrap();
        let mut frames_iter = dec1.into_frames();
        loop {
            let t0 = Instant::now();
            let Some(res) = frames_iter.next() else { break };
            let Ok(frame) = res else { break };
            let (num, den) = frame.delay().numer_denom_ms();
            let ms = num as f64 / den.max(1) as f64;
            delays_ms.push(if ms <= 10.0 { 100.0 } else { ms });
            let buf = frame.into_buffer();
            let raw = buf.into_raw();
            // Simulate linear premultiply / mip0 copy cost
            let mut sum = 0u64;
            for chunk in raw.chunks_exact(4) {
                sum = sum.wrapping_add(chunk[3] as u64);
            }
            std::hint::black_box(sum);
            frame_us_full.push(t0.elapsed().as_micros() as u64);
        }
        let full_ms = t_all.elapsed().as_secs_f64() * 1000.0;
        let n = frame_us_full.len();
        if n < 2 { continue; }
        let avg_delay_ms: f64 = delays_ms.iter().sum::<f64>() / n as f64;
        let fps = 1000.0 / avg_delay_ms;

        // 2. Streaming with display-size downsample (400px) using rune_image::downsample_rgba
        let (nw, nh) = rune_image::scaled_dimensions(w, h, 400);
        let mut frame_us_400 = Vec::new();
        let dec2 = image::codecs::gif::GifDecoder::new(Cursor::new(bytes.as_slice())).unwrap();
        let mut frames_iter2 = dec2.into_frames();
        loop {
            let t0 = Instant::now();
            let Some(res) = frames_iter2.next() else { break };
            let Ok(frame) = res else { break };
            let buf = frame.into_buffer();
            let (_, _, scaled) = rune_image::downsample_rgba(w, h, buf.into_raw(), nw, nh).unwrap();
            std::hint::black_box(scaled.len());
            frame_us_400.push(t0.elapsed().as_micros() as u64);
        }

        frame_us_full.sort_unstable();
        frame_us_400.sort_unstable();
        let p50_f = frame_us_full[n / 2] as f64 / 1000.0;
        let p95_f = frame_us_full[(n * 95) / 100] as f64 / 1000.0;
        let max_f = *frame_us_full.last().unwrap() as f64 / 1000.0;
        let avg_f = (frame_us_full.iter().sum::<u64>() as f64 / n as f64) / 1000.0;
        let cpu_f = (avg_f / avg_delay_ms) * 100.0;

        let p50_4 = frame_us_400[n / 2] as f64 / 1000.0;
        let p95_4 = frame_us_400[(n * 95) / 100] as f64 / 1000.0;
        let avg_4 = (frame_us_400.iter().sum::<u64>() as f64 / n as f64) / 1000.0;
        let cpu_4 = (avg_4 / avg_delay_ms) * 100.0;

        let full_mb = (w as f64 * h as f64 * 4.0 * 4.0 / 3.0 * n as f64) / (1024.0 * 1024.0);
        println!("{:>4}x{:<4} {:>4} {:>5.1} | {:>6.0}ms {:>6.1}M | {:>6.2}ms {:>6.2}ms {:>5.2}ms {:>5.1}% | {:>6.2}ms {:>6.2}ms {:>5.1}%",
            w, h, n, fps, full_ms, full_mb,
            p50_f, p95_f, max_f, cpu_f,
            p50_4, p95_4, cpu_4);
    }
}

fn visit(dir: &std::path::Path, out: &mut Vec<(usize, String, Vec<u8>)>) {
    let Ok(rd) = std::fs::read_dir(dir) else { return };
    for e in rd.flatten() {
        let p = e.path();
        if p.is_dir() { visit(&p, out); continue; }
        let Ok(bytes) = std::fs::read(&p) else { continue };
        if bytes.len() < 13 || !(bytes.starts_with(b"GIF87a") || bytes.starts_with(b"GIF89a")) { continue; }
        let w = u16::from_le_bytes([bytes[6], bytes[7]]) as usize;
        let h = u16::from_le_bytes([bytes[8], bytes[9]]) as usize;
        if let Ok(d) = image::codecs::gif::GifDecoder::new(Cursor::new(bytes.as_slice())) {
            let cnt = d.into_frames().count();
            if cnt > 1 {
                out.push((w * h * cnt, String::new(), bytes));
            }
        }
    }
}

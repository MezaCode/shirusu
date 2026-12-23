//! Proofs for round 4 that need the inside of `mdmedia`. See regress4.rs.
use super::*;
use std::io::{Read, Write};
use std::time::Instant;

const COLORS: [[u8; 3]; 5] = [[0; 3], [40; 3], [255; 3], [200; 3], [90, 200, 120]];

fn draws(t: &str) -> Result<(), String> {
    mermaid(t, &COLORS, 1.0, 4096).map(|d| assert!(d.frames[0].image.pixels().iter().filter(|p| p.a() > 0).count() > 200, "{t}"))
}

// ------------------------------------------------------------------ 6: sequence diagrams

#[test]
fn u6_participants_need_not_all_be_declared() {
    assert_eq!(draws("sequenceDiagram\n  participant A\n  A->>Bob: hi\n  Bob-->>A: hello\n"), Ok(()));
}

/// All of them are declared here; the check does not know these arrows and lines.
#[test]
fn u6_related_other_valid_diagrams_that_are_refused() {
    let bad: Vec<_> = [
        "sequenceDiagram\n  participant A\n  participant B\n  A->>+B: hi\n  B-->>-A: hello\n",
        "sequenceDiagram\n  participant A\n  participant B\n  A<<->>B: hi\n",
        "sequenceDiagram\n  participant A\n  A->>A: hi\n  create participant B\n  A->>B: new\n",
    ]
    .iter()
    .filter_map(|t| draws(t).err().map(|e| format!("{e}: {t}")))
    .collect();
    assert!(bad.is_empty(), "{bad:#?}");
}

#[test]
fn u6_guard_diagrams_and_real_mistakes() {
    for t in [
        "sequenceDiagram\n  Ann->>Bob: Hello\n  Bob-->>Ann: Hi",
        "sequenceDiagram\n  participant A as Ann\n  actor B as Bob\n  A->>B: Hello\n  loop daily\n  B-->>A: Hi\n  end",
        "graph TD\n  subgraph one\n  A-->B\n  end",
    ] {
        assert_eq!(draws(t), Ok(()), "{t}");
    }
    // These are explained, not drawn.
    for t in ["graph TD\n  subgraph one\n  A-->B", "graph TD\n  A-->B\n  -->C", "%%{init: {oops}%%\ngraph TD\n  A-->B"] {
        assert!(draws(t).is_err(), "{t}");
    }
}

// ------------------------------------------------------------------ 7: memory of pictures

/// A page is left while its picture is on the way, and shown again.
#[test]
fn u7_a_picture_that_arrives_twice_is_counted_once() {
    let l = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
    let src = Source::Web(format!("http://{}/a.png", l.local_addr().unwrap()));
    let mut png = Vec::new();
    image::RgbImage::new(200, 100).write_to(&mut std::io::Cursor::new(&mut png), image::ImageFormat::Png).unwrap();
    let ctx = egui::Context::default();
    let mut m = Media::default();
    let mut waiting = Vec::new();
    for _ in 0..2 {
        m.forget_waiting();
        assert!(matches!(m.get(&ctx, &src), State::Loading));
        // The download has begun, so it cannot be called off.
        let (mut s, _) = l.accept().unwrap();
        let _ = s.read(&mut [0; 4096]);
        waiting.push(s);
    }
    for mut s in waiting {
        write!(s, "HTTP/1.1 200 OK\r\nContent-Length: {}\r\nConnection: close\r\n\r\n", png.len()).unwrap();
        s.write_all(&png).unwrap();
    }
    let t = Instant::now();
    while t.elapsed() < Duration::from_millis(1500) {
        m.poll(&ctx);
        std::thread::sleep(Duration::from_millis(10));
    }
    assert!(matches!(m.get(&ctx, &src), State::Ready(_)), "test setup");
    assert_eq!(m.bytes, 200 * 100 * 4);
}

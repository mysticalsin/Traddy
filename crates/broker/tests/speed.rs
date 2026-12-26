//! `cargo test --release -p traddy-broker --test speed -- --ignored --nocapture`
mod common;
use common::*;
use traddy_domain::*;

#[test]
#[ignore = "only meaningful in release"]
fn two_million_idle_bars_a_second() {
    let mut b = broker(config(20, 1));
    let n = 5_000_000;
    let start = std::time::Instant::now();
    for i in 0..n {
        let x = 200_000 + (i * 7919) % 500;
        std::hint::black_box(b.on_bar(&bar(i, x, x + 20, x - 20, x + 5), Tf::M1));
    }
    let rate = n as f64 / start.elapsed().as_secs_f64();
    println!("idle: {rate:.0} bars per second");
    assert!(rate >= 2_000_000.0);

    let mut b = broker(config(20, 1));
    b.submit(&market("a", Side::Buy, Some(1000.0), Some(3000.0)), T0).unwrap();
    let start = std::time::Instant::now();
    for i in 0..n / 5 {
        let x = 200_000 + (i * 7919) % 500;
        std::hint::black_box(b.on_bar(&bar(i, x, x + 20, x - 20, x + 5), Tf::M1));
    }
    println!("one open position: {:.0} bars per second", (n / 5) as f64 / start.elapsed().as_secs_f64());
}

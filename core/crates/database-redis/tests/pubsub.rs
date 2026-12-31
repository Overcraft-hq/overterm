//! Pub/Sub against `overterm-fakes`' Redis: channels and a pattern listened
//! to on a connection of their own, what is published heard, the console's
//! connection still free; dropped, the listening stops.

use std::sync::mpsc;
use std::time::Duration;

use futures::executor::block_on;
use overterm_database::connection::SslMode;
use overterm_database_redis::{Heard, RedisConfig, RedisDriver, is_pattern};
use overterm_fakes::databases::redis::FakeRedis;

fn driver(redis: &FakeRedis, runtime: &tokio::runtime::Runtime) -> RedisDriver {
    let config = RedisConfig {
        host: "127.0.0.1".into(),
        port: redis.port(),
        user: String::new(),
        password: Some(zeroize::Zeroizing::new("made-up".into())),
        database: String::new(),
        ssl_mode: SslMode::Disable,
        server_name: None,
        read_only: false,
    };
    RedisDriver::new(config, runtime.handle().clone())
}

fn publish(driver: &RedisDriver, channel: &str, message: &str) -> String {
    let words = vec!["PUBLISH".to_owned(), channel.to_owned(), message.to_owned()];
    block_on(driver.command(words, None)).unwrap().text().unwrap_or_default()
}

#[test]
fn channels_and_patterns_are_heard_until_dropped() {
    let runtime = tokio::runtime::Runtime::new().unwrap();
    let redis = FakeRedis::start(Some("made-up")).unwrap();
    let driver = driver(&redis, &runtime);
    assert!(is_pattern("orders.*") && !is_pattern("news"));

    let (tell, heard) = mpsc::channel();
    let listening = driver.listen(&["news".to_owned(), "orders.*".to_owned()], move |it| {
        let _ = tell.send(it.map_err(|it| it.to_string()));
    });
    // Both subscribed before anything is published: the fake says each.
    let subscribed = |redis: &FakeRedis| {
        let asked = redis.asked();
        asked.iter().any(|it| it == &["SUBSCRIBE", "news"])
            && asked.iter().any(|it| it == &["PSUBSCRIBE", "orders.*"])
    };
    for _ in 0..200 {
        if subscribed(&redis) {
            break;
        }
        std::thread::sleep(Duration::from_millis(10));
    }
    assert!(subscribed(&redis), "{:?}", redis.asked());
    std::thread::sleep(Duration::from_millis(50));

    assert_eq!(publish(&driver, "news", "hello"), "1", "the console's connection is free");
    assert_eq!(publish(&driver, "orders.new", "7"), "1");
    let wait = Duration::from_secs(5);
    let first = heard.recv_timeout(wait).unwrap().unwrap();
    assert_eq!(first, Heard { channel: "news".into(), pattern: None, message: "hello".into() });
    let second = heard.recv_timeout(wait).unwrap().unwrap();
    assert_eq!(
        second,
        Heard {
            channel: "orders.new".into(),
            pattern: Some("orders.*".into()),
            message: "7".into()
        }
    );

    drop(listening);
    std::thread::sleep(Duration::from_millis(100));
    // Its connection closed, nobody hears: the fake lets it go once a write
    // to it fails, which the system may let one write pass before.
    let mut heard_by = String::new();
    for _ in 0..50 {
        heard_by = publish(&driver, "news", "gone");
        if heard_by == "0" {
            break;
        }
        std::thread::sleep(Duration::from_millis(20));
    }
    assert_eq!(heard_by, "0");
    assert!(heard.recv_timeout(Duration::from_millis(200)).is_err(), "nothing after it stopped");
}

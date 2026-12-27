//! Kafka's admin requests and answers (`kafka_wire`'s CreateTopics,
//! DeleteTopics, DescribeConfigs, IncrementalAlterConfigs, OffsetCommit) and
//! a reset's plan, against the bytes and words Swift's `KafkaTests` holds
//! them to (`testTopicAdminBytes`, `testOffsetCommitAndPlan`).

use std::collections::BTreeMap;

use overterm_database::kafka_wire::{self as wire, ConfigChange, NewTopic, ResetTarget, Writer};

fn topic(name: &str, configs: &[(&str, &str)]) -> NewTopic {
    NewTopic {
        name: name.into(),
        partitions: -1,
        replication: -1,
        configs: configs.iter().map(|(k, v)| (k.to_string(), v.to_string())).collect(),
    }
}

#[test]
fn topic_admin_bytes() {
    // CreateTopics 7: compact, the broker's defaults as -1, no assignment.
    let create = wire::create_topics_request(7, &topic("t", &[("retention.ms", "1")]), false);
    let mut expected = vec![2, 2, 0x74, 255, 255, 255, 255, 255, 255, 1, 2, 13];
    expected.extend(b"r");
    assert_eq!(&create[..13], expected.as_slice());
    // Before 4, -1 isn't taken: 1 and 1.
    let old = wire::create_topics_request(3, &topic("t", &[]), false);
    assert_eq!(&old[7..13], [0, 0, 0, 1, 0, 1]);
    let mut w = Writer::new(true);
    w.int32(0);
    w.array(Some(&["t"]), |w, name| {
        w.string(Some(name));
        w.uuid(Some(&(1..=16).collect::<Vec<u8>>()));
        w.int16(36);
        w.string(Some("Topic 't' already exists."));
        w.int32(-1);
        w.int16(-1);
        w.array::<i32>(None, |_, _| {});
        w.tags();
    });
    w.tags();
    let refused = wire::create_topics(&w.bytes, 7).unwrap_err();
    assert!(refused.message.contains("TOPIC_ALREADY_EXISTS"), "{}", refused.message);
    assert!(refused.message.ends_with("— Topic 't' already exists.."), "{}", refused.message);

    // DeleteTopics 6 by name, its id zero.
    let mut expected = vec![2, 2, 0x74];
    expected.extend([0; 16]);
    expected.extend([0, 0, 0, 0x75, 0x30, 0]);
    assert_eq!(wire::delete_topics_request(6, "t"), expected);

    // DescribeConfigs 4: a sensitive value never kept.
    let mut d = Writer::new(true);
    d.int32(0);
    d.array(Some(&["t"]), |w, name| {
        w.int16(0);
        w.string(None);
        w.int8(2);
        w.string(Some(name));
        let configs =
            [("retention.ms", "1000", 1i8, false), ("sasl.jaas.config", "secret", 5, true)];
        w.array(Some(&configs), |w, (key, value, source, sensitive)| {
            w.string(Some(key));
            w.string(Some(value));
            w.bool(false);
            w.int8(*source);
            w.bool(*sensitive);
            w.array::<i32>(Some(&[]), |_, _| {});
            w.int8(0);
            w.string(None);
            w.tags();
        });
        w.tags();
    });
    d.tags();
    let configs = wire::describe_configs(&d.bytes, 4).unwrap();
    assert_eq!(
        configs.iter().map(|it| it.name.as_str()).collect::<Vec<_>>(),
        ["retention.ms", "sasl.jaas.config"]
    );
    assert_eq!(configs[0].value.as_deref(), Some("1000"));
    assert!(configs[0].is_own());
    assert_eq!(configs[0].origin(), "set on the topic");
    assert_eq!(configs[1].value, None, "sensitive: never kept");

    // IncrementalAlterConfigs 1: SET 0 with its value, DELETE 1 with none.
    let alter = wire::incremental_alter_configs_request(
        1,
        "t",
        &[ConfigChange::Set("a".into(), "1".into()), ConfigChange::Reset("b".into())],
        false,
    );
    assert_eq!(alter, [2, 2, 2, 0x74, 3, 2, 0x61, 0, 2, 0x31, 0, 2, 0x62, 1, 0, 0, 0, 0, 0]);
}

#[test]
fn classic_admin_answers_are_read() {
    // CreateTopics 2: no partitions said; the topic made.
    let mut w = Writer::new(false);
    w.int32(0);
    w.array(Some(&["t"]), |w, name| {
        w.string(Some(name));
        w.int16(0);
        w.string(None);
    });
    assert_eq!(wire::create_topics(&w.bytes, 2).unwrap(), (None, None));
    // DeleteTopics 1: no message before 5.
    let mut w = Writer::new(false);
    w.int32(0);
    w.array(Some(&["t"]), |w, name| {
        w.string(Some(name));
        w.int16(73);
    });
    let refused = wire::delete_topics(&w.bytes, 1).unwrap_err();
    assert_eq!(
        refused.message,
        "The topic wasn't deleted: TOPIC_DELETION_DISABLED — the cluster has delete.topic.enable off."
    );
    // IncrementalAlterConfigs 0: done.
    let mut w = Writer::new(false);
    w.int32(0);
    w.array(Some(&["t"]), |w, name| {
        w.int16(0);
        w.string(None);
        w.int8(2);
        w.string(Some(name));
    });
    wire::incremental_alter_configs(&w.bytes, 0).unwrap();
    // Cut short: never a panic, an error.
    assert!(wire::incremental_alter_configs(&w.bytes[..w.bytes.len() - 2], 0).is_err());
    assert!(wire::describe_configs(&[0, 0, 0, 0, 0, 0, 0, 1], 1).is_err());
    assert_eq!(wire::refusal(0, Some("x")), None);
    assert_eq!(wire::refusal(40, Some("")), Some("INVALID_CONFIG".into()));
}

#[test]
fn offset_commit_and_plan() {
    let offsets = BTreeMap::from([("t".to_string(), BTreeMap::from([(0, 5i64)]))]);
    // OffsetCommit 9: compact, generation -1, no member, no instance, no retention.
    assert_eq!(
        wire::offset_commit_request(9, "g", &offsets),
        [
            2, 0x67, 255, 255, 255, 255, 1, 0, 2, 2, 0x74, 2, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 5,
            255, 255, 255, 255, 1, 0, 0, 0
        ]
    );
    // 2: classic, the broker's retention.
    let mut expected = vec![0, 1, 0x67, 255, 255, 255, 255, 0, 0];
    expected.extend([255; 8]);
    expected.extend([0, 0, 0, 1, 0, 1, 0x74, 0, 0, 0, 1, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 5, 0, 0]);
    assert_eq!(wire::offset_commit_request(2, "g", &offsets), expected);
    let refused: [u8; 24] =
        [0, 0, 0, 0, 2, 2, 0x74, 3, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 1, 0, 68, 0, 0, 0];
    let answer = wire::offset_commit(&refused, 9).unwrap();
    assert_eq!(answer, [("t".to_string(), 1, 68)]);
    assert!(wire::offset_commit(&refused[..20], 9).is_err(), "cut short");

    // The plan: earliest, latest, a time (none after it: the end), an offset kept within bounds.
    let by = |pairs: &[(i32, i64)]| {
        BTreeMap::from([("t".to_string(), pairs.iter().copied().collect::<BTreeMap<_, _>>())])
    };
    let partitions = BTreeMap::from([("t".to_string(), vec![0, 1])]);
    let current = by(&[(0, 7)]);
    let earliest = by(&[(0, 2), (1, 0)]);
    let latest = by(&[(0, 10), (1, 4)]);
    let plan = |to: ResetTarget, found: BTreeMap<String, BTreeMap<i32, i64>>| {
        wire::reset_plan(&partitions, &current, &earliest, &latest, &found, &to)
            .into_iter()
            .map(|it| it.new)
            .collect::<Vec<_>>()
    };
    assert_eq!(plan(ResetTarget::Earliest, BTreeMap::new()), [2, 0]);
    assert_eq!(plan(ResetTarget::Latest, BTreeMap::new()), [10, 4]);
    assert_eq!(plan(ResetTarget::Timestamp(1), by(&[(0, 6), (1, -1)])), [6, 4]);
    assert_eq!(plan(ResetTarget::Offset(3), BTreeMap::new()), [3, 3]);
    assert_eq!(
        plan(ResetTarget::Offset(0), BTreeMap::new()),
        [2, 0],
        "below the earliest: the earliest"
    );
    assert_eq!(plan(ResetTarget::Offset(99), BTreeMap::new()), [10, 4], "past the end: the end");
    let moves = wire::reset_plan(
        &partitions,
        &current,
        &earliest,
        &latest,
        &BTreeMap::new(),
        &ResetTarget::Earliest,
    );
    assert_eq!(moves.iter().map(|it| it.current).collect::<Vec<_>>(), [Some(7), None]);
    assert_eq!(
        wire::reset_plan(
            &partitions,
            &BTreeMap::new(),
            &by(&[(0, 0)]),
            &by(&[(0, 1)]),
            &BTreeMap::new(),
            &ResetTarget::Earliest
        )
        .len(),
        1,
        "a partition whose bounds weren't read is left out"
    );
    // Only an empty group.
    assert_eq!(wire::reset_refusal("g", Some("Empty"), 0), None);
    assert_eq!(
        wire::reset_refusal("g", Some("Stable"), 2).as_deref(),
        Some(
            "“g” is Stable, 2 members — its offsets are reset only while it is empty. Stop its consumers, then reset."
        )
    );
    assert!(wire::reset_refusal("g", Some("PreparingRebalance"), 0).is_some());
    assert!(wire::reset_refusal("g", None, 0).is_some(), "a state not read: refused");
}

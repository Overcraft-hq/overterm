//! The form a model passes from the process to the app in.

use overterm_model3d::wire::{decode, encode};
use overterm_model3d::{Kind, Limits, Model, Texture};

use crate::hostile::{Random, is_whole};
use crate::{alone, fixtures, on_disk};

fn encoded(model: &Model) -> Vec<u8> {
    let mut bytes = Vec::new();
    encode(model, &mut bytes).unwrap();
    bytes
}

/// One with a picture, one with colours on its points, one with colours on
/// its triangles.
fn models() -> Vec<Model> {
    let folder = tempfile::tempdir().unwrap();
    fixtures::write(folder.path());
    ["lamp.3mf", "colours.ply", "tower.obj", "surfaces.igs"]
        .map(|name| on_disk(&folder.path().join(name)).unwrap())
        .into()
}

#[test]
fn a_model_is_the_same_on_the_other_side() {
    let mut models = models();
    let mut all = models[2].clone();
    all.shells = Some(3);
    all.parts[0].bounds = None;
    all.textures.push(Texture { width: 300, height: 100, rgba: vec![7; 120_000] });
    models.push(all);
    models.push(alone("ring.stl", fixtures::large_stl(60_000)).unwrap());
    for model in models {
        let bytes = encoded(&model);
        let mut rest = &*bytes;
        assert_eq!(decode(&mut rest, &Limits::default()).unwrap(), model);
        assert!(rest.is_empty());
    }
}

#[test]
fn half_an_answer_is_none() {
    for model in models() {
        let bytes = encoded(&model);
        for length in 0..bytes.len() {
            let error = decode(&mut &bytes[..length], &Limits::default()).unwrap_err();
            assert_eq!(error.kind, Kind::Reader);
        }
    }
}

#[test]
fn an_answer_past_the_limits_is_refused() {
    let model = &models()[0];
    let bytes = encoded(model);
    let limits = Limits::default();
    for limits in [
        Limits { triangles: 23, ..limits.clone() },
        Limits { vertices: 15, ..limits.clone() },
        Limits { parts: 1, ..limits.clone() },
        Limits { instances: 1, ..limits },
    ] {
        assert!(decode(&mut &*bytes, &limits).is_err(), "{limits:?}");
    }
}

#[test]
fn a_bent_answer_is_whole_or_refused() {
    for (number, model) in models().iter().enumerate() {
        let bytes = encoded(model);
        let mut read = 0;
        for round in 0..500 {
            let mut random = Random(11 ^ (number as u64) << 32 ^ round << 8);
            let mut bent = bytes.clone();
            for _ in 0..=random.below(3) {
                // Half of them where the counts are.
                let end = if random.below(2) == 0 { bent.len() } else { 200 };
                let at = random.below(end.min(bent.len()));
                bent[at] = random.next() as u8;
            }
            if let Ok(model) = decode(&mut &*bent, &Limits::default()) {
                read += 1;
                assert!(is_whole(&model), "{number}, round {round}");
            }
        }
        assert!(read > 0, "none of them was read");
    }
}

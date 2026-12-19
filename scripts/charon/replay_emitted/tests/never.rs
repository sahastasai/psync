//! Source-bound, finite evidence for V1; the universal model lemma is NeverRefine1737.lean.
use replay_emitted::{Item, enc, replay_state, rt};

const ORIGINAL: &str = include_str!("../src/replay_block.rs");
const INLINE: &str = include_str!("fixtures/v1_replay_block.rs");
const FROM: &str = "::core::result::Result::Err(p) => rt::resume(p),";
const TO: &str = "::core::result::Result::Err(p) => match p {},";

fn exact_rewrite(original: &str, inline: &str) -> bool {
    original.matches(FROM).count() == 1 && original.replace(FROM, TO) == inline
}

fn inline_state(__psync_items: Vec<Item>, out: &mut Vec<u32>) -> Result<(), u32> {
    static __PSYNC_LOOP_SITE_2: rt::Site = rt::Site;
    include!("fixtures/v1_replay_block.rs");
    Ok(())
}

#[test]
fn only_the_empty_arm_changes() {
    let _: fn(core::convert::Infallible) -> ! = rt::resume;
    let runtime = include_str!("../src/lib.rs");
    assert_eq!(
        runtime
            .matches("pub type Payload = core::convert::Infallible;")
            .count(),
        1
    );
    assert_eq!(
        runtime
            .matches("pub fn resume(payload: Payload) -> ! {\n        match payload {}\n    }")
            .count(),
        1
    );
    assert!(exact_rewrite(ORIGINAL, INLINE));
    // Source-drift controls: unchanged, changed rest, or two candidate arms must fail.
    assert!(!exact_rewrite(ORIGINAL, ORIGINAL));
    assert!(!exact_rewrite(
        ORIGINAL,
        &INLINE.replace("out.push(value)", "out.push(0)")
    ));
    assert!(!exact_rewrite(&format!("{ORIGINAL}\n{FROM}"), INLINE));
}

fn compare(os: &[Result<u32, u32>], initial: Vec<u32>) {
    let (mut original, mut inline, mut reference) = (initial.clone(), initial.clone(), initial);
    let a = replay_state(os.iter().copied().map(enc).collect(), &mut original);
    let b = inline_state(os.iter().copied().map(enc).collect(), &mut inline);
    let c = os.iter().copied().try_for_each(|o| {
        reference.push(o?);
        Ok(())
    });
    assert_eq!((&a, &original), (&b, &inline), "{os:?}");
    assert_eq!((a, original), (c, reference), "{os:?}");
}

#[test]
fn original_inline_and_sequential_state_agree() {
    let alphabet = [Ok(0), Ok(1), Err(7), Err(8)];
    let mut count = 0;
    for n in 0..=4u32 {
        for code in 0..4u32.pow(n) {
            let os: Vec<_> = (0..n)
                .map(|k| alphabet[(code / 4u32.pow(k) % 4) as usize])
                .collect();
            for out in [vec![], vec![3], vec![3, 3]] {
                compare(&os, out);
                count += 1;
            }
        }
    }
    assert_eq!(count, 1023);
    compare(&[Ok(u32::MAX), Err(91), Err(92)], vec![44]);
}

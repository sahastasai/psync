use replay_emitted::{Item, emitted_prefix, enc, replay_state};
use std::{
    future::Future,
    pin::pin,
    task::{Context, Poll, Waker},
};

fn ready<F: Future>(f: F) -> F::Output {
    match pin!(f).poll(&mut Context::from_waker(Waker::noop())) {
        Poll::Ready(v) => v,
        Poll::Pending => panic!("supplied outcome must be ready"),
    }
}
fn decode(item: Item) -> Result<u32, u32> {
    match item {
        Ok((None, Some((v,)))) => Ok(v),
        Ok((Some(e), None)) => Err(e.0),
        _ => panic!("outside the prefix image"),
    }
}
fn sequential(os: &[Result<u32, u32>], out: &mut Vec<u32>) -> Result<(), u32> {
    for o in os {
        out.push((*o)?);
    }
    Ok(())
}
fn check(os: &[Result<u32, u32>], initial: Vec<u32>) {
    let (mut a, mut b) = (initial.clone(), initial);
    let items = os
        .iter()
        .map(|&o| {
            let emitted = ready(emitted_prefix(o));
            assert_eq!(decode(emitted), decode(enc(o)));
            ready(emitted_prefix(o))
        })
        .collect();
    assert_eq!(
        (replay_state(items, &mut a), a),
        (sequential(os, &mut b), b),
        "{os:?}"
    );
}

#[test]
fn state_survives_first_error_and_rest_stops() {
    let mut out = vec![44];
    let r = replay_state(
        [Ok(1), Ok(2), Err(91), Ok(3), Err(92)]
            .map(|o| ready(emitted_prefix(o)))
            .into(),
        &mut out,
    );
    assert_eq!(r, Err(91));
    assert_eq!(out, [44, 1, 2]);
}

#[test]
fn source_decoder_covers_distinct_repeated_and_two_errors() {
    for os in [
        vec![],
        vec![Ok(1), Ok(2), Ok(3)],
        vec![Ok(5), Ok(5), Ok(5)],
        vec![Ok(5), Err(91), Err(92)],
        vec![Err(92), Err(91)],
        vec![Ok(u32::MAX), Err(u32::MAX), Ok(0)],
    ] {
        check(&os, vec![9, 9]);
    }
}

#[test]
fn exhaustive_state_contract() {
    let alphabet = [Ok(0), Ok(1), Err(7), Err(8)];
    let mut count = 0;
    for n in 0..=4u32 {
        for code in 0..4u32.pow(n) {
            let os: Vec<_> = (0..n)
                .map(|k| alphabet[(code / 4u32.pow(k) % 4) as usize])
                .collect();
            for out in [vec![], vec![3], vec![3, 3]] {
                check(&os, out);
                count += 1;
            }
        }
    }
    assert_eq!(count, 1023);
}

// The old return-only observation cannot distinguish an extra state write on an error.
#[test]
fn return_equality_does_not_imply_state_equality() {
    let mut a = vec![44];
    let result = replay_state([Ok(1), Err(91)].map(enc).into(), &mut a);
    let mut b = a.clone();
    b.push(0);
    assert_eq!(result.map(|()| a.clone()), result.map(|()| b.clone()));
    assert_ne!((result, a), (result, b));
}

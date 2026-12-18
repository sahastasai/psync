async |(item, delay)| {
    let mut __psync_e2_0_0 = ::core::option::Option::None;
    #[allow(unused_labels, unreachable_code, clippy::let_unit_value)]
    let __psync_out = '__psync_chain2: {
        rt::prefix_at::<2, 0>(&__PSYNC_LOOP_SITE_2);
        let value = match rt::Branch::branch(
            read_item(item, delay).await,
        ) {
            ::core::result::Result::Ok(v) => v,
            ::core::result::Result::Err(r) => {
                __psync_e2_0_0 = ::core::option::Option::Some(r);
                break '__psync_chain2 (::core::option::Option::None);
            }
        };
        ::core::option::Option::Some((value,))
    };
    (__psync_e2_0_0, __psync_out)
}

#![expect(
    clippy::redundant_pub_crate,
    reason = "unreachable_pub rejects plain pub in a binary crate, so pub(crate) is the only visibility"
)]

pub(crate) mod placeholder;

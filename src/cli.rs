#![expect(
    clippy::redundant_pub_crate,
    reason = "unreachable_pub rejects plain pub in a binary crate, so pub(crate) is the only visibility"
)]

use clap::Parser;

#[derive(Debug, Parser)]
#[command(version, about)]
pub(crate) struct Cli {
    #[arg(long)]
    pub(crate) profile: Option<String>,
    #[arg(long)]
    pub(crate) region: Option<String>,
}

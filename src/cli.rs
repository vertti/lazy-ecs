use clap::Parser;

#[derive(Debug, Parser)]
#[command(version, about)]
pub(crate) struct Cli {
    #[arg(
        long,
        value_name = "NAME",
        help = "AWS profile to use for authentication"
    )]
    pub(crate) profile: Option<String>,
    #[arg(
        long,
        value_name = "REGION",
        help = "AWS region (overrides AWS_REGION and AWS_DEFAULT_REGION)"
    )]
    pub(crate) region: Option<String>,
}

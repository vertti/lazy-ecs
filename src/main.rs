mod app;
mod cli;
mod runtime;
mod screens;
mod ui;

use std::io::{self, Write as _};
use std::process::ExitCode;

use clap::Parser as _;
use lazy_ecs_aws::{Aws, AwsError, AwsErrorKind};
use lazy_ecs_core::AuthOptions;
use lazy_ecs_core::time::TimeZone;

use crate::app::{Context, ScreenId};
use crate::cli::Cli;
use crate::screens::placeholder::PlaceholderScreen;

const STARTUP_EXIT_CODE: u8 = 2;

fn main() -> ExitCode {
    let cli = Cli::parse();
    match run(cli) {
        Ok(()) => ExitCode::SUCCESS,
        Err(err) => match err.downcast_ref::<AwsError>() {
            Some(aws) if aws.kind == AwsErrorKind::Credentials => {
                drop(writeln!(io::stderr(), "error: {}", aws.message));
                ExitCode::from(STARTUP_EXIT_CODE)
            }
            _ => {
                drop(writeln!(io::stderr(), "error: {err:#}"));
                ExitCode::FAILURE
            }
        },
    }
}

fn run(cli: Cli) -> anyhow::Result<()> {
    let auth = AuthOptions {
        profile: cli.profile,
        region: cli.region,
    };
    let time_zone = TimeZone::system();
    runtime::block_on(async {
        let aws = Aws::connect(&auth).await?;
        let context = Context {
            profile_label: aws.profile_label().to_owned(),
            region: aws.region().to_owned(),
            account_id: None,
            time_zone,
        };
        let root = Box::new(PlaceholderScreen::new(ScreenId::next()));
        runtime::run(&aws, context, root).await?;
        anyhow::Ok(())
    })??;
    Ok(())
}

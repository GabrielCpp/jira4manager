use std::time::Duration;

use anyhow::{Context, Result};
use clap::{Args, Parser, Subcommand};
use jira_api::local_jira::{FakeJira, http};
use jira_api::scenario;

#[derive(Parser)]
#[command(name = "xtask")]
struct Cli {
    #[command(subcommand)]
    command: Command,
}

#[derive(Subcommand)]
enum Command {
    FakeJira(FakeJiraArgs),
}

#[derive(Args)]
struct FakeJiraArgs {
    #[arg(long)]
    port: u16,
    #[arg(long, env = "FAKE_JIRA_BIND", default_value = "127.0.0.1")]
    bind: String,
    #[arg(long)]
    refuse_writes: Option<u16>,
    #[arg(long)]
    delay_ms: Option<u64>,
    #[arg(long)]
    transition_screen: Option<String>,
    #[arg(long = "scenario", value_name = "NAME[=ARG]")]
    scenarios: Vec<String>,
}

#[tokio::main]
async fn main() -> Result<()> {
    match Cli::parse().command {
        Command::FakeJira(args) => fake_jira(args).await,
    }
}

async fn fake_jira(args: FakeJiraArgs) -> Result<()> {
    let fake = FakeJira::mockup_world();
    for spec in &args.scenarios {
        scenario::apply(&fake, spec).map_err(anyhow::Error::msg)?;
    }
    if let Some(status) = args.refuse_writes {
        fake.refuse_writes(status);
    }
    if let Some(millis) = args.delay_ms {
        fake.delay(Duration::from_millis(millis));
    }
    if let Some(name) = &args.transition_screen {
        fake.transition_screen(name);
    }
    let listener = tokio::net::TcpListener::bind((args.bind.as_str(), args.port))
        .await
        .with_context(|| format!("cannot listen on {}:{}", args.bind, args.port))?;
    let bound = listener.local_addr().context("fake-jira has no address")?;
    eprintln!("fake-jira listening on {}:{}", args.bind, bound.port());
    http::serve(listener, fake)
        .await
        .context("fake-jira stopped")
}

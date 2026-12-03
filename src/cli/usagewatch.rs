use clap::Subcommand;

#[derive(Debug, Subcommand)]
pub enum UsagewatchAction {
    #[command(about = "Poll the usage adapters and write the board")]
    Refresh,
    #[command(about = "Print the usage board as compact JSON")]
    Status,
    #[command(about = "Print the action for the current service")]
    Decide,
    #[command(about = "Merge one service JSON document from stdin")]
    Ingest {
        #[arg(long, value_name = "SERVICE")]
        service: String,
    },
    #[command(about = "Refresh until the parent process exits. Exits 0 if the lock is held")]
    Run,
    #[command(about = "Start the next service when the mode is auto and the handoff note exists")]
    Move,
}

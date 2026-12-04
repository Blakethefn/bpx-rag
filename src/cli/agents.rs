use clap::{Subcommand, ValueEnum};

#[derive(Debug, Clone, Copy, PartialEq, Eq, ValueEnum)]
pub enum Mode {
    Read,
    Edit,
}

#[derive(Debug, Subcommand)]
pub enum AgentsAction {
    #[command(about = "Start a worker task and return its job ID")]
    Submit {
        #[arg(long, value_name = "TASK")]
        task: String,
        #[arg(long, default_value = "auto", value_parser = ["auto", "claude", "codex"])]
        service: String,
        #[arg(long, value_enum, default_value_t = Mode::Read)]
        mode: Mode,
    },
    #[command(about = "Show recent worker jobs")]
    Status,
    #[command(about = "Read a worker result or current job status")]
    Result { id: String },
    #[command(about = "Request cancellation of a worker job")]
    Cancel { id: String },
    #[command(hide = true)]
    Worker { id: String },
}

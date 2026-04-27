use clap::{Parser, Subcommand};

mod analysis;
mod cli;
mod db;
mod embed_device;
mod indexer;
mod output;
mod search;

#[derive(Parser)]
#[command(name = "magento-index", about = "Index and query Adobe Commerce (Magento) codebases")]
struct Cli {
    #[command(subcommand)]
    command: Commands,
}

#[derive(Subcommand)]
enum Commands {
    /// Index or re-index a Magento root directory
    Index(cli::index::IndexArgs),
    /// Search for files by functionality description
    Search(cli::search::SearchArgs),
    /// Show what code must change if you modify a class/method/file
    Impact(cli::impact::ImpactArgs),
    /// Show index statistics
    Status(cli::status::StatusArgs),
}

fn main() -> anyhow::Result<()> {
    let cli = Cli::parse();
    match cli.command {
        Commands::Index(args) => cli::index::run(args),
        Commands::Search(args) => cli::search::run(args),
        Commands::Impact(args) => cli::impact::run(args),
        Commands::Status(args) => cli::status::run(args),
    }
}

use anyhow::{bail, Context, Result};
use clap::{Parser, Subcommand};
use ns_core::{env, judge, mutants, probe, report, scope};
use std::{fs, path::PathBuf, time::Duration};

#[derive(Parser)]
struct Cli {
    #[command(subcommand)]
    command: Commands,
}
#[derive(Subcommand)]
enum Commands {
    Survivors {
        #[arg(long)]
        outcomes: PathBuf,
    },
    Scope {
        #[arg(long)]
        workdir: PathBuf,
    },
    Probe {
        #[arg(long)]
        workdir: PathBuf,
        #[arg(long)]
        outcomes: PathBuf,
        #[arg(long)]
        mutant: String,
    },
    Judge {
        #[arg(long)]
        workdir: PathBuf,
        #[arg(long)]
        mutant: String,
        #[arg(long)]
        out: PathBuf,
        #[arg(long, default_value_t = 900)]
        timeout: u64,
    },
    Report {
        #[arg(long)]
        run: PathBuf,
        #[arg(long)]
        baseline_missed: Option<usize>,
        #[arg(long)]
        out: Option<PathBuf>,
    },
    Env {
        #[arg(long)]
        check: PathBuf,
    },
}
fn main() -> Result<()> {
    let value = match Cli::parse().command {
        Commands::Survivors { outcomes } => {
            serde_json::to_value(mutants::survivors(&fs::read_to_string(outcomes)?)?)?
        }
        Commands::Scope { workdir } => serde_json::to_value(scope::check(&workdir)?)?,
        Commands::Probe {
            workdir,
            outcomes,
            mutant,
        } => {
            let all = mutants::survivors(&fs::read_to_string(outcomes)?)?;
            let m = all
                .iter()
                .find(|m| m.name == mutant)
                .context("mutant not found among survivors")?;
            serde_json::to_value(probe::check(&workdir, m)?)?
        }
        Commands::Judge {
            workdir,
            mutant,
            out,
            timeout,
        } => serde_json::to_value(judge::judge(
            &workdir,
            &mutant,
            &out,
            &judge::Config {
                timeout: Duration::from_secs(timeout),
                ..Default::default()
            },
        )?)?,
        Commands::Report {
            run,
            baseline_missed,
            out,
        } => {
            let text = report::generate(&run, baseline_missed)?;
            let output = out.unwrap_or_else(|| run.join("morning-report.md"));
            fs::write(&output, text).with_context(|| format!("writing {}", output.display()))?;
            return Ok(());
        }
        Commands::Env { check } => {
            if !check.exists() {
                bail!("check path does not exist");
            }
            let tmp = env::tmp_dir("ns")?;
            serde_json::json!({"tmp_dir": tmp, "free_gib": env::free_disk_gib(&check)?})
        }
    };
    println!("{}", serde_json::to_string(&value)?);
    Ok(())
}

use anyhow::{bail, Context, Result};
use clap::{Parser, Subcommand};
use ns_core::{env, features::Features, judge, mutants, probe, report, scope};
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
        #[arg(long)]
        no_default_features: bool,
        #[arg(long = "feature")]
        features: Vec<String>,
    },
    Measure {
        #[arg(long)]
        workdir: PathBuf,
        #[arg(long)]
        out: PathBuf,
        #[arg(long, default_value_t = 60)]
        timeout_secs: u64,
        #[arg(long, default_value_t = 4)]
        jobs: usize,
        #[arg(long)]
        no_default_features: bool,
        #[arg(long = "feature")]
        features: Vec<String>,
    },
    Check {
        #[arg(long)]
        workdir: PathBuf,
        #[arg(long)]
        outcomes: PathBuf,
        #[arg(long)]
        out: PathBuf,
        #[arg(long, default_value_t = 900)]
        timeout: u64,
        #[arg(long)]
        no_default_features: bool,
        #[arg(long = "feature")]
        features: Vec<String>,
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
        #[arg(long)]
        no_default_features: bool,
        #[arg(long = "feature")]
        features: Vec<String>,
    },
    Report {
        #[arg(long)]
        run: PathBuf,
        #[arg(long)]
        baseline_missed: Option<usize>,
        /// Fixed local UTC offset in minutes (defaults to the machine's current offset).
        #[arg(long, allow_hyphen_values = true)]
        tz_offset_minutes: Option<i32>,
        #[arg(long)]
        out: Option<PathBuf>,
    },
    Env {
        #[arg(long)]
        check: PathBuf,
    },
}
fn local_offset_minutes() -> Result<i32> {
    let output = std::process::Command::new("date")
        .arg("+%z")
        .output()
        .context("obtaining local offset; pass --tz-offset-minutes instead")?;
    anyhow::ensure!(
        output.status.success(),
        "cannot obtain local offset; pass --tz-offset-minutes"
    );
    let zone = std::str::from_utf8(&output.stdout)?.trim();
    anyhow::ensure!(
        zone.len() == 5
            && (zone.starts_with('+') || zone.starts_with('-'))
            && zone[1..].bytes().all(|b| b.is_ascii_digit()),
        "invalid local offset; pass --tz-offset-minutes"
    );
    let hours: i32 = zone[1..3].parse()?;
    let minutes: i32 = zone[3..5].parse()?;
    anyhow::ensure!(hours <= 23 && minutes <= 59, "invalid local offset");
    Ok((hours * 60 + minutes) * if zone.starts_with('-') { -1 } else { 1 })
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
            no_default_features,
            features,
        } => {
            let all = mutants::survivors(&fs::read_to_string(outcomes)?)?;
            let m = all
                .iter()
                .find(|m| m.name == mutant)
                .context("mutant not found among survivors")?;
            serde_json::to_value(probe::check_with_features(
                &workdir,
                m,
                &Features {
                    no_default: no_default_features,
                    names: features,
                },
            )?)?
        }
        Commands::Measure {
            workdir,
            out,
            timeout_secs,
            jobs,
            no_default_features,
            features,
        } => serde_json::to_value(mutants::measure(
            &workdir,
            &out,
            timeout_secs,
            jobs,
            &Features {
                no_default: no_default_features,
                names: features,
            },
        )?)?,
        Commands::Check {
            workdir,
            outcomes,
            out,
            timeout,
            no_default_features,
            features,
        } => serde_json::to_value(judge::check(
            &workdir,
            &outcomes,
            &out,
            &judge::Config {
                timeout: Duration::from_secs(timeout),
                features: Features {
                    no_default: no_default_features,
                    names: features,
                },
                ..Default::default()
            },
        )?)?,
        Commands::Judge {
            workdir,
            mutant,
            out,
            timeout,
            no_default_features,
            features,
        } => serde_json::to_value(judge::judge(
            &workdir,
            &mutant,
            &out,
            &judge::Config {
                timeout: Duration::from_secs(timeout),
                features: Features {
                    no_default: no_default_features,
                    names: features,
                },
                ..Default::default()
            },
        )?)?,
        Commands::Report {
            run,
            baseline_missed,
            tz_offset_minutes,
            out,
        } => {
            let offset = match tz_offset_minutes {
                Some(value) => value,
                None => local_offset_minutes()?,
            };
            let text = report::generate_with_offset(&run, baseline_missed, offset)?;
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

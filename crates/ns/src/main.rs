use anyhow::{bail, Context, Result};
use clap::{Parser, Subcommand};
use ns_core::{
    env, features::Features, judge, memguard, mutants, permission, probe, report, scope, tool_guard,
};
use std::{ffi::OsString, fs, path::PathBuf, time::Duration};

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
        /// Resident-memory limit, in MB, for each test process tree cargo-mutants runs.
        #[arg(long = "test-rss-limit-mb", default_value_t = memguard::DEFAULT_TEST_RSS_LIMIT_MB)]
        test_rss_limit_mb: u64,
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
        /// Fixed UTC offset in minutes (defaults to UTC).
        #[arg(long, allow_hyphen_values = true)]
        tz_offset_minutes: Option<i32>,
        #[arg(long)]
        out: Option<PathBuf>,
    },
    /// Rewrite records in place with the report's redaction (home paths, user names, the
    /// macOS temporary root). Used on logs and records copied into `runs/`.
    Redact {
        #[arg(value_name = "FILE", required = true)]
        paths: Vec<PathBuf>,
    },
    Env {
        #[arg(long)]
        check: PathBuf,
    },
    /// Decide one Tirion `PermissionRequest` for `--prompt-permission-mode allow-expected`.
    /// Exit 2 refuses the call (stderr is the reason) and exit 0 leaves it to the mode.
    PermissionHook {
        /// File the hook appends one record to for each request it refuses.
        #[arg(long)]
        out: PathBuf,
        #[arg(long)]
        task: String,
        #[arg(long)]
        attempt: u64,
    },
    /// Decide one Tirion `PreToolUse` or `PermissionRequest` for the tool guard. Exit 2 refuses the
    /// call (stderr is the reason) and exit 0 leaves it to Tirion.
    ToolGuard {
        /// The attempt's copy; writes inside it are allowed.
        #[arg(long)]
        workdir: PathBuf,
        /// The attempt's own temporary folder, which `$TMPDIR` expands to.
        #[arg(long)]
        tmp: PathBuf,
        /// File the guard appends one record to for each call it refuses.
        #[arg(long)]
        out: PathBuf,
        /// File the guard appends `r` or `a` to for each `PreToolUse` call.
        #[arg(long)]
        calls: PathBuf,
        #[arg(long)]
        task: String,
        #[arg(long)]
        attempt: u64,
    },
    /// Run a program under a resident-memory guard; cargo-mutants uses it as a test runner.
    Memguard {
        #[arg(long = "limit-mb")]
        limit_mb: u64,
        /// The program and its arguments, after `--`.
        #[arg(last = true, required = true)]
        program: Vec<OsString>,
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
            test_rss_limit_mb,
            no_default_features,
            features,
        } => serde_json::to_value(mutants::measure(
            &workdir,
            &out,
            timeout_secs,
            jobs,
            test_rss_limit_mb,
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
            let offset = tz_offset_minutes.unwrap_or(0);
            let report = report::generate_report_with_offset(&run, baseline_missed, offset)?;
            let summary_path = out.unwrap_or_else(|| run.join("morning-report.md"));
            let stem = summary_path
                .file_stem()
                .and_then(|name| name.to_str())
                .unwrap_or("morning-report");
            let details_path = summary_path.with_file_name(format!("{stem}-details.md"));
            fs::write(&summary_path, report.summary)
                .with_context(|| format!("writing {}", summary_path.display()))?;
            fs::write(&details_path, report.details)
                .with_context(|| format!("writing {}", details_path.display()))?;
            return Ok(());
        }
        Commands::Redact { paths } => {
            let mut changed = Vec::new();
            for path in &paths {
                let text = fs::read_to_string(path)
                    .with_context(|| format!("reading {}", path.display()))?;
                let redacted = report::redact_text(&text);
                if redacted != text {
                    fs::write(path, redacted)
                        .with_context(|| format!("writing {}", path.display()))?;
                    changed.push(path.display().to_string());
                }
            }
            serde_json::json!({ "redacted": changed })
        }
        Commands::Env { check } => {
            if !check.exists() {
                bail!("check path does not exist");
            }
            let tmp = env::tmp_dir("ns")?;
            serde_json::json!({"tmp_dir": tmp, "free_gib": env::free_disk_gib(&check)?})
        }
        Commands::PermissionHook { out, task, attempt } => {
            if permission::hook(&out, &task, attempt)? {
                // Exit 2 is how a hook denies an action; Tirion denies that call and the
                // attempt carries on.
                std::process::exit(2)
            }
            return Ok(());
        }
        Commands::ToolGuard {
            workdir,
            tmp,
            out,
            calls,
            task,
            attempt,
        } => {
            let config = tool_guard::Config {
                workdir,
                tmp,
                out,
                calls,
                task,
                attempt,
            };
            if tool_guard::run(&config)? {
                // Exit 2 is how a hook refuses an action; Tirion refuses that call and reads the
                // reason on stderr.
                std::process::exit(2)
            }
            return Ok(());
        }
        Commands::Memguard { limit_mb, program } => {
            let code = memguard::guard(limit_mb, &program)?;
            std::process::exit(code)
        }
    };
    println!("{}", serde_json::to_string(&value)?);
    Ok(())
}

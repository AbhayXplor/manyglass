//! Manyglass command line: run scenarios, inspect runs, manage local data.

use std::env;
use std::path::{Path, PathBuf};
use std::process::ExitCode;

use manyglass_core::{
    render_markdown, simulate, Error, Model, OpenAiCompat, Scenario, ScriptedModel, Store,
};

const USAGE: &str = "\
manyglass - a small lens on how crowds react

USAGE:
  manyglass run <scenario.json> [options]
  manyglass list [--data DIR]
  manyglass show <run-id> [--data DIR]
  manyglass export <run-id> --out <file> [--data DIR]
  manyglass delete <run-id> [--data DIR]
  manyglass stats [--data DIR]

RUN OPTIONS:
  --backend scripted|openai   Model backend. scripted is a TEST backend, not a real model.
  --base-url URL              OpenAI-compatible base URL (openai backend)
  --model NAME                Model name (openai backend)
  --api-key-env VAR           Env var that holds the API key (default: OPENAI_API_KEY)
  --seed N                    Seed for repeatable runs (default: 1)
  --rounds N                  Override the scenario round count
  --report FILE               Also write the Markdown report to FILE
  --data DIR                  Data directory (default: ./data or $MANYGLASS_DATA)

EXAMPLES:
  manyglass run examples/harbor-fees.json --backend scripted --seed 1
  manyglass list
  manyglass show <run-id>
  manyglass stats
";

const VALUE_FLAGS: &[&str] = &[
    "--backend",
    "--base-url",
    "--model",
    "--api-key-env",
    "--seed",
    "--rounds",
    "--report",
    "--data",
    "--out",
];

fn main() -> ExitCode {
    match run() {
        Ok(()) => ExitCode::SUCCESS,
        Err(err) => {
            eprintln!("error: {err}");
            ExitCode::FAILURE
        }
    }
}

fn run() -> manyglass_core::Result<()> {
    let args: Vec<String> = env::args().skip(1).collect();
    let Some(command) = args.first() else {
        print!("{USAGE}");
        return Ok(());
    };
    match command.as_str() {
        "run" => cmd_run(&args[1..]),
        "list" => cmd_list(&args[1..]),
        "show" => cmd_show(&args[1..]),
        "export" => cmd_export(&args[1..]),
        "delete" => cmd_delete(&args[1..]),
        "stats" => cmd_stats(&args[1..]),
        "help" | "--help" | "-h" => {
            print!("{USAGE}");
            Ok(())
        }
        other => Err(Error::Invalid(format!(
            "unknown command: {other}. Run `manyglass help`."
        ))),
    }
}

fn flag(args: &[String], name: &str) -> Option<String> {
    args.iter()
        .position(|a| a == name)
        .and_then(|i| args.get(i + 1))
        .cloned()
}

fn positional(args: &[String]) -> Vec<String> {
    let mut out = Vec::new();
    let mut i = 0;
    while i < args.len() {
        let arg = &args[i];
        if VALUE_FLAGS.contains(&arg.as_str()) {
            i += 2;
            continue;
        }
        if arg.starts_with("--") {
            i += 1;
            continue;
        }
        out.push(arg.clone());
        i += 1;
    }
    out
}

fn data_dir(args: &[String]) -> PathBuf {
    flag(args, "--data")
        .map(PathBuf::from)
        .or_else(|| env::var("MANYGLASS_DATA").ok().map(PathBuf::from))
        .unwrap_or_else(|| PathBuf::from("data"))
}

fn human_bytes(bytes: u64) -> String {
    if bytes < 1024 {
        format!("{bytes} B")
    } else if bytes < 1024 * 1024 {
        format!("{:.1} KB", bytes as f64 / 1024.0)
    } else {
        format!("{:.2} MB", bytes as f64 / (1024.0 * 1024.0))
    }
}

fn make_backend(args: &[String]) -> manyglass_core::Result<Box<dyn Model>> {
    let backend = flag(args, "--backend").unwrap_or_default();
    match backend.as_str() {
        "scripted" => Ok(Box::new(ScriptedModel)),
        "openai" => {
            let base_url = flag(args, "--base-url").ok_or_else(|| {
                Error::Invalid("--base-url is required for --backend openai".into())
            })?;
            let model = flag(args, "--model").ok_or_else(|| {
                Error::Invalid("--model is required for --backend openai".into())
            })?;
            let key_env =
                flag(args, "--api-key-env").unwrap_or_else(|| "OPENAI_API_KEY".to_string());
            let key = env::var(&key_env).map_err(|_| {
                Error::Invalid(format!(
                    "environment variable {key_env} is not set. Export it with your API key."
                ))
            })?;
            if key.trim().is_empty() {
                return Err(Error::Invalid(format!(
                    "environment variable {key_env} is empty"
                )));
            }
            Ok(Box::new(OpenAiCompat::new(&base_url, key, &model)))
        }
        "" => Err(Error::Invalid(
            "choose a backend: --backend scripted (test only) or --backend openai --base-url URL --model NAME"
                .into(),
        )),
        other => Err(Error::Invalid(format!("unknown backend: {other}"))),
    }
}

fn parse_u64(args: &[String], name: &str) -> manyglass_core::Result<Option<u64>> {
    match flag(args, name) {
        None => Ok(None),
        Some(text) => text
            .parse::<u64>()
            .map(Some)
            .map_err(|_| Error::Invalid(format!("{name} must be a whole number, got {text}"))),
    }
}

fn cmd_run(args: &[String]) -> manyglass_core::Result<()> {
    let positional = positional(args);
    let scenario_path = positional
        .first()
        .ok_or_else(|| Error::Invalid("usage: manyglass run <scenario.json> [options]".into()))?;
    let scenario = Scenario::from_file(Path::new(scenario_path))?;

    let seed = parse_u64(args, "--seed")?.unwrap_or(1);
    let rounds = parse_u64(args, "--rounds")?.map(|r| r.min(u32::MAX as u64) as u32);

    let backend = make_backend(args)?;
    if backend.name() == "scripted-test" {
        eprintln!(
            "note: using the scripted test backend. It writes fixed text and is not a real model."
        );
    }

    let result = simulate(&scenario, seed, rounds, backend.as_ref())?;

    let mut store = Store::open(&data_dir(args))?;
    let run_id = store.save_run(&scenario, &result)?;
    let report = render_markdown(&manyglass_core::StoredRun {
        id: run_id.clone(),
        created_at: 0,
        scenario: scenario.clone(),
        result: result.clone(),
    });

    println!("Run saved: {run_id}");
    println!(
        "Stored in: {} ({})",
        store.path().display(),
        human_bytes(store.size_bytes()?)
    );
    println!();

    if let Some(out) = flag(args, "--report") {
        let path = PathBuf::from(out);
        if let Some(parent) = path.parent() {
            if !parent.as_os_str().is_empty() {
                std::fs::create_dir_all(parent)?;
            }
        }
        std::fs::write(&path, &report)?;
        println!("Report written: {}", path.display());
        println!();
    }

    print!("{report}");
    Ok(())
}

fn cmd_list(args: &[String]) -> manyglass_core::Result<()> {
    let store = Store::open(&data_dir(args))?;
    let runs = store.list_runs()?;
    if runs.is_empty() {
        println!("No runs yet. Try: manyglass run examples/harbor-fees.json --backend scripted");
        return Ok(());
    }
    println!(
        "{:<16} {:>8} {:>6}  {:<28} TITLE",
        "RUN", "SEED", "VIEW", "OUTCOME"
    );
    for run in runs {
        let outcome = run
            .outcome
            .clone()
            .unwrap_or_else(|| "-".to_string())
            .chars()
            .take(28)
            .collect::<String>();
        let title: String = run.title.chars().take(44).collect();
        println!(
            "{:<16} {:>8} {:>6.0}  {:<28} {}",
            run.id, run.seed, run.final_mean_stance, outcome, title
        );
    }
    Ok(())
}

fn cmd_show(args: &[String]) -> manyglass_core::Result<()> {
    let positional = positional(args);
    let run_id = positional
        .first()
        .ok_or_else(|| Error::Invalid("usage: manyglass show <run-id>".into()))?;
    let store = Store::open(&data_dir(args))?;
    let run = store.load_run(run_id)?;
    print!("{}", render_markdown(&run));
    Ok(())
}

fn cmd_export(args: &[String]) -> manyglass_core::Result<()> {
    let positional = positional(args);
    let run_id = positional
        .first()
        .ok_or_else(|| Error::Invalid("usage: manyglass export <run-id> --out <file>".into()))?;
    let out =
        flag(args, "--out").ok_or_else(|| Error::Invalid("--out <file> is required".into()))?;
    let store = Store::open(&data_dir(args))?;
    store.export_run(run_id, Path::new(&out))?;
    println!("Exported {run_id} to {out}");
    Ok(())
}

fn cmd_delete(args: &[String]) -> manyglass_core::Result<()> {
    let positional = positional(args);
    let run_id = positional
        .first()
        .ok_or_else(|| Error::Invalid("usage: manyglass delete <run-id>".into()))?;
    let mut store = Store::open(&data_dir(args))?;
    if store.delete_run(run_id)? {
        println!("Deleted {run_id}");
        Ok(())
    } else {
        Err(Error::NotFound(run_id.clone()))
    }
}

fn cmd_stats(args: &[String]) -> manyglass_core::Result<()> {
    let store = Store::open(&data_dir(args))?;
    println!("Database:   {}", store.path().display());
    println!("Runs:       {}", store.run_count()?);
    println!("On disk:    {}", human_bytes(store.size_bytes()?));
    Ok(())
}

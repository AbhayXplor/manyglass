//! Manyglass command line: run scenarios, inspect runs, manage local data.

use std::env;
use std::path::{Path, PathBuf};
use std::process::ExitCode;

use manyglass_core::{
    providers, render_markdown, render_multi_markdown, serve, simulate, summarize, AppState,
    CloudModel, Error, Model, OpenAiCompat, Scenario, ScriptedModel, SelfConsistent, Store,
};

const USAGE: &str = "\
manyglass - a small lens on how crowds react

USAGE:
  manyglass run <scenario.json> [options]
  manyglass fork <run-id> --at-round K --event TEXT [--source NAME] [options]
  manyglass chat <run-id> [--agent NAME|INDEX] [--message TEXT] [options]
  manyglass score --events FILE [--runs N] [options]
  manyglass list [--data DIR]
  manyglass show <run-id> [--data DIR]
  manyglass export <run-id> --out <file> [--data DIR]
  manyglass delete <run-id> [--data DIR]
  manyglass stats [--data DIR]
  manyglass providers [--data DIR]
  manyglass connect <provider> --api-key-env VAR [--data DIR]
  manyglass models <provider> [--filter TEXT] [--data DIR]
  manyglass disconnect <provider> [--data DIR]
  manyglass serve [--port 8787] [--data DIR]

RUN OPTIONS:
  --backend scripted|openai|provider|local
                              Model backend. scripted is a TEST backend, not a real model.
                              provider uses a saved BYOK key for --provider.
                              local uses Ollama, LM Studio, or llama.cpp server (no key).
  --provider ID               Provider id (openrouter, openai, anthropic, google, groq, ...)
  --model NAME                Model name (openai, provider, and local backends)
  --base-url URL              OpenAI-compatible base URL (openai and local backends)
  --api-key-env VAR           Env var that holds the API key (default: OPENAI_API_KEY)
  --seed N                    Seed for repeatable runs (default: 1)
  --runs N                    Run N seeds (seed..seed+N-1) and print outcome shares (default: 1)
  --samples N                 Ask the model N times per turn and keep the majority action with
                              the median delta (1 to 10, default 1). Cost scales with N.
  --rounds N                  Override the scenario round count
  --report FILE               Also write the Markdown report to FILE
  --at-round K                Fork: round (1 to run rounds) where the event is injected
  --event TEXT                Fork: event text added to the feed at that round
  --source NAME               Fork: source label for the event (default: Breaking event)
  --agent NAME|INDEX          Chat: agent name or 1-based number (default: 1)
  --message TEXT              Chat: ask one question and exit; without it, chat until exit
  --events FILE               Score: JSON file with dated events and known outcomes
  --mode sim|poll             Score: crowd mode. sim = multi-round feed simulation (default);
                              poll = one independent probability forecast per agent, log-odds pooled
  --forks                     Score: also score counterfactual forks on events that define a fork
                              (sim mode only; see examples/events-track-b.json)
  --big-backend KIND          Score: backend for the single big agent (default: same as crowd)
  --big-provider ID           Score: provider for the big agent
  --big-model NAME            Score: model for the big agent (default: same as crowd)
  --big-base-url URL          Score: OpenAI-compatible base URL for the big agent
  --big-api-key-env VAR       Score: env var that holds the big agent API key
  --price-in USD              Score: price per 1M input tokens (for cost estimates)
  --price-out USD             Score: price per 1M output tokens (for cost estimates)
  --data DIR                  Data directory (default: ./data or $MANYGLASS_DATA)

SERVE OPTIONS:
  --port N                    Local port on 127.0.0.1 (default: 8787)
                              Opens the web UI. Browser workers use WebGPU (WebLLM) for small models;
                              cloud providers use saved BYOK keys.

EXAMPLES:
  manyglass run examples/harbor-fees.json --backend scripted --seed 1
  manyglass providers
  manyglass connect openrouter --api-key-env OPENROUTER_API_KEY
  manyglass models openrouter --filter qwen
  manyglass run examples/harbor-fees.json --backend provider --provider openrouter \\
    --model qwen/qwen3-8b --seed 1
  manyglass run examples/harbor-fees.json --backend local --model qwen2.5:0.5b --rounds 2
  manyglass serve --port 8787
  manyglass run examples/harbor-fees.json --backend provider --provider openrouter \\\n    --model qwen/qwen3-8b --seed 1 --runs 5 --report summary.md
  manyglass list
  manyglass show <run-id>
  manyglass stats
";

const VALUE_FLAGS: &[&str] = &[
    "--backend",
    "--provider",
    "--base-url",
    "--model",
    "--api-key-env",
    "--filter",
    "--seed",
    "--runs",
    "--samples",
    "--rounds",
    "--report",
    "--at-round",
    "--event",
    "--source",
    "--agent",
    "--message",
    "--events",
    "--mode",
    "--big-backend",
    "--big-provider",
    "--big-model",
    "--big-base-url",
    "--big-api-key-env",
    "--price-in",
    "--price-out",
    "--data",
    "--out",
    "--port",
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
        "fork" => cmd_fork(&args[1..]),
        "chat" => cmd_chat(&args[1..]),
        "score" => cmd_score(&args[1..]),
        "list" => cmd_list(&args[1..]),
        "show" => cmd_show(&args[1..]),
        "export" => cmd_export(&args[1..]),
        "delete" => cmd_delete(&args[1..]),
        "stats" => cmd_stats(&args[1..]),
        "providers" => cmd_providers(&args[1..]),
        "connect" => cmd_connect(&args[1..]),
        "models" => cmd_models(&args[1..]),
        "disconnect" => cmd_disconnect(&args[1..]),
        "serve" => cmd_serve(&args[1..]),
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

fn make_backend(args: &[String], data: &Path) -> manyglass_core::Result<Box<dyn Model>> {
    let backend = flag(args, "--backend").unwrap_or_default();
    match backend.as_str() {
        "scripted" => Ok(Box::new(ScriptedModel)),
        "provider" => {
            let provider_id = flag(args, "--provider").ok_or_else(|| {
                Error::Invalid("--provider is required for --backend provider".into())
            })?;
            let preset = providers::preset(&provider_id).ok_or_else(|| {
                Error::Invalid(format!(
                    "unknown provider: {provider_id}. Run `manyglass providers` for the list."
                ))
            })?;
            let model = flag(args, "--model").ok_or_else(|| {
                Error::Invalid("--model is required for --backend provider".into())
            })?;
            let key = providers::load_key(data, preset.id)?.ok_or_else(|| {
                Error::Invalid(format!(
                    "no key stored for {}. Run `manyglass connect {} --api-key-env VAR` first.",
                    preset.id, preset.id
                ))
            })?;
            Ok(Box::new(CloudModel::new(preset, key, &model)))
        }
        "local" => {
            let base_url = flag(args, "--base-url");
            let model = flag(args, "--model");
            Ok(Box::new(manyglass_core::local::resolve_model(
                base_url.as_deref(),
                model.as_deref(),
            )?))
        }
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
            "choose a backend: --backend scripted (test only), --backend openai --base-url URL --model NAME, --backend provider --provider ID --model NAME, or --backend local [--model NAME]"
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

    let data = data_dir(args);
    let samples = parse_u64(args, "--samples")?.unwrap_or(1);
    if samples == 0 || samples > 10 {
        return Err(Error::Invalid("--samples must be from 1 to 10".into()));
    }
    let backend = make_backend(args, &data)?;
    let backend: Box<dyn Model> = if samples > 1 {
        Box::new(SelfConsistent::new(backend, samples as usize))
    } else {
        backend
    };
    if backend.name() == "scripted-test" {
        eprintln!(
            "note: using the scripted test backend. It writes fixed text and is not a real model."
        );
    }

    let run_count = parse_u64(args, "--runs")?.unwrap_or(1);
    if run_count == 0 || run_count > 1000 {
        return Err(Error::Invalid("--runs must be from 1 to 1000".into()));
    }
    if run_count > 1 {
        return cmd_run_many(
            args,
            &scenario,
            seed,
            rounds,
            run_count,
            &data,
            backend.as_ref(),
        );
    }

    let result = simulate(&scenario, seed, rounds, backend.as_ref())?;

    let mut store = Store::open(&data)?;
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

fn write_text_file(path: &Path, text: &str) -> manyglass_core::Result<()> {
    if let Some(parent) = path.parent() {
        if !parent.as_os_str().is_empty() {
            std::fs::create_dir_all(parent)?;
        }
    }
    std::fs::write(path, text)?;
    Ok(())
}

fn cmd_run_many(
    args: &[String],
    scenario: &Scenario,
    seed: u64,
    rounds: Option<u32>,
    run_count: u64,
    data: &Path,
    backend: &dyn Model,
) -> manyglass_core::Result<()> {
    let mut store = Store::open(data)?;
    let mut results = Vec::with_capacity(run_count as usize);
    for offset in 0..run_count {
        let run_seed = seed + offset;
        eprintln!("Running seed {run_seed} ({}/{run_count})...", offset + 1);
        let result = simulate(scenario, run_seed, rounds, backend)?;
        store.save_run(scenario, &result)?;
        results.push(result);
    }
    let summary = summarize(&results)?;
    println!("Saved {run_count} runs to {}", store.path().display());
    println!(
        "Model: {}  Rounds: {}  Seeds: {}..{}\n",
        summary.model,
        summary.rounds,
        seed,
        seed + run_count - 1
    );
    println!("Outcome distribution:");
    for share in &summary.outcomes {
        println!(
            "  {:>5.1}%  ({}/{})  95% range {:.0}-{:.0}%  {}",
            share.share * 100.0,
            share.count,
            summary.runs,
            share.low * 100.0,
            share.high * 100.0,
            share.option
        );
    }
    println!(
        "\nMean view: {:.1} +/- {:.1} (range {:.1} to {:.1})",
        summary.mean_stance_mean,
        summary.mean_stance_sd,
        summary.mean_stance_min,
        summary.mean_stance_max
    );
    let report = render_multi_markdown(&summary);
    if let Some(out) = flag(args, "--report") {
        let path = PathBuf::from(out);
        write_text_file(&path, &report)?;
        println!("\nSummary written: {}", path.display());
    }
    println!("\n{report}");
    Ok(())
}

fn cmd_fork(args: &[String]) -> manyglass_core::Result<()> {
    let positional = positional(args);
    let run_id = positional.first().ok_or_else(|| {
        Error::Invalid(
            "usage: manyglass fork <run-id> --at-round K --event TEXT [--source NAME] [options]"
                .into(),
        )
    })?;
    let at_round = parse_u64(args, "--at-round")?.ok_or_else(|| {
        Error::Invalid("--at-round K is required (round 1 to the run round count)".into())
    })?;
    if at_round == 0 || at_round > u32::MAX as u64 {
        return Err(Error::Invalid("--at-round must be at least 1".into()));
    }
    let event = flag(args, "--event")
        .map(|text| text.trim().to_string())
        .filter(|text| !text.is_empty())
        .ok_or_else(|| Error::Invalid("--event TEXT is required".into()))?;
    let source = flag(args, "--source").unwrap_or_else(|| "Breaking event".to_string());
    let data = data_dir(args);
    let baseline = {
        let store = Store::open(&data)?;
        store.load_run(run_id)?
    };
    let backend = make_backend(args, &data)?;
    if backend.name() == "scripted-test" {
        eprintln!(
            "note: using the scripted test backend. It writes fixed text and is not a real model."
        );
    }
    let intervention = manyglass_core::Intervention {
        round: at_round as u32,
        text: event,
        source,
    };
    let mut noop = |_event: manyglass_core::ProgressEvent| {};
    let forked = manyglass_core::simulate_with_interventions(
        &baseline.scenario,
        baseline.result.seed,
        Some(baseline.result.rounds),
        backend.as_ref(),
        &[intervention],
        &mut noop,
    )?;
    let comparison = manyglass_core::compare_fork(&baseline.result, &forked)?;
    let report = manyglass_core::render_fork_markdown(&comparison);
    let fork_id = {
        let mut store = Store::open(&data)?;
        store.save_run(&baseline.scenario, &forked)?
    };
    println!(
        "Fork saved: {fork_id} (baseline {run_id}, seed {})",
        baseline.result.seed
    );
    println!();
    if let Some(out) = flag(args, "--report") {
        write_text_file(Path::new(&out), &report)?;
        println!("Fork report written: {out}\n");
    }
    print!("{report}");
    Ok(())
}

fn cmd_chat(args: &[String]) -> manyglass_core::Result<()> {
    let positional = positional(args);
    let run_id = positional.first().ok_or_else(|| {
        Error::Invalid(
            "usage: manyglass chat <run-id> [--agent NAME|INDEX] [--message TEXT] [options]".into(),
        )
    })?;
    let data = data_dir(args);
    let run = {
        let store = Store::open(&data)?;
        store.load_run(run_id)?
    };
    let agent_arg = flag(args, "--agent").unwrap_or_else(|| "1".to_string());
    let agent_index = manyglass_core::chat::resolve_agent(&run, &agent_arg)?;
    let name = run.result.agents[agent_index].name.clone();
    let backend = make_backend(args, &data)?;
    if backend.name() == "scripted-test" {
        eprintln!(
            "note: using the scripted test backend. It writes fixed text and is not a real model."
        );
    }
    let mut history: Vec<manyglass_core::ChatMessage> = Vec::new();
    if let Some(message) = flag(args, "--message") {
        let reply = manyglass_core::chat_with_agent(
            &run,
            agent_index,
            &history,
            &message,
            backend.as_ref(),
        )?;
        println!("{name}: {reply}");
        return Ok(());
    }
    eprintln!("Chat with {name} from {run_id}. Type a question, or 'exit' to stop.");
    let stdin = std::io::stdin();
    loop {
        eprint!("You: ");
        let _ = std::io::Write::flush(&mut std::io::stderr());
        let mut line = String::new();
        if stdin.read_line(&mut line)? == 0 {
            break;
        }
        let line = line.trim();
        if line.is_empty() {
            continue;
        }
        if line == "exit" || line == "quit" {
            break;
        }
        match manyglass_core::chat_with_agent(&run, agent_index, &history, line, backend.as_ref()) {
            Ok(reply) => {
                println!("{name}: {reply}\n");
                history.push(manyglass_core::ChatMessage::user(line.to_string()));
                history.push(manyglass_core::ChatMessage::assistant(reply));
            }
            Err(err) => eprintln!("error: {err}"),
        }
    }
    Ok(())
}

fn parse_f32(args: &[String], name: &str) -> manyglass_core::Result<Option<f32>> {
    match flag(args, name) {
        None => Ok(None),
        Some(text) => text
            .parse::<f32>()
            .map(Some)
            .map_err(|_| Error::Invalid(format!("{name} must be a number, got {text}"))),
    }
}

fn cmd_score(args: &[String]) -> manyglass_core::Result<()> {
    let events_path =
        flag(args, "--events").ok_or_else(|| Error::Invalid("--events FILE is required".into()))?;
    let events = manyglass_core::EventSet::from_file(Path::new(&events_path))?;
    let data = data_dir(args);
    let backend = make_backend(args, &data)?;
    if backend.name() == "scripted-test" {
        eprintln!(
            "note: using the scripted test backend. It writes fixed text and is not a real model."
        );
    }
    // Optional separate backend for the single big agent. Any flag not given
    // with --big- falls back to the crowd flag, so --big-model alone works.
    let big_flags = [
        ("--big-backend", "--backend"),
        ("--big-provider", "--provider"),
        ("--big-model", "--model"),
        ("--big-base-url", "--base-url"),
        ("--big-api-key-env", "--api-key-env"),
    ];
    let big_backend: Option<Box<dyn Model>> =
        if big_flags.iter().any(|(big, _)| flag(args, big).is_some()) {
            let mut big_args: Vec<String> = Vec::new();
            for (big, plain) in big_flags {
                if let Some(value) = flag(args, big).or_else(|| flag(args, plain)) {
                    big_args.push(plain.to_string());
                    big_args.push(value);
                }
            }
            let big = make_backend(&big_args, &data)?;
            if big.name() == "scripted-test" {
                eprintln!("note: big-agent backend uses the scripted test model.");
            }
            Some(big)
        } else {
            None
        };
    let big_ref: &dyn Model = big_backend.as_deref().unwrap_or(backend.as_ref());
    let crowd_mode = match flag(args, "--mode").as_deref() {
        None | Some("sim") => manyglass_core::CrowdMode::Simulation,
        Some("poll") => manyglass_core::CrowdMode::Poll,
        Some(other) => {
            return Err(Error::Invalid(format!(
                "--mode must be sim or poll, got {other}"
            )))
        }
    };
    let runs = parse_u64(args, "--runs")?.unwrap_or(3);
    if runs == 0 || runs > 50 {
        return Err(Error::Invalid(
            "--runs must be from 1 to 50 for score".into(),
        ));
    }
    let rounds = parse_u64(args, "--rounds")?.map(|r| r.min(u32::MAX as u64) as u32);
    let price_in = parse_f32(args, "--price-in")?;
    let price_out = parse_f32(args, "--price-out")?;
    let summary = manyglass_core::score_events_with_mode(
        &events,
        backend.as_ref(),
        big_ref,
        runs as u32,
        rounds,
        crowd_mode,
        price_in,
        price_out,
    )?;
    let mut markdown = manyglass_core::render_score_markdown(&summary);
    let forks = args.iter().any(|a| a == "--forks");
    let fork_summary = if forks {
        if crowd_mode == manyglass_core::CrowdMode::Poll {
            return Err(Error::Invalid("--forks works with --mode sim only".into()));
        }
        let summary =
            manyglass_core::score_event_forks(&events, backend.as_ref(), runs as u32, rounds)?;
        markdown.push_str("\n\n");
        markdown.push_str(&manyglass_core::render_fork_score_markdown(&summary));
        Some(summary)
    } else {
        None
    };
    let file = manyglass_core::ScoreFile {
        markdown: markdown.clone(),
        summary,
        forks: fork_summary,
    };
    std::fs::create_dir_all(&data)?;
    let scores_path = data.join("scores.json");
    write_text_file(&scores_path, &file.to_json()?)?;
    let scores_md = data.join("scores.md");
    write_text_file(&scores_md, &markdown)?;
    println!(
        "Scores saved: {} and {}",
        scores_path.display(),
        scores_md.display()
    );
    if let Some(out) = flag(args, "--report") {
        write_text_file(Path::new(&out), &markdown)?;
        println!("Score report written: {out}");
    }
    println!();
    print!("{markdown}");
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

fn cmd_providers(args: &[String]) -> manyglass_core::Result<()> {
    let data = data_dir(args);
    let keys = providers::load_all_keys(&data)?;
    println!(
        "{:<12} {:<18} {:<10} {:<22} NAME",
        "ID", "STYLE", "KEY", "ENV VAR"
    );
    for preset in providers::PRESETS {
        let key_state = match keys.get(preset.id) {
            Some(key) => providers::mask_key(key),
            None => "-".to_string(),
        };
        println!(
            "{:<12} {:<18} {:<10} {:<22} {}",
            preset.id,
            preset.style.as_str(),
            key_state,
            preset.env_var,
            preset.name
        );
    }
    println!();
    println!("Connect a provider: manyglass connect <provider> --api-key-env VAR");
    Ok(())
}

fn cmd_connect(args: &[String]) -> manyglass_core::Result<()> {
    let positional = positional(args);
    let provider_id = positional.first().ok_or_else(|| {
        Error::Invalid("usage: manyglass connect <provider> --api-key-env VAR".into())
    })?;
    let preset = providers::preset(provider_id).ok_or_else(|| {
        Error::Invalid(format!(
            "unknown provider: {provider_id}. Run `manyglass providers` for the list."
        ))
    })?;
    let key_env = flag(args, "--api-key-env").unwrap_or_else(|| preset.env_var.to_string());
    let key = env::var(&key_env).map_err(|_| {
        Error::Invalid(format!(
            "environment variable {key_env} is not set. Export it with your API key first."
        ))
    })?;
    let key = key.trim();
    if key.is_empty() {
        return Err(Error::Invalid(format!(
            "environment variable {key_env} is empty"
        )));
    }

    println!("Fetching models from {}...", preset.name);
    let models = providers::list_models(preset, key)?;
    println!("{} models found.", models.len());
    providers::save_key(&data_dir(args), preset.id, key)?;
    println!(
        "Connected {}. Key saved locally as {}.",
        preset.id,
        providers::mask_key(key)
    );
    println!("Note: some providers list models without checking the key. The first run is the real key check.");
    if let Some(first) = models.first() {
        println!("Example model: {first}");
    }
    println!("Pick one with: manyglass models {}", preset.id);
    Ok(())
}

fn cmd_models(args: &[String]) -> manyglass_core::Result<()> {
    let data = data_dir(args);
    let positional = positional(args);
    let provider_id = positional.first().ok_or_else(|| {
        Error::Invalid("usage: manyglass models <provider> [--filter TEXT]".into())
    })?;
    let preset = providers::preset(provider_id).ok_or_else(|| {
        Error::Invalid(format!(
            "unknown provider: {provider_id}. Run `manyglass providers` for the list."
        ))
    })?;
    let key = providers::load_key(&data, preset.id)?.ok_or_else(|| {
        Error::Invalid(format!(
            "no key stored for {}. Run `manyglass connect {} --api-key-env VAR` first.",
            preset.id, preset.id
        ))
    })?;
    let filter = flag(args, "--filter").map(|f| f.to_lowercase());
    let models = providers::list_models(preset, &key)?;
    let shown: Vec<&String> = models
        .iter()
        .filter(|m| match &filter {
            Some(f) => m.to_lowercase().contains(f),
            None => true,
        })
        .collect();
    if shown.is_empty() {
        println!("No models matched.");
        return Ok(());
    }
    for model in &shown {
        println!("{model}");
    }
    eprintln!("{} of {} models", shown.len(), models.len());
    Ok(())
}

fn cmd_disconnect(args: &[String]) -> manyglass_core::Result<()> {
    let positional = positional(args);
    let provider_id = positional
        .first()
        .ok_or_else(|| Error::Invalid("usage: manyglass disconnect <provider>".into()))?;
    let preset = providers::preset(provider_id).ok_or_else(|| {
        Error::Invalid(format!(
            "unknown provider: {provider_id}. Run `manyglass providers` for the list."
        ))
    })?;
    if providers::remove_key(&data_dir(args), preset.id)? {
        println!("Removed stored key for {}.", preset.id);
    } else {
        println!("No stored key for {}.", preset.id);
    }
    Ok(())
}

fn cmd_serve(args: &[String]) -> manyglass_core::Result<()> {
    let port = match flag(args, "--port") {
        Some(text) => text.parse::<u16>().map_err(|_| {
            Error::Invalid(format!(
                "--port must be a number from 1 to 65535, got {text}"
            ))
        })?,
        None => 8787,
    };
    let data = data_dir(args);
    let state = AppState::new(
        &data,
        manyglass_core::assets::EXAMPLE_SCENARIO,
        manyglass_core::assets::web_assets(),
    )?;
    eprintln!("Data directory: {}", data.display());
    serve(&format!("127.0.0.1:{port}"), state)
}

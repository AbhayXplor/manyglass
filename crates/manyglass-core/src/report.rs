//! Readout: turn a run into a readable report.

use crate::summary::MultiRunSummary;
use crate::types::StoredRun;

/// Render a stored run as Markdown.
pub fn render_markdown(run: &StoredRun) -> String {
    let result = &run.result;
    let mut out = String::new();

    out.push_str(&format!("# {}\n\n", result.title));
    out.push_str(&format!("**Question:** {}\n\n", result.question));
    out.push_str(&format!(
        "- Run: `{}`\n- Seed: `{}`\n- Rounds: {}\n- Model: `{}`\n- Agents: {}\n\n",
        run.id,
        result.seed,
        result.rounds,
        result.model,
        result.agents.len()
    ));

    if !result.interventions.is_empty() {
        out.push_str("## Counterfactual fork\n\n");
        for item in &result.interventions {
            out.push_str(&format!(
                "- Injected at round {} from **{}**: \"{}\"\n",
                item.round, item.source, item.text
            ));
        }
        out.push_str("\nThis run replays the scenario with the same seed and an injected event. Rounds before the injection match the baseline replay.\n\n");
    }

    out.push_str("## Likely outcome\n\n");
    if let (Some(index), Some(outcome)) = (result.outcome_index, result.outcome.as_ref()) {
        out.push_str(&format!(
            "**{}** (option {} of {}, final mean view {:.0}/100)\n\n",
            outcome,
            index + 1,
            result.options.len(),
            result.final_mean_stance
        ));
    } else {
        out.push_str("No outcome option matched.\n\n");
    }
    out.push_str("Options, ordered from lowest to highest support:\n\n");
    for (i, option) in result.options.iter().enumerate() {
        let marker = if result.outcome_index == Some(i) {
            "  <- this run"
        } else {
            ""
        };
        out.push_str(&format!("{}. {}{}\n", i + 1, option, marker));
    }

    out.push_str(
        "\n## Timeline\n\n| Round | Mean view | Posts | Actions |\n|---:|---:|---:|---:|\n",
    );
    for snap in &result.timeline {
        out.push_str(&format!(
            "| {} | {:.1} | {} | {} |\n",
            snap.round, snap.mean_stance, snap.posts, snap.actions
        ));
    }

    out.push_str("\n## Groups at the end\n\n| Group | Agents | Mean view |\n|---|---:|---:|\n");
    for group in &result.groups {
        out.push_str(&format!(
            "| {} | {} | {:.1} |\n",
            group.group, group.count, group.mean_stance
        ));
    }

    if !result.swing_groups.is_empty() {
        let names: Vec<String> = result
            .swing_groups
            .iter()
            .take(3)
            .map(|g| format!("{} ({:.0})", g.group, g.mean_stance))
            .collect();
        out.push_str(&format!(
            "\nGroups that moved the most: {}.\n",
            names.join(", ")
        ));
    }

    out.push_str("\n## Voices from the feed\n\n");
    let top = result.top_posts(5);
    if top.is_empty() {
        out.push_str("No posts were written in this run.\n");
    } else {
        for post in top {
            let author = result
                .agents
                .get(post.agent)
                .map(|a| a.name.as_str())
                .unwrap_or("unknown");
            out.push_str(&format!(
                "- **{}** ({} likes, {}): \"{}\"\n",
                author,
                post.likes,
                post.kind.as_str(),
                post.text
            ));
        }
    }

    out.push_str("\n## Caveats\n\n");
    out.push_str(
        "- This is the output of a simulated crowd. It is not a forecast of real people.\n",
    );
    out.push_str("- One run is one sample. Run several seeds before you trust a pattern.\n");
    out.push_str("- The outcome bucket is a simple mapping of the mean view to the option list.\n");
    out
}

/// Render a multi-seed summary as Markdown.
pub fn render_multi_markdown(summary: &MultiRunSummary) -> String {
    let mut out = String::new();
    out.push_str(&format!("# {} — {} runs\n\n", summary.title, summary.runs));
    out.push_str(&format!("**Question:** {}\n\n", summary.question));
    out.push_str(&format!(
        "- Model: `{}`\n- Runs: {}\n- Rounds per run: {}\n- Seeds: {}\n\n",
        summary.model,
        summary.runs,
        summary.rounds,
        summary
            .per_run
            .iter()
            .map(|r| r.seed.to_string())
            .collect::<Vec<_>>()
            .join(", ")
    ));

    out.push_str(
        "## Outcome distribution\n\n| Option | Runs | Share | 95% range |\n|---|---:|---:|---|\n",
    );
    for share in &summary.outcomes {
        out.push_str(&format!(
            "| {} | {} | {:.0}% | {:.0}% to {:.0}% |\n",
            share.option,
            share.count,
            share.share * 100.0,
            share.low * 100.0,
            share.high * 100.0
        ));
    }

    out.push_str(&format!(
        "\n## Mean view\n\nMean **{:.1}**/100, standard deviation {:.1}, range {:.1} to {:.1}.\n\n",
        summary.mean_stance_mean,
        summary.mean_stance_sd,
        summary.mean_stance_min,
        summary.mean_stance_max
    ));

    out.push_str("## Per seed\n\n| Seed | Mean view | Outcome |\n|---:|---:|---|\n");
    for run in &summary.per_run {
        out.push_str(&format!(
            "| {} | {:.1} | {} |\n",
            run.seed,
            run.mean_stance,
            run.outcome.as_deref().unwrap_or("(no match)")
        ));
    }

    out.push_str("\n## Voices from the runs\n\n");
    if summary.quotes.is_empty() {
        out.push_str("No posts were written in these runs.\n");
    } else {
        for quote in &summary.quotes {
            out.push_str(&format!(
                "- **{}** (seed {}, {} likes): \"{}\"\n",
                quote.agent, quote.seed, quote.likes, quote.text
            ));
        }
    }

    let margin = 1.96 * 0.5 / (summary.runs as f32).sqrt() * 100.0;
    out.push_str("\n## Confidence note\n\n");
    out.push_str(&format!(
        "- Each share comes from {} simulated runs; the 95% range column is a Wilson interval for that share.\n",
        summary.runs
    ));
    out.push_str(&format!(
        "- With {} runs, shares move in steps of {:.0} points, and a share near 50% has a rough 95% margin of about +/-{:.0} points.\n",
        summary.runs,
        100.0 / summary.runs as f32,
        margin
    ));
    out.push_str(&format!(
        "- Mean final view is {:.1}/100 with standard deviation {:.1} (range {:.1} to {:.1}).\n",
        summary.mean_stance_mean,
        summary.mean_stance_sd,
        summary.mean_stance_min,
        summary.mean_stance_max
    ));
    out.push_str("- These intervals measure simulation spread only. They are not real-world probabilities.\n");
    out.push_str("- Model sampling changes per seed. Run more seeds before trusting a share, and compare with a base rate and a single big model before treating a share as a forecast.\n");
    out
}

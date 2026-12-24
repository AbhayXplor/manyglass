// Manyglass web UI: run scenarios, drive the browser WebGPU worker, manage BYOK keys.

const WEBLLM_URL = "https://cdn.jsdelivr.net/npm/@mlc-ai/web-llm@0.2.89/+esm";

const $ = (id) => document.getElementById(id);

const state = {
  engine: null,
  workerOn: false,
  workerModel: null,
  providers: [],
  models: {},
  localRuntimes: [],
  activeRun: null,
};

function escapeHtml(text) {
  return String(text).replace(/[&<>"']/g, (ch) => (
    { "&": "&amp;", "<": "&lt;", ">": "&gt;", '"': "&quot;", "'": "&#39;" }[ch]
  ));
}

function sleep(ms) {
  return new Promise((resolve) => setTimeout(resolve, ms));
}

async function api(path, options = {}) {
  const method = options.method || "GET";
  const init = { method, headers: {} };
  if (options.body !== undefined) {
    init.headers["Content-Type"] = "application/json";
    init.body = JSON.stringify(options.body);
  }
  if (method !== "GET") init.headers["X-Manyglass"] = "1";
  const res = await fetch(path, init);
  const text = await res.text();
  let data = null;
  if (text) {
    try { data = JSON.parse(text); } catch { data = { raw: text }; }
  }
  if (!res.ok && res.status !== 204) {
    throw new Error((data && data.error) || `request failed with ${res.status}`);
  }
  return { status: res.status, data };
}

// ---------------------------------------------------------------- tabs

for (const button of document.querySelectorAll(".tab")) {
  button.addEventListener("click", () => {
    for (const other of document.querySelectorAll(".tab")) other.classList.toggle("active", other === button);
    for (const panel of document.querySelectorAll(".tab-panel")) {
      panel.classList.toggle("active", panel.id === `tab-${button.dataset.tab}`);
    }
    if (button.dataset.tab === "runs") loadRuns().catch(() => {});
    if (button.dataset.tab === "scores") loadScores().catch(() => {});
  });
}

// ---------------------------------------------------------------- markdown report

function inline(text) {
  return text
    .replace(/\*\*(.+?)\*\*/g, "<strong>$1</strong>")
    .replace(/`([^`]+)`/g, "<code>$1</code>");
}

function renderReport(markdown) {
  const lines = markdown.split(/\r?\n/);
  const out = [];
  let paragraph = [];
  let list = [];
  let table = null;

  const flush = () => {
    if (paragraph.length) {
      out.push(`<p>${inline(paragraph.map(escapeHtml).join(" "))}</p>`);
      paragraph = [];
    }
    if (list.length) {
      out.push(`<ul>${list.map((li) => `<li>${inline(escapeHtml(li))}</li>`).join("")}</ul>`);
      list = [];
    }
    if (table) {
      const rows = table.map((row, index) => {
        const tag = index === 0 ? "th" : "td";
        const cells = row.map((cell) => `<${tag}>${inline(escapeHtml(cell))}</${tag}>`).join("");
        return `<tr>${cells}</tr>`;
      });
      out.push(`<table>${rows.join("")}</table>`);
      table = null;
    }
  };

  for (const raw of lines) {
    const line = raw.trimEnd();
    if (/^\s*\|.*\|\s*$/.test(line)) {
      const cells = line.trim().replace(/^\|/, "").replace(/\|$/, "").split("|").map((c) => c.trim());
      if (cells.every((c) => /^:?-{2,}:?$/.test(c))) continue;
      if (!table) { flush(); table = []; }
      table.push(cells);
      continue;
    }
    if (line.trim() === "") { flush(); continue; }
    const heading = line.match(/^(#{1,6})\s+(.*)$/);
    if (heading) {
      flush();
      const level = Math.min(heading[1].length, 3);
      out.push(`<h${level}>${inline(escapeHtml(heading[2]))}</h${level}>`);
      continue;
    }
    const bullet = line.match(/^\s*[-*]\s+(.*)$/);
    if (bullet) {
      if (paragraph.length || table) flush();
      list.push(bullet[1]);
      continue;
    }
    if (list.length) flush();
    paragraph.push(line.trim());
  }
  flush();
  return out.join("\n");
}

// Outcome share table for a multi-seed run.
function renderShares(summary) {
  const outcomes = summary.outcomes || [];
  if (!outcomes.length) return "";
  const rows = outcomes.map((o) => (
    `<tr><td>${escapeHtml(o.option)}</td><td class="num">${o.count}/${summary.runs}</td>` +
    `<td class="num">${(Number(o.share) * 100).toFixed(0)}%</td>` +
    `<td class="num">${(Number(o.low) * 100).toFixed(0)}% to ${(Number(o.high) * 100).toFixed(0)}%</td></tr>`
  )).join("");
  const runWord = Number(summary.runs) === 1 ? "run" : "runs";
  return `<div class="report"><h2>Outcome shares (${summary.runs} ${runWord})</h2>` +
    `<table><thead><tr><th>Outcome</th><th>Runs</th><th>Share</th><th>95% range</th></tr></thead>` +
    `<tbody>${rows}</tbody></table>` +
    `<p class="muted">Mean view ${Number(summary.mean_stance_mean).toFixed(1)} +/- ${Number(summary.mean_stance_sd).toFixed(1)} ` +
    `(range ${Number(summary.mean_stance_min).toFixed(1)} to ${Number(summary.mean_stance_max).toFixed(1)}).</p></div>`;
}

// Feed posts and agent cards shown under the report for a finished run.
function renderDetails(result) {
  if (!result) return "";
  const agents = result.agents || [];
  const posts = [...(result.posts || [])].sort((a, b) => b.id - a.id);
  const shown = posts.slice(0, 40);
  const feed = shown.length
    ? shown.map((post) => {
        const author = agents[post.agent] ? agents[post.agent].name : `agent ${post.agent}`;
        const kind = post.kind === "post" ? "" : ` (${escapeHtml(post.kind)}${post.parent ? ` #${post.parent}` : ""})`;
        return `<div class="feed-item"><div class="feed-meta"><strong>${escapeHtml(author)}</strong>${kind} - round ${post.round} - ${post.likes} likes - #${post.id}</div><div>${escapeHtml(post.text)}</div></div>`;
      }).join("")
    : `<p class="muted">No posts in this run.</p>`;
  const more = posts.length > shown.length
    ? `<p class="muted">Showing the newest ${shown.length} of ${posts.length} feed items.</p>`
    : "";
  const cards = agents.length
    ? `<div class="agent-grid">${agents.map((agent) => {
        const change = Number(agent.stance_end) - Number(agent.stance_start);
        const tone = change > 0.5 ? "up" : change < -0.5 ? "down" : "flat";
        const sign = change >= 0 ? "+" : "";
        return `<div class="agent-card"><div><strong>${escapeHtml(agent.name)}</strong> <span class="muted">${escapeHtml(agent.group || "general")}</span></div><div class="stance">${Number(agent.stance_start).toFixed(0)} to ${Number(agent.stance_end).toFixed(0)} <span class="${tone}">(${sign}${change.toFixed(1)})</span></div><div class="muted">influence ${Number(agent.influence || 0).toFixed(0)}</div></div>`;
      }).join("")}</div>`
    : "";
  return `<h2>Feed (${posts.length})</h2>${feed}${more}<h2>Agents (${agents.length})</h2>${cards}`;
}

// Chat with one agent, grounded in the saved run.
function renderChat(runId, result) {
  const agents = (result && result.agents) || [];
  if (!agents.length || !runId) return "";
  const options = agents.map((agent, index) => (
    `<option value="${index}">${escapeHtml(agent.name)} (${escapeHtml(agent.group || "general")})</option>`
  )).join("");
  return `<div class="chat-box" data-run="${escapeHtml(runId)}">` +
    `<h2>Ask an agent</h2>` +
    `<p class="muted">Read-only chat grounded in this run. The agent only knows its persona, view, and actions from this simulation. It uses the backend selected in the Run tab.</p>` +
    `<div class="row"><label>Agent <select class="chat-agent">${options}</select></label>` +
    `<button class="small chat-clear">New chat</button></div>` +
    `<div class="chat-log"></div>` +
    `<div class="row"><input class="chat-input" type="text" placeholder="Ask this agent a question" size="50">` +
    `<button class="primary small chat-send">Ask</button></div>` +
    `<p class="muted chat-status"></p></div>`;
}

function wireChat(root) {
  const box = root.querySelector(".chat-box");
  if (!box) return;
  const runId = box.dataset.run;
  const log = box.querySelector(".chat-log");
  const input = box.querySelector(".chat-input");
  const send = box.querySelector(".chat-send");
  const select = box.querySelector(".chat-agent");
  const status = box.querySelector(".chat-status");
  let history = [];

  const line = (role, text, name) => (
    `<div class="chat-line ${role === "user" ? "chat-user" : "chat-agent"}">` +
    `<strong>${escapeHtml(role === "user" ? "You" : name)}</strong> ${escapeHtml(text)}</div>`
  );

  box.querySelector(".chat-clear").addEventListener("click", () => {
    history = [];
    log.innerHTML = "";
    status.textContent = "";
    status.className = "muted chat-status";
  });

  async function ask() {
    const message = input.value.trim();
    if (!message) {
      status.textContent = "Type a question first.";
      status.className = "error chat-status";
      return;
    }
    const backend = $("backend").value;
    // The chat API takes a 1-based agent number; option values are 0-based.
    const body = { agent: String(Number(select.value) + 1), message, history, backend };
    if (backend === "provider") {
      body.provider = $("run-provider").value;
      body.model = $("run-model").value.trim();
    }
    if (backend === "local") {
      body.base_url = $("local-runtime").value;
      body.model = $("local-model").value.trim();
    }
    const agentName = select.options[select.selectedIndex] ? select.options[select.selectedIndex].textContent : "Agent";
    send.disabled = true;
    status.textContent = "Asking...";
    status.className = "muted chat-status";
    input.value = "";
    log.insertAdjacentHTML("beforeend", line("user", message, agentName));
    log.scrollTop = log.scrollHeight;
    try {
      const { data } = await api(`/api/runs/${encodeURIComponent(runId)}/chat`, { method: "POST", body });
      history.push({ role: "user", content: message });
      history.push({ role: "assistant", content: data.reply });
      log.insertAdjacentHTML("beforeend", line("assistant", data.reply, data.agent || agentName));
      log.scrollTop = log.scrollHeight;
      status.textContent = "";
    } catch (err) {
      status.textContent = err.message;
      status.className = "error chat-status";
    } finally {
      send.disabled = false;
      input.focus();
    }
  }

  send.addEventListener("click", () => { ask(); });
  input.addEventListener("keydown", (event) => {
    if (event.key === "Enter") ask();
  });
}

// ---------------------------------------------------------------- browser worker

async function initGpuStatus() {
  const status = $("gpu-status");
  const toggle = $("worker-toggle");
  if (!navigator.gpu) {
    status.textContent = "WebGPU is not available in this browser. Use a recent Chrome or Edge with hardware acceleration on, or use a cloud provider.";
    status.className = "warn";
    return;
  }
  try {
    const adapter = await navigator.gpu.requestAdapter();
    if (!adapter) {
      status.textContent = "WebGPU is present, but no GPU adapter was found. Use a cloud provider or try another browser.";
      status.className = "warn";
      return;
    }
    const info = adapter.info || {};
    const name = [info.vendor, info.architecture, info.description].filter(Boolean).join(" ") || "GPU adapter found";
    status.textContent = `WebGPU is ready (${name}). Load a small model to become a browser worker.`;
    status.className = "ok";
    toggle.disabled = false;
  } catch (err) {
    status.textContent = `WebGPU check failed: ${err.message || err}`;
    status.className = "warn";
  }
}

function setWorkerUi(running, text) {
  $("worker-toggle").textContent = running ? "Stop browser worker" : "Start browser worker";
  $("worker-toggle").classList.toggle("danger", running);
  if (text !== undefined) $("worker-status").textContent = text;
}

async function startWorker() {
  const modelId = $("model-select").value;
  const toggle = $("worker-toggle");
  toggle.disabled = true;
  $("worker-progress").classList.remove("hidden");
  $("worker-bar").style.width = "2%";
  setWorkerUi(false, "Loading web-llm library...");
  try {
    const webllm = await import(WEBLLM_URL);
    setWorkerUi(false, `Loading ${modelId}. The first load downloads the model and can take a few minutes...`);
    state.engine = await webllm.CreateMLCEngine(modelId, {
      initProgressCallback: (report) => {
        const percent = Math.max(1, Math.round((report.progress || 0) * 100));
        $("worker-bar").style.width = `${percent}%`;
        $("worker-status").textContent = `${percent}% - ${report.text || "loading"}`;
      },
    });
    state.workerModel = modelId;
    state.workerOn = true;
    state.grammarOn = true;
    $("worker-bar").style.width = "100%";
    setWorkerUi(true, `Worker ready on ${modelId}. Waiting for prompts from the server...`);
    runWorkerLoop();
  } catch (err) {
    state.workerOn = false;
    state.engine = null;
    $("worker-progress").classList.add("hidden");
    setWorkerUi(false, `Could not start the browser worker: ${err.message || err}`);
    $("worker-status").className = "error";
  } finally {
    toggle.disabled = false;
  }
}

async function stopWorker() {
  state.workerOn = false;
  const engine = state.engine;
  state.engine = null;
  $("worker-progress").classList.add("hidden");
  setWorkerUi(false, "Worker stopped. The model stays cached in the browser for next time.");
  $("worker-status").className = "muted";
  if (engine && engine.unload) {
    try { await engine.unload(); } catch { /* ignore */ }
  }
}

async function runWorkerLoop() {
  let done = 0;
  while (state.workerOn) {
    let res;
    try {
      res = await api("/api/worker/next?wait=20");
    } catch {
      await sleep(1500);
      continue;
    }
    if (!state.workerOn) break;
    if (res.status !== 200 || !res.data) continue;
    const job = res.data;
    let payload;
    try {
      const engine = state.engine;
      if (!engine) throw new Error("the model is not loaded");
      const extra = /Qwen3/.test(state.workerModel || "") ? { extra_body: { enable_thinking: false } } : {};
      const request = {
        messages: [
          { role: "system", content: job.system },
          { role: "user", content: job.prompt },
        ],
        temperature: job.temperature,
        max_tokens: job.max_tokens,
        stream: false,
        ...extra,
      };
      let reply;
      if (job.json_schema && state.grammarOn) {
        // Grammar-constrained decoding: WebLLM masks tokens that do not fit the
        // action schema, so weak models cannot break the JSON shape.
        try {
          reply = await engine.chat.completions.create({
            ...request,
            response_format: { type: "json_object", schema: job.json_schema },
          });
        } catch {
          // Some builds or models cannot compile the grammar. Fall back to the
          // plain prompt so the run still finishes.
          state.grammarOn = false;
          reply = await engine.chat.completions.create(request);
        }
      } else {
        reply = await engine.chat.completions.create(request);
      }
      let text = reply && reply.choices && reply.choices[0] && reply.choices[0].message
        ? reply.choices[0].message.content || ""
        : "";
      text = String(text).replace(/<think>[\s\S]*?<\/think>/g, "").trim();
      payload = { id: job.id, text };
    } catch (err) {
      payload = { id: job.id, error: String(err.message || err) };
    }
    try {
      await api("/api/worker/result", { method: "POST", body: payload });
      done += 1;
      if (state.workerOn) {
        $("worker-status").textContent = `Worker ready on ${state.workerModel}. JSON schema: ${state.grammarOn ? "on" : "off"}. Answered ${done} prompts so far.`;
      }
    } catch {
      // The server may have stopped; the job times out on its side.
    }
  }
}

$("worker-toggle").addEventListener("click", () => {
  if (state.workerOn) {
    stopWorker().catch(() => {});
  } else {
    $("worker-status").className = "muted";
    startWorker();
  }
});

// ---------------------------------------------------------------- run form

async function loadExample() {
  const { data } = await api("/api/example");
  $("scenario-json").value = JSON.stringify(data, null, 2);
}

$("load-example").addEventListener("click", () => {
  loadExample().catch((err) => { $("run-hint").textContent = err.message; });
});

$("backend").addEventListener("change", () => {
  const backend = $("backend").value;
  $("provider-row").classList.toggle("hidden", backend !== "provider");
  $("local-row").classList.toggle("hidden", backend !== "local");
  if (backend === "local") loadLocal().catch(() => {});
  updateRunHint();
});

$("run-provider").addEventListener("change", fillRunModels);
$("local-runtime").addEventListener("change", fillLocalModels);
$("local-refresh").addEventListener("click", () => {
  loadLocal().catch(() => {});
});

function updateRunHint() {
  const backend = $("backend").value;
  const hint = $("run-hint");
  if (backend === "browser" && !state.workerOn) {
    hint.textContent = "Start the browser worker above first, or the run waits for a worker.";
    hint.className = "warn";
  } else if (backend === "provider" && !state.providers.some((p) => p.connected && p.id === $("run-provider").value)) {
    hint.textContent = "Connect a provider in the Providers tab first.";
    hint.className = "warn";
  } else if (backend === "local") {
    const runtime = state.localRuntimes.find((r) => r.base_url === $("local-runtime").value);
    if (!runtime) {
      hint.textContent = "No local model runtime found. Start Ollama, LM Studio, or llama.cpp server, then press Refresh.";
      hint.className = "warn";
    } else if (!runtime.models.length) {
      hint.textContent = `${runtime.name} answered but has no models. Pull or load one first, then press Refresh.`;
      hint.className = "warn";
    } else {
      hint.textContent = "";
      hint.className = "muted";
    }
  } else {
    hint.textContent = "";
    hint.className = "muted";
  }
}

async function loadLocal() {
  try {
    const { data } = await api("/api/local");
    state.localRuntimes = data.runtimes || [];
  } catch {
    state.localRuntimes = [];
  }
  renderLocalRuntimes();
}

function renderLocalRuntimes() {
  const select = $("local-runtime");
  const previous = select.value;
  select.innerHTML = "";
  if (!state.localRuntimes.length) {
    const option = document.createElement("option");
    option.value = "";
    option.textContent = "No local runtime found";
    select.appendChild(option);
  }
  for (const runtime of state.localRuntimes) {
    const option = document.createElement("option");
    option.value = runtime.base_url;
    const count = runtime.models.length;
    option.textContent = `${runtime.name} (${count} ${count === 1 ? "model" : "models"})`;
    select.appendChild(option);
  }
  if (previous && state.localRuntimes.some((r) => r.base_url === previous)) select.value = previous;
  fillLocalModels();
}

function fillLocalModels() {
  const runtime = state.localRuntimes.find((r) => r.base_url === $("local-runtime").value);
  const list = $("local-model-list");
  list.innerHTML = "";
  const models = runtime ? runtime.models : [];
  for (const model of models) {
    const option = document.createElement("option");
    option.value = model;
    list.appendChild(option);
  }
  if (!$("local-model").value.trim() && models.length) $("local-model").value = models[0];
  updateRunHint();
}

function fillRunModels() {
  const providerId = $("run-provider").value;
  const list = $("run-model-list");
  list.innerHTML = "";
  const models = state.models[providerId] || [];
  for (const model of models) {
    const option = document.createElement("option");
    option.value = model;
    list.appendChild(option);
  }
  if (!$("run-model").value && models.length) $("run-model").value = models[0];
  updateRunHint();
}

$("start-run").addEventListener("click", () => {
  startRun().catch((err) => {
    $("run-hint").textContent = err.message;
    $("run-hint").className = "error";
  });
});

async function startRun() {
  const hint = $("run-hint");
  let scenario;
  try {
    scenario = JSON.parse($("scenario-json").value);
  } catch (err) {
    hint.textContent = `Scenario JSON is not valid: ${err.message}`;
    hint.className = "error";
    return;
  }
  const backend = $("backend").value;
  const body = { scenario, backend, seed: Number($("seed").value || 0) };
  const rounds = $("rounds").value.trim();
  if (rounds) body.rounds = Number(rounds);
  const runs = Number($("runs").value || 1);
  if (!Number.isInteger(runs) || runs < 1 || runs > 20) {
    hint.textContent = "Runs must be a whole number from 1 to 20.";
    hint.className = "error";
    return;
  }
  if (runs > 1) body.runs = runs;
  if (backend === "provider") {
    body.provider = $("run-provider").value;
    body.model = $("run-model").value.trim();
    if (!body.model) {
      hint.textContent = "Pick or type a model for the provider backend.";
      hint.className = "error";
      return;
    }
  }
  if (backend === "local") {
    body.base_url = $("local-runtime").value;
    body.model = $("local-model").value.trim();
    if (!body.base_url || !body.model) {
      hint.textContent = "Pick a local runtime and model, or press Refresh if the list is empty.";
      hint.className = "error";
      return;
    }
  }
  hint.textContent = "Starting run...";
  hint.className = "muted";
  const { data } = await api("/api/runs", { method: "POST", body });
  hint.textContent = "";
  await watchRun(data.id);
}

async function watchRun(id) {
  state.activeRun = id;
  $("live-card").classList.remove("hidden");
  $("report-card").classList.add("hidden");
  $("live-title").textContent = "3. Live run";
  $("live-bar").style.width = "0%";
  $("live-stats").textContent = "Waiting for the first round...";
  $("live-log").textContent = "";
  $("live-shares").innerHTML = "";
  $("live-chat").innerHTML = "";
  $("live-card").scrollIntoView({ behavior: "smooth", block: "start" });

  const lines = [];
  let lastRound = -1;
  let failures = 0;

  while (true) {
    let res;
    try {
      res = await api(`/api/runs/${encodeURIComponent(id)}`);
      failures = 0;
    } catch (err) {
      failures += 1;
      if (failures >= 8) {
        $("live-title").textContent = "3. Live run (connection lost)";
        $("live-stats").textContent = err.message;
        return;
      }
      await sleep(1000);
      continue;
    }
    const data = res.data || {};
    if (data.status === "running") {
      const p = data.progress || {};
      const percent = p.total_rounds ? Math.min(100, Math.round((p.round / p.total_rounds) * 100)) : 0;
      $("live-title").textContent = `3. Live run: ${p.title || ""}`;
      $("live-bar").style.width = `${percent}%`;
      $("live-stats").textContent = [
        ...(Number(p.run_count || 1) > 1 ? [`Seed ${p.run_index || 1}/${p.run_count}`] : []),
        `Round ${p.round}/${p.total_rounds}`,
        `${p.actions} actions`,
        `${p.posts} posts`,
        `mean view ${Number(p.mean_stance || 0).toFixed(1)}`,
      ].join(" - ");
      if (p.round !== lastRound) {
        lastRound = p.round;
        if (p.round > 0) lines.push(`Round ${p.round}: mean view ${Number(p.mean_stance).toFixed(1)}, ${p.actions} actions, ${p.posts} posts`);
        $("live-log").textContent = lines.slice(-12).join("\n") || "Model is generating...";
        $("live-log").scrollTop = $("live-log").scrollHeight;
      }
      await sleep(700);
      continue;
    }
    if (data.status === "error") {
      $("live-title").textContent = "3. Live run failed";
      $("live-stats").textContent = data.error || "Unknown error";
      $("live-stats").className = "error";
      return;
    }
    if (data.status === "done") {
      $("live-bar").style.width = "100%";
      $("live-stats").className = "";
      $("live-stats").textContent = "Run finished and saved.";
      $("live-shares").innerHTML = data.summary ? renderShares(data.summary) : "";
      $("report").innerHTML = renderReport(data.report || "") + renderDetails(data.result);
      $("live-chat").innerHTML = renderChat(id, data.result);
      wireChat($("live-chat"));
      $("report-card").classList.remove("hidden");
      $("report-card").scrollIntoView({ behavior: "smooth", block: "start" });
      loadRuns().catch(() => {});
      return;
    }
    await sleep(700);
  }
}

// ---------------------------------------------------------------- providers (BYOK)

async function loadProviders() {
  const { data } = await api("/api/providers");
  state.providers = data.providers || [];
  renderProviders();
  renderRunProviders();
}

function renderRunProviders() {
  const select = $("run-provider");
  const previous = select.value;
  select.innerHTML = "";
  const connected = state.providers.filter((p) => p.connected);
  if (!connected.length) {
    const option = document.createElement("option");
    option.value = "";
    option.textContent = "No provider connected yet";
    select.appendChild(option);
  }
  for (const provider of state.providers) {
    const option = document.createElement("option");
    option.value = provider.id;
    option.textContent = provider.connected ? provider.name : `${provider.name} (no key)`;
    option.disabled = !provider.connected;
    select.appendChild(option);
  }
  if (previous && state.providers.some((p) => p.id === previous && p.connected)) select.value = previous;
  else if (connected.length) select.value = connected[0].id;
  fillRunModels();
}

function renderProviders() {
  const container = $("providers-list");
  container.innerHTML = "";
  for (const provider of state.providers) {
    const row = document.createElement("div");
    row.className = "provider-row";

    const info = document.createElement("div");
    info.className = "provider-info";
    const name = document.createElement("div");
    name.className = "provider-name";
    name.textContent = `${provider.name} `;
    const status = document.createElement("span");
    status.className = provider.connected ? "ok" : "muted";
    status.textContent = provider.connected ? `Connected (${provider.key_hint})` : "Not connected";
    name.appendChild(status);
    const note = document.createElement("div");
    note.className = "muted";
    note.textContent = `${provider.note} - API style: ${provider.style} - env: ${provider.env_var}`;
    info.append(name, note);

    const actions = document.createElement("div");
    actions.className = "provider-actions";

    if (provider.connected) {
      const models = state.models[provider.id] || [];
      if (models.length) {
        const select = document.createElement("select");
        for (const model of models) {
          const option = document.createElement("option");
          option.value = model;
          option.textContent = model;
          select.appendChild(option);
        }
        actions.appendChild(select);
      }
      const refresh = document.createElement("button");
      refresh.className = "small";
      refresh.textContent = "Refresh models";
      refresh.addEventListener("click", () => refreshModels(provider.id, row));
      const disconnect = document.createElement("button");
      disconnect.className = "small danger";
      disconnect.textContent = "Disconnect";
      disconnect.addEventListener("click", () => disconnectProvider(provider.id));
      actions.append(refresh, disconnect);
    } else {
      const input = document.createElement("input");
      input.type = "password";
      input.placeholder = "Paste API key";
      input.autocomplete = "off";
      input.size = 30;
      const connect = document.createElement("button");
      connect.className = "primary small";
      connect.textContent = "Connect";
      connect.addEventListener("click", () => connectProvider(provider.id, input.value, row, connect));
      actions.append(input, connect);
    }

    const message = document.createElement("p");
    message.className = "provider-msg";
    message.dataset.msg = provider.id;

    row.append(info, actions, message);
    container.appendChild(row);
  }
}

function providerMessage(id, text, kind = "muted") {
  const node = document.querySelector(`[data-msg="${id}"]`);
  if (!node) return;
  node.textContent = text;
  node.className = `provider-msg ${kind}`;
}

async function connectProvider(id, key, row, button) {
  const trimmed = key.trim();
  if (!trimmed) {
    providerMessage(id, "Paste the API key first.", "error");
    return;
  }
  button.disabled = true;
  providerMessage(id, "Checking the key and fetching models...");
  try {
    const { data } = await api(`/api/providers/${encodeURIComponent(id)}/key`, {
      method: "POST",
      body: { key: trimmed },
    });
    state.models[id] = data.models || [];
    await loadProviders();
    providerMessage(id, `Connected. ${state.models[id].length} models found. Pick one here or in a run.`, "ok");
  } catch (err) {
    button.disabled = false;
    providerMessage(id, err.message, "error");
  }
}

async function refreshModels(id, row) {
  providerMessage(id, "Fetching models...");
  try {
    const { data } = await api(`/api/providers/${encodeURIComponent(id)}/models`);
    state.models[id] = data.models || [];
    renderProviders();
    providerMessage(id, `${state.models[id].length} models found.`, "ok");
  } catch (err) {
    providerMessage(id, err.message, "error");
  }
}

async function disconnectProvider(id) {
  try {
    await api(`/api/providers/${encodeURIComponent(id)}/key`, { method: "DELETE" });
    delete state.models[id];
    await loadProviders();
    providerMessage(id, "Key removed from this machine.", "muted");
  } catch (err) {
    providerMessage(id, err.message, "error");
  }
}

// ---------------------------------------------------------------- saved runs

async function loadRuns() {
  const container = $("runs-list");
  const { data } = await api("/api/runs");
  const runs = data.runs || [];
  if (!runs.length) {
    container.textContent = "No saved runs yet. Start one in the Run tab.";
    return;
  }
  const table = document.createElement("table");
  table.innerHTML = "<thead><tr><th>Title</th><th>Seed</th><th>Rounds</th><th>Model</th><th>Mean view</th><th>Outcome</th><th>Saved</th><th></th></tr></thead>";
  const tbody = document.createElement("tbody");
  for (const run of runs) {
    const tr = document.createElement("tr");
    const cells = [
      run.title,
      String(run.seed),
      String(run.rounds),
      run.model,
      Number(run.final_mean_stance || 0).toFixed(1),
      run.outcome || "-",
      new Date((run.created_at || 0) * 1000).toLocaleString(),
    ];
    cells.forEach((text, index) => {
      const td = document.createElement("td");
      td.textContent = text;
      if (index === 4) td.className = "num";
      tr.appendChild(td);
    });
    const actions = document.createElement("td");
    const open = document.createElement("button");
    open.className = "small";
    open.textContent = "Open";
    open.addEventListener("click", () => openRun(run.id));
    const del = document.createElement("button");
    del.className = "small danger";
    del.textContent = "Delete";
    del.addEventListener("click", () => deleteRun(run.id));
    actions.append(open, del);
    tr.appendChild(actions);
    tbody.appendChild(tr);
  }
  table.appendChild(tbody);
  container.innerHTML = "";
  container.appendChild(table);
}

async function openRun(id) {
  const { data } = await api(`/api/runs/${encodeURIComponent(id)}`);
  $("saved-report").innerHTML = renderReport(data.report || "") + renderDetails(data.result);
  $("saved-chat").innerHTML = renderChat(id, data.result);
  wireChat($("saved-chat"));
  $("saved-report-card").classList.remove("hidden");
  $("saved-report-card").scrollIntoView({ behavior: "smooth", block: "start" });
}

async function deleteRun(id) {
  await api(`/api/runs/${encodeURIComponent(id)}`, { method: "DELETE" });
  await loadRuns();
}

// ---------------------------------------------------------------- scoring

function setScoreHint(text, kind = "muted") {
  const hint = $("score-hint");
  hint.textContent = text;
  hint.className = kind;
}

$("run-score").addEventListener("click", () => {
  runScores().catch((err) => setScoreHint(err.message, "error"));
});

async function runScores() {
  const runs = Number($("score-runs").value || 1);
  if (!Number.isInteger(runs) || runs < 1 || runs > 50) {
    setScoreHint("Seeds per event must be a whole number from 1 to 50.", "error");
    return;
  }
  const backend = $("backend").value;
  const body = { runs, backend };
  const rounds = $("score-rounds").value.trim();
  if (rounds) body.rounds = Number(rounds);
  if (backend === "provider") {
    body.provider = $("run-provider").value;
    body.model = $("run-model").value.trim();
    if (!body.model) {
      setScoreHint("Pick or type a model for the provider backend in the Run tab.", "error");
      return;
    }
  }
  if (backend === "local") {
    body.base_url = $("local-runtime").value;
    body.model = $("local-model").value.trim();
    if (!body.base_url || !body.model) {
      setScoreHint("Pick a local runtime and model in the Run tab first.", "error");
      return;
    }
  }
  const button = $("run-score");
  button.disabled = true;
  setScoreHint("Scoring the 4 sample events. The crowd runs first, then one big-agent prompt per event. This can take a few minutes.", "muted");
  try {
    const { data } = await api("/api/scores", { method: "POST", body });
    const view = $("scores-view");
    view.className = "report";
    view.innerHTML = renderReport(data.markdown || "");
    setScoreHint("Scoring finished and saved to data/scores.json.", "ok");
  } finally {
    button.disabled = false;
  }
}

async function loadScores() {
  const view = $("scores-view");
  try {
    const { data } = await api("/api/scores");
    view.className = "report";
    view.innerHTML = renderReport(data.markdown || "");
  } catch (err) {
    view.className = "muted";
    view.textContent = err.message;
  }
}

// ---------------------------------------------------------------- start

initGpuStatus();
loadExample().catch((err) => {
  $("run-hint").textContent = `Could not load the example scenario: ${err.message}`;
  $("run-hint").className = "error";
});
loadProviders().then(updateRunHint).catch(() => {});
loadLocal().then(updateRunHint).catch(() => {});
loadRuns().catch(() => {});

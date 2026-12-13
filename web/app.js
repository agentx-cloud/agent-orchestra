"use strict";
const $ = (id) => document.getElementById(id);
let selectedRun = null;

function esc(s) {
  return String(s == null ? "" : s).replace(/[&<>"']/g, (c) => ({
    "&": "&amp;", "<": "&lt;", ">": "&gt;", '"': "&quot;", "'": "&#39;",
  }[c]));
}

function apiToken() {
  try { return localStorage.getItem("orchestraToken") || ""; } catch (e) { return ""; }
}

async function apiFetch(url, opts) {
  opts = opts || {};
  const headers = Object.assign({}, opts.headers || {});
  const tok = apiToken();
  if (tok) headers["x-orchestra-token"] = tok;
  let r = await fetch(url, Object.assign({}, opts, { headers }));
  if (r.status === 401) {
    const t = window.prompt("This Agent Orchestra server requires an API token (ORCHESTRA_API_TOKEN). Enter token:");
    if (t) {
      try { localStorage.setItem("orchestraToken", t); } catch (e) { /* ignore */ }
      headers["x-orchestra-token"] = t;
      r = await fetch(url, Object.assign({}, opts, { headers }));
    }
  }
  return r;
}

async function getJson(url) {
  const r = await apiFetch(url);
  if (!r.ok) throw new Error(url + " -> " + r.status);
  return r.json();
}

async function loadClis() {
  try {
    const data = await getJson("/api/clis");
    $("clis").innerHTML = data.clis.map((c) => {
      const mark = c.available ? "OK" : "--";
      const mode = c.headless ? (c.experimental ? "headless (experimental)" : "headless") : "interactive only";
      return `<div class="cli-row"><b>[${mark}] ${esc(c.id)}</b> ${esc(c.name)} — ${esc(c.version || c.path || "not found")} <span class="muted">(${esc(mode)})</span></div>`;
    }).join("");
  } catch (e) {
    $("clis").textContent = "Could not load CLIs: " + e.message;
  }
}

async function loadRuns() {
  try {
    const data = await getJson("/api/runs");
    if (!data.runs.length) {
      $("runs").textContent = "No runs yet. Start one above.";
      return;
    }
    $("runs").innerHTML = data.runs.map((r) =>
      `<button class="run-row" data-run="${esc(r.id)}"><b>${esc(r.id)}</b> <span class="badge">${esc(r.status)}</span> ${esc(r.task)}</button>`
    ).join("");
    document.querySelectorAll("[data-run]").forEach((b) =>
      b.addEventListener("click", () => selectRun(b.dataset.run)));
  } catch (e) {
    $("runs").textContent = "Could not load runs: " + e.message;
  }
}

async function selectRun(id) {
  selectedRun = id;
  try {
    const run = await getJson("/api/runs/" + encodeURIComponent(id));
    $("detail-card").hidden = false;
    const steps = (run.steps || []).map((s) => {
      const verdict = s.verdict ? ` verdict=${esc(s.verdict)}` : "";
      return `<button class="step-row" data-log="${esc(s.log)}"><b>${esc(s.role)}</b> via ${esc(s.cli)} — ${esc(s.status)} (exit ${esc(s.exit_code)})${verdict}</button>`;
    }).join("");
    $("detail").innerHTML =
      `<p><b>${esc(run.id)}</b> <span class="badge">${esc(run.status)}</span></p>` +
      `<p>${esc(run.task)}</p>` +
      `<p class="muted">slug: ${esc(run.slug)} · project: ${esc(run.project)}</p>` +
      `<div>${steps || "No steps yet."}</div>` +
      ((run.decisions || []).length ? `<p class="muted">Decisions: ${run.decisions.map(esc).join("; ")}</p>` : "");
    document.querySelectorAll("[data-log]").forEach((b) =>
      b.addEventListener("click", () => loadLog(id, b.dataset.log)));
    $("approve").hidden = run.status !== "needs_human";
    if ((run.steps || []).length) {
      const last = run.steps[run.steps.length - 1];
      if (last.log) loadLog(id, last.log);
    }
  } catch (e) {
    $("detail").textContent = "Could not load run: " + e.message;
  }
}

async function loadLog(runId, logName) {
  try {
    const r = await apiFetch(`/api/runs/${encodeURIComponent(runId)}/logs/${encodeURIComponent(logName)}`);
    $("log").textContent = r.ok ? await r.text() : "(log not available)";
  } catch (e) {
    $("log").textContent = "Could not load log: " + e.message;
  }
}

async function loadEndpoints() {
  try {
    const data = await getJson("/api/endpoints");
    $("ep-list").innerHTML = data.endpoints.length
      ? data.endpoints.map((e) =>
          `<div class="cli-row"><b>${esc(e.cli)}</b> ${esc(e.base_url)} <span class="muted">(key env: ${esc(e.api_key_env)}, model: ${esc(e.model || "-")}, kind: ${esc(e.kind)})</span></div>`).join("")
      : "No endpoints configured. Save one above, or use <code>orchestra endpoint set …</code> / the VS Code command — same store.";
  } catch (e) {
    $("ep-list").textContent = "Could not load endpoints: " + e.message;
  }
}

$("endpoint-form").addEventListener("submit", async (ev) => {
  ev.preventDefault();
  const body = {
    cli: $("ep-cli").value,
    base_url: $("ep-base").value.trim(),
    api_key_env: $("ep-keyenv").value.trim(),
    model: $("ep-model").value.trim(),
    kind: "",
  };
  if (!body.base_url) return;
  $("ep-status").textContent = "saving…";
  try {
    const r = await apiFetch("/api/endpoints", {
      method: "POST",
      headers: { "Content-Type": "application/json" },
      body: JSON.stringify(body),
    });
    $("ep-status").textContent = r.ok ? "saved" : "failed: " + r.status;
    loadEndpoints();
  } catch (e) {
    $("ep-status").textContent = "failed: " + e.message;
  }
});

$("new-run").addEventListener("submit", async (ev) => {
  ev.preventDefault();
  const task = $("task").value.trim();
  if (!task) return;
  $("new-run-status").textContent = "starting…";
  try {
    const r = await apiFetch("/api/runs", {
      method: "POST",
      headers: { "Content-Type": "application/json" },
      body: JSON.stringify({ task, fake: $("fake").checked, trust_project_config: $("trust-project").checked }),
    });
    const data = await r.json();
    $("new-run-status").textContent = "started: " + (data.id || r.status);
    $("task").value = "";
    await loadRuns();
    if (data.id) selectRun(data.id);
  } catch (e) {
    $("new-run-status").textContent = "failed: " + e.message;
  }
});

$("approve").addEventListener("click", async () => {
  if (!selectedRun) return;
  const note = window.prompt("Human decision note (e.g. accepted risk QA coverage):", "");
  if (note === null) return;
  try {
    await apiFetch(`/api/runs/${encodeURIComponent(selectedRun)}/approve`, {
      method: "POST",
      headers: { "Content-Type": "application/json" },
      body: JSON.stringify({ note }),
    });
    selectRun(selectedRun);
    loadRuns();
  } catch (e) {
    window.alert("Approve failed: " + e.message);
  }
});

loadClis();
loadRuns();
loadEndpoints();
setInterval(() => { loadRuns(); if (selectedRun) selectRun(selectedRun); loadClis(); loadEndpoints(); }, 3000);

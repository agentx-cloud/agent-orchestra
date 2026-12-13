"use strict";
// Agent Orchestra VS Code extension (plain JS, no build step).
// Commands run the `orchestra` binary in the integrated terminal so the
// user sees full CLI output; the dashboard command also opens the web UI
// served by `orchestra serve`.

const vscode = require("vscode");

function config() {
  const c = vscode.workspace.getConfiguration("agentOrchestra");
  const rawPort = parseInt(c.get("port"), 10);
  return {
    cli: c.get("cliPath") || "orchestra",
    // Validate port before it ever reaches a shell command string.
    port: Number.isInteger(rawPort) && rawPort >= 1 && rawPort <= 65535 ? rawPort : 8765,
    project: c.get("project") || "",
  };
}

function projectArg(cfg) {
  return cfg.project ? ` --project '${String(cfg.project).replace(/'/g, "'\\''")}'` : "";
}

function terminalRun(command) {
  let terminal = vscode.window.terminals.find((t) => t.name === "Agent Orchestra");
  if (!terminal) {
    terminal = vscode.window.createTerminal("Agent Orchestra");
  }
  terminal.show();
  terminal.sendText(command);
}

function shellQuote(s) {
  return "'" + String(s).replace(/'/g, "'\\''") + "'";
}

function activate(context) {
  const cfg = config();

  const openDashboard = vscode.commands.registerCommand(
    "agentOrchestra.openDashboard",
    async () => {
      terminalRun(`${shellQuote(cfg.cli)} serve --port ${cfg.port}${projectArg(cfg)}`);
      const url = `http://127.0.0.1:${cfg.port}`;
      await vscode.env.openExternal(vscode.Uri.parse(url));
    }
  );

  const runTask = vscode.commands.registerCommand(
    "agentOrchestra.runTask",
    async () => {
      const task = await vscode.window.showInputBox({
        prompt: "Task for the orchestrator (planner -> dev -> QA -> security -> reviewer)",
        placeHolder: "Add rate limiting to the login endpoint",
        ignoreFocusOut: true,
      });
      if (!task || !task.trim()) {
        return;
      }
      terminalRun(`${shellQuote(cfg.cli)} run ${shellQuote(task)}${projectArg(cfg)}`);
    }
  );

  const doctor = vscode.commands.registerCommand("agentOrchestra.doctor", () => {
    terminalRun(`${shellQuote(cfg.cli)} doctor${projectArg(cfg)}`);
  });

  const configureEndpoint = vscode.commands.registerCommand(
    "agentOrchestra.configureEndpoint",
    async () => {
      const cli = await vscode.window.showInputBox({
        prompt: "CLI id (opencode, claude, codex, cursor, copilot, gemini, pi, dsh, agy, or a custom id from .orchestra/agents.json)",
        value: "codex",
        ignoreFocusOut: true,
      });
      if (!cli) return;
      const baseUrl = await vscode.window.showInputBox({
        prompt: "Base URL of your OpenAI-compatible / Anthropic endpoint",
        placeHolder: "https://gateway.example.com/v1",
        ignoreFocusOut: true,
      });
      if (!baseUrl) return;
      const keyEnv = await vscode.window.showInputBox({
        prompt: "Environment variable NAME holding the API key (value stays in your shell env / .env.local, never stored here)",
        value: cli === "claude" ? "ANTHROPIC_AUTH_TOKEN" : "TEAM_API_KEY",
        ignoreFocusOut: true,
      });
      if (keyEnv === undefined) return;
      const model = await vscode.window.showInputBox({
        prompt: "Model id on that endpoint (optional, Enter to skip)",
        ignoreFocusOut: true,
      });
      if (model === undefined) return;
      let cmd = `${shellQuote(cfg.cli)} endpoint set ${shellQuote(cli)} --base-url ${shellQuote(baseUrl)} --api-key-env ${shellQuote(keyEnv || "TEAM_API_KEY")}`;
      if (model) cmd += ` --model ${shellQuote(model)}`;
      cmd += projectArg(cfg);
      terminalRun(cmd);
    }
  );

  context.subscriptions.push(openDashboard, runTask, doctor, configureEndpoint);
}

function deactivate() {}

module.exports = {
  activate,
  deactivate,
};

import { spawnSync } from "node:child_process";
import { copyFileSync, existsSync, mkdirSync, mkdtempSync, readFileSync, rmSync, writeFileSync } from "node:fs";
import { tmpdir } from "node:os";
import { dirname, join } from "node:path";
import { createAgent } from "../../dist/sdk/index.js";
import { keycodeHome } from "../../dist/util/paths.js";
import type { AgentEvent } from "../../dist/app/agent.js";
import { skillNames } from "./genome.js";
import type { Genome, Task, TaskRun, TaskRunner, TraceStep } from "./types.js";

export interface KeycodeRunnerOptions {
  provider: string;
  model?: string | undefined;
  /** Spending cap for one task run. */
  maxBudgetUsd?: number | undefined;
  /** Tools the evolved agent may use without asking. Everything else is denied. */
  allowRules?: string[] | undefined;
  keepWorkspaces?: boolean | undefined;
}

/**
 * The evolved agent may read, search and edit inside its throwaway workspace,
 * and run `node` (for tests). Anything else would prompt, and `dontAsk` denies it.
 */
export const DEFAULT_ALLOW_RULES = [
  "Read",
  "Glob",
  "Grep",
  "Edit",
  "Write",
  "Bash(node *)",
  "Bash(ls*)",
  // On Windows the agent may reach for the PowerShell tool instead of Bash.
  "PowerShell(node *)",
  "PowerShell(ls*)",
  "PowerShell(Get-ChildItem*)",
];

/**
 * The environment for the check command: as little as possible, plus what
 * Windows needs for Node to start child processes and find a temp folder.
 */
export function checkEnv(source: NodeJS.ProcessEnv = process.env, platform: NodeJS.Platform = process.platform): NodeJS.ProcessEnv {
  const names = ["PATH", ...(platform === "win32" ? ["SYSTEMROOT", "WINDIR", "TEMP", "TMP", "PATHEXT", "COMSPEC", "USERPROFILE"] : [])];
  const env: NodeJS.ProcessEnv = { NODE_ENV: "test" };
  for (const name of names) {
    // process.env is case-insensitive on Windows, but a copied object is not.
    const key = Object.keys(source).find((candidate) => candidate.toUpperCase() === name && source[candidate] !== undefined);
    if (key !== undefined && source[key] !== undefined) env[name === "PATH" && platform === "win32" ? "Path" : name] = source[key];
  }
  return env;
}

const STEP_CHARS = 600;

function clip(text: string, limit = STEP_CHARS): string {
  return text.length <= limit ? text : `${text.slice(0, limit)}… [${text.length - limit} more chars]`;
}

export function writeFiles(root: string, files: Record<string, string>): void {
  for (const [path, content] of Object.entries(files)) {
    if (path.startsWith("/") || path.split(/[\\/]/).includes("..")) throw new Error(`unsafe task path ${path}`);
    const target = join(root, path);
    mkdirSync(dirname(target), { recursive: true });
    writeFileSync(target, content);
  }
}

export function protectedFiles(task: Task): Record<string, string> {
  const paths = task.protect ?? Object.keys(task.files).filter((path) => /test/i.test(path));
  return Object.fromEntries(paths.filter((path) => task.files[path] !== undefined).map((path) => [path, task.files[path] ?? ""]));
}

/**
 * Each run gets a fresh KeyCode home so the user's own skills, hooks, memory and
 * permission rules cannot leak into the score. Only provider configuration and
 * stored credentials are carried over, so `keycode auth` logins keep working.
 */
export function prepareHome(home: string, realHome: string = keycodeHome()): void {
  const credentials = join(realHome, "credentials.json");
  if (existsSync(credentials)) copyFileSync(credentials, join(home, "credentials.json"));
  const settingsFile = join(realHome, "settings.json");
  if (existsSync(settingsFile)) {
    try {
      const settings = JSON.parse(readFileSync(settingsFile, "utf8")) as { providers?: unknown };
      if (settings.providers !== undefined) {
        writeFileSync(join(home, "settings.json"), `${JSON.stringify({ providers: settings.providers }, null, 2)}\n`);
      }
    } catch {
      // Unreadable settings: run with environment-variable keys only.
    }
  }
}

/** Runs the task's check command in the workspace. Exit code 0 means the task passed. */
export function runCheck(task: Task, cwd: string): { passed: boolean; output: string } {
  const [command, ...args] = task.check;
  const result = spawnSync(command === "node" ? process.execPath : (command ?? ""), args, {
    cwd,
    encoding: "utf8",
    timeout: task.timeoutMs ?? 60_000,
    env: checkEnv(),
    windowsHide: true,
  });
  const output = `${result.stdout ?? ""}${result.stderr ?? ""}${result.error ? String(result.error) : ""}`;
  return { passed: result.status === 0, output: clip(output, 2000) };
}

/** Builds a TaskRunner that runs the real KeyCode agent with the genome's prompt, memory and skills. */
export function keycodeRunner(options: KeycodeRunnerOptions): TaskRunner {
  return async (genome: Genome, task: Task, trial: number): Promise<TaskRun> => {
    const workspace = mkdtempSync(join(tmpdir(), `evolve-${task.id}-`));
    const home = mkdtempSync(join(tmpdir(), "evolve-home-"));
    writeFiles(workspace, task.files);
    prepareHome(home);
    for (const name of skillNames(genome)) {
      writeFiles(join(home, "skills"), { [`${name}/SKILL.md`]: genome[`skills/${name}/SKILL.md`] ?? "" });
    }
    const steps: TraceStep[] = [];
    const onEvent = (event: AgentEvent): void => {
      if (event.type === "tool_start") steps.push({ kind: "tool", name: event.name, text: clip(JSON.stringify(event.input)) });
      else if (event.type === "tool_result") steps.push({ kind: "result", name: event.name, ok: event.ok, text: clip(event.text) });
      else if (event.type === "error") steps.push({ kind: "error", text: clip(String(event.error)) });
    };
    const memory = (genome["memory.md"] ?? "").trim();
    const started = Date.now();
    let run: TaskRun;
    try {
      const agent = await createAgent({
        cwd: workspace,
        home,
        provider: options.provider,
        ...(options.model === undefined ? {} : { model: options.model }),
        systemPrompt: memory.length === 0 ? (genome["system.md"] ?? "") : `${genome["system.md"] ?? ""}\n\n# Lessons learned\n\n${memory}`,
        permissionMode: "dontAsk",
        allowRules: options.allowRules ?? DEFAULT_ALLOW_RULES,
        sandbox: true,
        sandboxNetwork: false,
        // Untrusted: a task's own .keycode/ or .claude/ folder must not change permissions or skills.
        trust: false,
        noMemory: true,
        ...(options.maxBudgetUsd === undefined ? {} : { maxBudgetUsd: options.maxBudgetUsd }),
        onEvent,
      });
      try {
        const result = await agent.run(task.prompt);
        writeFiles(workspace, protectedFiles(task));
        const check = runCheck(task, workspace);
        run = {
          taskId: task.id,
          trial,
          passed: check.passed,
          costUsd: result.costUsd,
          tokens: result.usage.inputTokens + result.usage.outputTokens,
          toolCalls: result.toolCalls,
          durationMs: Date.now() - started,
          steps,
          finalText: clip(result.text, 1500),
          checkOutput: check.output,
        };
      } finally {
        agent.close();
      }
    } catch (error) {
      run = {
        taskId: task.id,
        trial,
        passed: false,
        costUsd: 0,
        tokens: 0,
        toolCalls: 0,
        durationMs: Date.now() - started,
        steps,
        finalText: "",
        checkOutput: "",
        error: error instanceof Error ? error.message : String(error),
      };
    } finally {
      rmSync(home, { recursive: true, force: true });
      if (options.keepWorkspaces !== true) rmSync(workspace, { recursive: true, force: true });
    }
    return run;
  };
}

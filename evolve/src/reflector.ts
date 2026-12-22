import { createProvider } from "../../dist/providers/registry.js";
import { loadSettings } from "../../dist/storage/settings.js";
import { keycodeHome } from "../../dist/util/paths.js";
import type { Message } from "../../dist/contracts/message.js";
import { AGENT_PATHS, DEFAULT_LIMITS, type PatchLimits } from "./genome.js";
import type { Complete, Genome, Patch, PatchOp, Task, TaskRun } from "./types.js";

export interface HistoryEntry {
  iteration: number;
  kind: "patch" | "prune" | "meta" | "meta-revert" | "invalid";
  summary: string;
  accepted: boolean;
  delta: number;
  reasons: string[];
}

const FORMAT = `Reply with one JSON object in a \`\`\`json fenced block and nothing else:
{
  "summary": "one line: what changes and which failure it targets",
  "rationale": "why this generalizes beyond the specific tasks shown",
  "ops": [
    {"op": "replace", "path": "system.md", "old": "exact unique text", "new": "replacement"},
    {"op": "write", "path": "skills/<kebab-name>/SKILL.md", "content": "---\\nname: <kebab-name>\\ndescription: <when to use it>\\n---\\n<steps>"},
    {"op": "delete", "path": "skills/<kebab-name>/SKILL.md"}
  ]
}`;

function digest(run: TaskRun, task: Task | undefined, maxChars: number): string {
  const lines = [
    `## Task ${run.taskId} (trial ${run.trial}) FAILED`,
    `Prompt: ${task?.prompt ?? "?"}`,
    run.error === undefined ? "" : `Harness error: ${run.error}`,
    "Steps:",
    ...run.steps.map((step) =>
      step.kind === "tool" ? `- call ${step.name}: ${step.text}` : `  -> ${step.ok === false ? "ERROR " : ""}${step.text}`,
    ),
    `Final answer: ${run.finalText || "(none)"}`,
    `Check output (the scorer's verdict):\n${run.checkOutput}`,
  ].filter((line) => line.length > 0);
  const text = lines.join("\n");
  return text.length <= maxChars ? text : `${text.slice(0, maxChars)}\n… [trace truncated]`;
}

export interface ReflectInput {
  genome: Genome;
  failures: TaskRun[];
  passedIds: string[];
  tasks: Task[];
  history: HistoryEntry[];
  limits?: PatchLimits | undefined;
  maxFailures?: number | undefined;
}

/** Builds the frozen user message for the reflector. Its system prompt is the genome's reflector.md. */
export function buildReflectPrompt(input: ReflectInput): string {
  const limits = input.limits ?? DEFAULT_LIMITS;
  const files = Object.entries(input.genome)
    .filter(([path]) => AGENT_PATHS.some((re) => re.test(path)))
    .map(([path, content]) => `### ${path}\n\`\`\`\n${content}\n\`\`\``)
    .join("\n\n");
  const byId = new Map(input.tasks.map((task) => [task.id, task]));
  const failures = input.failures
    .slice(0, input.maxFailures ?? 6)
    .map((run) => digest(run, byId.get(run.taskId), 3500))
    .join("\n\n");
  const history = input.history
    .slice(-10)
    .map((entry) => `- iter ${entry.iteration} [${entry.kind}] ${entry.accepted ? "ACCEPTED" : "rejected"} (Δ ${entry.delta.toFixed(3)}): ${entry.summary}${entry.reasons.length > 0 ? ` — ${entry.reasons.join("; ")}` : ""}`)
    .join("\n");
  return [
    "# Current genome (the agent's instructions; you may change these files)",
    files,
    "# Failed runs from training tasks",
    failures || "(no failures this round)",
    `# Training tasks that passed (do not break them)\n${input.passedIds.join(", ") || "(none)"}`,
    `# Recent patch history (do not repeat rejected ideas)\n${history || "(none yet)"}`,
    "# Rules",
    `- Paths you may touch: system.md, memory.md, skills/<kebab-name>/SKILL.md. Nothing else.`,
    `- At most ${limits.maxOps} ops and ${limits.maxChangedChars} changed characters. The agent-facing genome must stay under ${limits.maxGenomeChars} characters.`,
    "- Your patch is scored on held-out tasks you have not seen. Fix the general cause, not the specific task: never mention task ids, file names or expected values from the traces.",
    "- Prefer the smallest change that addresses the most common failure. Deleting an unhelpful rule or skill is a valid patch.",
    FORMAT,
  ].join("\n\n");
}

function isOp(value: unknown): value is PatchOp {
  if (value === null || typeof value !== "object") return false;
  const op = value as Record<string, unknown>;
  if (typeof op.path !== "string") return false;
  if (op.op === "write") return typeof op.content === "string";
  if (op.op === "replace") return typeof op.old === "string" && typeof op.new === "string";
  return op.op === "delete";
}

/** Extracts a Patch from model output. Returns null when no valid patch is present. */
export function parsePatch(text: string): Patch | null {
  const fenced = /```(?:json)?\s*\n([\s\S]*?)\n```/.exec(text);
  const candidates = [fenced?.[1], text.slice(text.indexOf("{"), text.lastIndexOf("}") + 1)];
  for (const candidate of candidates) {
    if (candidate === undefined || candidate.trim() === "") continue;
    try {
      const parsed = JSON.parse(candidate) as Record<string, unknown>;
      if (typeof parsed.summary !== "string" || !Array.isArray(parsed.ops) || !parsed.ops.every(isOp)) continue;
      return {
        summary: parsed.summary,
        ...(typeof parsed.rationale === "string" ? { rationale: parsed.rationale } : {}),
        ops: parsed.ops,
      };
    } catch {
      // try the next candidate
    }
  }
  return null;
}

/** A Complete function backed by any KeyCode provider (Ollama, Gemini, Anthropic, ...). */
export function providerComplete(providerId: string, model?: string | undefined): Complete {
  const home = keycodeHome();
  const { settings } = loadSettings({ cwd: process.cwd(), home, projectLayers: false });
  const resolved = createProvider({ id: providerId, home, settings });
  const modelId = model ?? resolved.defaultModel;
  let pricing: { inputPerMTok: number; outputPerMTok: number } | undefined;
  let pricingLoaded = false;
  return async (system: string, prompt: string) => {
    if (!pricingLoaded) {
      pricingLoaded = true;
      try {
        pricing = (await resolved.provider.listModels()).find((info) => info.id === modelId)?.pricing;
      } catch {
        pricing = undefined;
      }
    }
    const message: Message = {
      id: "evolve-reflect",
      role: "user",
      content: [{ type: "text", text: prompt }],
      timestamp: new Date().toISOString(),
    };
    let text = "";
    let input = 0;
    let output = 0;
    const controller = new AbortController();
    for await (const event of resolved.provider.stream(
      { model: modelId, system, messages: [message], tools: [], maxOutputTokens: 8000 },
      controller.signal,
    )) {
      if (event.type === "text") text += event.delta;
      else if (event.type === "usage") {
        input += event.inputTokens;
        output += event.outputTokens;
      } else if (event.type === "error") throw event.error;
    }
    const costUsd = pricing === undefined ? 0 : (input * pricing.inputPerMTok + output * pricing.outputPerMTok) / 1_000_000;
    return { text, costUsd };
  };
}

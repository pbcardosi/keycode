/**
 * A deterministic stand-in for real models, for tests and for trying the loop
 * without API keys. It is a toy: a simulated task passes far more often when
 * the genome mentions the task's tags. It checks the plumbing (patching,
 * gating, pruning, meta-reflection, reports), not whether real models improve.
 */
import { agentChars } from "./genome.js";
import type { Complete, Genome, Task, TaskRunner } from "./types.js";

function hash(text: string): number {
  let h = 2166136261;
  for (let index = 0; index < text.length; index += 1) h = Math.imul(h ^ text.charCodeAt(index), 16777619);
  return (h >>> 0) / 4294967296;
}

function agentText(genome: Genome): string {
  return Object.entries(genome)
    .filter(([path]) => path !== "reflector.md")
    .map(([, content]) => content)
    .join("\n")
    .toLowerCase();
}

export function simulatedRunner(options: { skilled?: number; unskilled?: number } = {}): TaskRunner {
  let calls = 0;
  return async (genome, task, trial) => {
    calls += 1;
    const text = agentText(genome);
    const knows = (task.tags ?? []).every((tag) => text.includes(tag.toLowerCase()));
    // A tiny cost penalty for bloated genomes, so pruning has something to win.
    const p = (knows ? (options.skilled ?? 0.9) : (options.unskilled ?? 0.25)) - agentChars(genome) / 200000;
    const passed = hash(`${task.id}:${trial}:${calls}`) < p;
    return {
      taskId: task.id,
      trial,
      passed,
      costUsd: 0.001,
      tokens: 1000,
      toolCalls: 3,
      durationMs: 1,
      steps: [{ kind: "tool", name: "Read", text: JSON.stringify({ file_path: Object.keys(task.files)[0] }) }],
      finalText: passed ? "Fixed." : `I could not work out the ${(task.tags ?? ["?"])[0]} problem.`,
      checkOutput: passed ? "ok" : "not ok 1 - expected value mismatch",
    };
  };
}

/** Writes a skill for the most common tag among the failed tasks that the genome does not mention yet. */
export function simulatedReflector(tasks: Task[]): Complete {
  const byId = new Map(tasks.map((task) => [task.id, task]));
  let calls = 0;
  return async (_system, prompt) => {
    calls += 1;
    if (calls % 7 === 3) return { text: "I think the agent should try harder.", costUsd: 0.002 };
    const genomeSection = prompt.slice(0, prompt.indexOf("# Failed runs")).toLowerCase();
    const counts = new Map<string, number>();
    for (const match of prompt.matchAll(/## Task (\S+) \(trial/g)) {
      for (const tag of byId.get(match[1] ?? "")?.tags ?? []) {
        if (!genomeSection.includes(tag.toLowerCase())) counts.set(tag, (counts.get(tag) ?? 0) + 1);
      }
    }
    const tag = [...counts.entries()].sort((a, b) => b[1] - a[1])[0]?.[0];
    if (tag === undefined) {
      return { text: '```json\n{"summary":"add a general verification rule","ops":[{"op":"write","path":"memory.md","content":"- Run the tests before finishing."}]}\n```', costUsd: 0.002 };
    }
    const name = tag.toLowerCase().replace(/[^a-z0-9-]+/g, "-");
    const content = `---\nname: ${name}\ndescription: Use when a bug looks like ${tag}.\n---\nCheck for ${tag} first, fix it, then run the tests.`;
    return {
      text: `\`\`\`json\n${JSON.stringify({ summary: `add skill for ${tag}`, ops: [{ op: "write", path: `skills/${name}/SKILL.md`, content }] })}\n\`\`\``,
      costUsd: 0.002,
    };
  };
}

export function simulatedMeta(): Complete {
  let round = 0;
  return async (_system, prompt) => {
    round += 1;
    const current = /```\n([\s\S]*?)\n```/.exec(prompt)?.[1] ?? "";
    const content = `${current}\n- Meta round ${round}: name the root cause in one sentence before choosing an op.`;
    return { text: `\`\`\`json\n${JSON.stringify({ summary: `meta round ${round}`, ops: [{ op: "write", path: "reflector.md", content }] })}\n\`\`\``, costUsd: 0.003 };
  };
}

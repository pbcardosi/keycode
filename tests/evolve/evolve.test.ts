import { existsSync, mkdtempSync, readFileSync } from "node:fs";
import { tmpdir } from "node:os";
import { join } from "node:path";
import { afterEach, describe, expect, it } from "vitest";
import { applyPatch, genomeHash, loadGenome, PatchError } from "../../evolve/src/genome.js";
import { decide } from "../../evolve/src/gate.js";
import { evolve } from "../../evolve/src/loop.js";
import { parsePatch } from "../../evolve/src/reflector.js";
import { checkEnv, keycodeRunner } from "../../evolve/src/runner.js";
import { simulatedMeta, simulatedReflector, simulatedRunner } from "../../evolve/src/simulate.js";
import { bySplit, loadTasks } from "../../evolve/src/tasks.js";
import type { Evaluation, Genome, Task } from "../../evolve/src/types.js";

const seed: Genome = { "system.md": "You are a coding agent.", "memory.md": "", "reflector.md": "Find the root cause." };

function evaluation(perTask: Record<string, number>, costPerTask = 0.01): Evaluation {
  const rates = Object.values(perTask);
  return {
    genomeHash: "x",
    split: "val",
    mean: rates.reduce((a, b) => a + b, 0) / rates.length,
    costPerTask,
    perTask,
    scores: [],
  };
}

describe("applyPatch", () => {
  it("writes allowed files and leaves the input untouched", () => {
    const next = applyPatch(seed, {
      summary: "s",
      ops: [{ op: "write", path: "skills/run-tests/SKILL.md", content: "---\nname: run-tests\n---\nRun them." }],
    });
    expect(next["skills/run-tests/SKILL.md"]).toContain("Run them.");
    expect(seed["skills/run-tests/SKILL.md"]).toBeUndefined();
    expect(genomeHash(next)).not.toBe(genomeHash(seed));
  });

  it("rejects frozen paths, traversal and reflector edits at level 1", () => {
    for (const path of ["reflector.md", "../evolve/src/gate.ts", "skills/../../x/SKILL.md", "config.json", "/etc/passwd"]) {
      expect(() => applyPatch(seed, { summary: "s", ops: [{ op: "write", path, content: "x" }] })).toThrow(PatchError);
    }
  });

  it("enforces unique replace text, op count and size limits", () => {
    const genome = { ...seed, "system.md": "a a" };
    expect(() => applyPatch(genome, { summary: "s", ops: [{ op: "replace", path: "system.md", old: "a", new: "b" }] })).toThrow(/not unique/);
    const ops = Array.from({ length: 4 }, (_, i) => ({ op: "write" as const, path: `skills/s${i}/SKILL.md`, content: "x" }));
    expect(() => applyPatch(seed, { summary: "s", ops })).toThrow(/ops/);
    expect(() => applyPatch(seed, { summary: "s", ops: [{ op: "write", path: "memory.md", content: "x".repeat(5000) }] })).toThrow(/chars/);
    expect(() => applyPatch(seed, { summary: "s", ops: [{ op: "delete", path: "system.md" }] })).toThrow(PatchError);
  });
});

describe("parsePatch", () => {
  it("reads fenced and bare JSON and rejects malformed patches", () => {
    const body = { summary: "x", ops: [{ op: "delete", path: "memory.md" }] };
    expect(parsePatch(`Here:\n\`\`\`json\n${JSON.stringify(body)}\n\`\`\``)?.ops).toHaveLength(1);
    expect(parsePatch(`sure ${JSON.stringify(body)} done`)?.summary).toBe("x");
    expect(parsePatch("no patch")).toBeNull();
    expect(parsePatch(JSON.stringify({ summary: "x", ops: [{ op: "write", path: "memory.md" }] }))).toBeNull();
  });
});

describe("gate", () => {
  const base = evaluation({ a: 1, b: 0.5, c: 0 });
  it("accepts a clear gain with no regressions", () => {
    expect(decide(base, evaluation({ a: 1, b: 1, c: 0.5 })).accept).toBe(true);
  });
  it("rejects gains below epsilon, regressions and cost blowups", () => {
    expect(decide(base, evaluation({ a: 1, b: 0.5, c: 0.1 })).accept).toBe(false);
    const regressed = decide(base, evaluation({ a: 0, b: 1, c: 1 }));
    expect(regressed.accept).toBe(false);
    expect(regressed.regressions).toEqual(["a"]);
    expect(decide(base, evaluation({ a: 1, b: 1, c: 1 }, 0.05)).reasons.join()).toMatch(/cost/);
  });
});

describe("task suite", () => {
  it("loads with all three splits and unique ids", () => {
    const tasks = loadTasks("evolve/tasks");
    expect(tasks.length).toBeGreaterThanOrEqual(20);
    for (const split of ["train", "val", "test"] as const) expect(bySplit(tasks, split).length).toBeGreaterThan(0);
  });
});

describe("evolve loop (simulated models)", () => {
  it("improves val, keeps an audit trail, prunes, runs level 2 and reports", async () => {
    const tasks = loadTasks("evolve/tasks");
    const outDir = mkdtempSync(join(tmpdir(), "evolve-test-"));
    const lines: string[] = [];
    const result = await evolve({
      tasks,
      seed,
      runner: simulatedRunner(),
      reflect: simulatedReflector(tasks),
      meta: simulatedMeta(),
      outDir,
      iterations: 12,
      trials: 4,
      concurrency: 4,
      metaEvery: 4,
      pruneEvery: 6,
      log: (line) => lines.push(line),
    });
    expect(result.bestVal.mean).toBeGreaterThan(result.points[0]?.val ?? 1);
    expect(Object.keys(result.best).some((path) => path.startsWith("skills/"))).toBe(true);
    const kinds = new Set(result.history.map((entry) => entry.kind));
    expect(kinds.has("patch")).toBe(true);
    expect(kinds.has("prune")).toBe(true);
    expect(kinds.has("meta")).toBe(true);
    expect(result.best["reflector.md"]).not.toBe(seed["reflector.md"]);
    for (const file of ["history.jsonl", "points.json", "summary.json", "report.html", "best/system.md", "genomes/v0000/system.md"]) {
      expect(existsSync(join(outDir, file)), file).toBe(true);
    }
    expect(readFileSync(join(outDir, "report.html"), "utf8")).toContain("<svg");
    expect(loadGenome(join(outDir, "best"))).toEqual(result.best);
    expect(lines.some((line) => line.startsWith("[test]"))).toBe(true);
  });

  it("stops at the spending cap", async () => {
    const tasks = loadTasks("evolve/tasks");
    const result = await evolve({
      tasks,
      seed,
      runner: simulatedRunner(),
      reflect: simulatedReflector(tasks),
      outDir: mkdtempSync(join(tmpdir(), "evolve-budget-")),
      iterations: 50,
      maxTotalUsd: 0.05,
    });
    expect(result.points.length).toBeLessThan(10);
  });
});

describe("checkEnv", () => {
  it("passes only PATH on POSIX and adds what Node needs on Windows", () => {
    const source = { PATH: "/bin", HOME: "/home/x", SECRET_KEY: "k", SystemRoot: "C:\\Windows", TEMP: "C:\\Temp" };
    expect(checkEnv(source, "linux")).toEqual({ NODE_ENV: "test", PATH: "/bin" });
    const windows = checkEnv({ ...source, Path: "C:\\bin", PATH: undefined }, "win32");
    expect(windows).toMatchObject({ Path: "C:\\bin", SYSTEMROOT: "C:\\Windows", TEMP: "C:\\Temp" });
    expect(windows.SECRET_KEY).toBeUndefined();
    expect(windows.HOME).toBeUndefined();
  });
});

describe("keycodeRunner (real agent, fake provider)", () => {
  const task: Task = {
    id: "fix-add",
    split: "train",
    prompt: "Fix lib.mjs.",
    files: {
      "lib.mjs": "export const add = (a, b) => a - b;\n",
      "lib.test.mjs": 'import { test } from "node:test";\nimport assert from "node:assert/strict";\nimport { add } from "./lib.mjs";\ntest("add", () => assert.equal(add(2, 3), 5));\n',
    },
    check: ["node", "--test"],
  };
  const script = (path: string, content: string): string =>
    JSON.stringify({
      turns: [
        [
          { type: "tool_call", id: "t0", name: "Read", input: { file_path: path } },
          { type: "done", stopReason: "tool_use" },
        ],
        [
          { type: "tool_call", id: "t1", name: "Write", input: { file_path: path, content } },
          { type: "done", stopReason: "tool_use" },
        ],
        [
          { type: "text", delta: "Done." },
          { type: "done", stopReason: "end_turn" },
        ],
      ],
    });
  const previous = process.env.KEYCODE_FAKE_SCRIPT;
  afterEach(() => {
    if (previous === undefined) delete process.env.KEYCODE_FAKE_SCRIPT;
    else process.env.KEYCODE_FAKE_SCRIPT = previous;
  });

  it("runs KeyCode in a throwaway workspace and scores with the check", async () => {
    process.env.KEYCODE_FAKE_SCRIPT = script("lib.mjs", "export const add = (a, b) => a + b;\n");
    const run = await keycodeRunner({ provider: "fake" })(seed, task, 0);
    expect(run.error).toBeUndefined();
    expect(run.steps.some((step) => step.kind === "tool" && step.name === "Write")).toBe(true);
    expect(run.passed).toBe(true);
  });

  it("restores protected test files, so editing the tests does not pass", async () => {
    const cheat = 'import { test } from "node:test";\ntest("ok", () => {});\n';
    process.env.KEYCODE_FAKE_SCRIPT = script("lib.test.mjs", cheat);
    const run = await keycodeRunner({ provider: "fake" })(seed, task, 0);
    expect(run.passed).toBe(false);
  });
});

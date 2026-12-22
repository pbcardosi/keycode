import { appendFileSync, mkdirSync, writeFileSync } from "node:fs";
import { join } from "node:path";
import { applyPatch, DEFAULT_LIMITS, genomeHash, META_PATHS, PatchError, skillNames, saveGenome, agentChars, type PatchLimits } from "./genome.js";
import { evaluate, mergeEvaluations } from "./evaluate.js";
import { decide, DEFAULT_GATE, type GateOptions } from "./gate.js";
import { buildMetaPrompt, windowStats } from "./meta.js";
import { buildReflectPrompt, parsePatch, type HistoryEntry } from "./reflector.js";
import { renderReport, type Point } from "./report.js";
import { bySplit } from "./tasks.js";
import type { Complete, Evaluation, Genome, Patch, Task, TaskRunner } from "./types.js";

export interface EvolveOptions {
  tasks: Task[];
  seed: Genome;
  runner: TaskRunner;
  /** Model call for the reflector. */
  reflect: Complete;
  /** Model call for the meta-reflector. Defaults to `reflect`. */
  meta?: Complete | undefined;
  outDir: string;
  iterations: number;
  /** Training tasks sampled per iteration. */
  trainBatch?: number | undefined;
  /** Runs per task when scoring on the validation set. */
  trials?: number | undefined;
  concurrency?: number | undefined;
  gate?: GateOptions | undefined;
  limits?: PatchLimits | undefined;
  /** Run the meta-reflector every N iterations (0 turns level 2 off). */
  metaEvery?: number | undefined;
  /** Try removing each skill and the memory every N iterations (0 turns pruning off). */
  pruneEvery?: number | undefined;
  /** Stop when total spend passes this (agent runs plus model calls). */
  maxTotalUsd?: number | undefined;
  rngSeed?: number | undefined;
  log?: ((line: string) => void) | undefined;
}

export interface EvolveResult {
  best: Genome;
  bestVal: Evaluation;
  seedTest: Evaluation;
  bestTest: Evaluation;
  history: HistoryEntry[];
  points: Point[];
  totalUsd: number;
}

function rng(seed: number): () => number {
  let state = seed >>> 0;
  return () => {
    state = (state + 0x6d2b79f5) >>> 0;
    let t = state;
    t = Math.imul(t ^ (t >>> 15), t | 1);
    t ^= t + Math.imul(t ^ (t >>> 7), t | 61);
    return ((t ^ (t >>> 14)) >>> 0) / 4294967296;
  };
}

function sample<T>(items: T[], count: number, random: () => number): T[] {
  const copy = [...items];
  for (let index = copy.length - 1; index > 0; index -= 1) {
    const swap = Math.floor(random() * (index + 1));
    [copy[index], copy[swap]] = [copy[swap] as T, copy[index] as T];
  }
  return copy.slice(0, count);
}

const spent = (evaluation: Evaluation): number => evaluation.costPerTask * evaluation.scores.length;

export async function evolve(options: EvolveOptions): Promise<EvolveResult> {
  const log = options.log ?? (() => undefined);
  const gate = options.gate ?? DEFAULT_GATE;
  const limits = options.limits ?? DEFAULT_LIMITS;
  const trials = options.trials ?? 2;
  const evalOptions = { trials, concurrency: options.concurrency ?? 2 };
  const metaEvery = options.metaEvery ?? 10;
  const pruneEvery = options.pruneEvery ?? 10;
  const meta = options.meta ?? options.reflect;
  const random = rng(options.rngSeed ?? 1);
  const train = bySplit(options.tasks, "train");
  const val = bySplit(options.tasks, "val");
  const test = bySplit(options.tasks, "test");
  if (train.length === 0 || val.length === 0) throw new Error("evolve needs at least one train and one val task");

  mkdirSync(options.outDir, { recursive: true });
  const historyFile = join(options.outDir, "history.jsonl");
  writeFileSync(historyFile, "");
  const history: HistoryEntry[] = [];
  const points: Point[] = [];
  let totalUsd = 0;
  let version = 0;
  let keptPatches = 0;
  const record = (entry: HistoryEntry): void => {
    history.push(entry);
    appendFileSync(historyFile, `${JSON.stringify(entry)}\n`);
    log(`[iter ${entry.iteration}] ${entry.kind} ${entry.accepted ? "ACCEPTED" : "rejected"} Δ${entry.delta.toFixed(3)}: ${entry.summary}${entry.reasons.length > 0 ? ` (${entry.reasons.join("; ")})` : ""}`);
  };
  const commit = (genome: Genome): void => {
    saveGenome(join(options.outDir, "genomes", `v${String(version).padStart(4, "0")}`), genome);
    saveGenome(join(options.outDir, "best"), genome);
  };
  /** Scores a genome on val twice and averages, so an accepted score is not inflated by one lucky run. */
  const scoreTwice = async (genome: Genome, first?: Evaluation): Promise<Evaluation> => {
    const a = first ?? (await evaluate(genome, val, "val", options.runner, evalOptions));
    const b = await evaluate(genome, val, "val", options.runner, evalOptions);
    totalUsd += (first === undefined ? spent(a) : 0) + spent(b);
    return mergeEvaluations(a, b);
  };
  const overBudget = (): boolean => options.maxTotalUsd !== undefined && totalUsd >= options.maxTotalUsd;

  let genome: Genome = { ...options.seed };
  let best = await scoreTwice(genome);
  commit(genome);
  log(`[seed] val ${best.mean.toFixed(3)} (${val.length} tasks x ${trials * 2} runs), genome ${genomeHash(genome)}`);
  points.push({ iteration: 0, val: best.mean, accepted: true, totalUsd, chars: agentChars(genome) });

  let metaTrial: { previous: string; start: number; baseline: number } | undefined;

  for (let iteration = 1; iteration <= options.iterations && !overBudget(); iteration += 1) {
    // Level 1: run training tasks, reflect on failures, gate the patch on val.
    const batch = sample(train, options.trainBatch ?? 8, random);
    const trainEval = await evaluate(genome, batch, "train", options.runner, { trials: 1, concurrency: evalOptions.concurrency });
    totalUsd += spent(trainEval);
    const runs = trainEval.scores.flatMap((score) => score.runs);
    const failures = runs.filter((run) => !run.passed);
    const passedIds = trainEval.scores.filter((score) => score.passRate === 1).map((score) => score.taskId);

    let accepted = false;
    if (failures.length === 0) {
      record({ iteration, kind: "patch", summary: "no training failures in this batch; skipped", accepted: false, delta: 0, reasons: [] });
    } else {
      const prompt = buildReflectPrompt({ genome, failures, passedIds, tasks: train, history, limits });
      let patch: Patch | null = null;
      let candidate: Genome | null = null;
      let problem = "";
      for (let attempt = 0; attempt < 2 && candidate === null; attempt += 1) {
        const reply = await options.reflect(
          genome["reflector.md"] ?? "",
          attempt === 0 ? prompt : `${prompt}\n\n# Your previous reply was rejected\n${problem}\nSend a corrected patch.`,
        );
        totalUsd += reply.costUsd;
        patch = parsePatch(reply.text);
        if (patch === null) {
          problem = "No valid JSON patch was found in the reply.";
          continue;
        }
        try {
          candidate = applyPatch(genome, patch, undefined, limits);
        } catch (error) {
          if (!(error instanceof PatchError)) throw error;
          problem = error.message;
        }
      }
      if (candidate === null || patch === null) {
        record({ iteration, kind: "invalid", summary: patch?.summary ?? "(unparseable reply)", accepted: false, delta: 0, reasons: [problem] });
      } else {
        const first = await evaluate(candidate, val, "val", options.runner, evalOptions);
        totalUsd += spent(first);
        // Screen on gain only: one flaky run should not count as a regression. The
        // averaged re-score below applies the full gate, regressions included.
        let decision = decide(best, first, { ...gate, maxRegressions: Number.POSITIVE_INFINITY });
        let score = first;
        if (decision.accept) {
          score = await scoreTwice(candidate, first);
          decision = decide(best, score, gate);
        }
        if (decision.accept) {
          genome = candidate;
          best = score;
          version += 1;
          commit(genome);
          accepted = true;
          keptPatches += 1;
        }
        record({ iteration, kind: "patch", summary: patch.summary, accepted: decision.accept, delta: decision.delta, reasons: decision.reasons });
      }
    }

    // Pruning: drop skills or memory that no longer earn their place.
    if (pruneEvery > 0 && iteration % pruneEvery === 0) {
      const removable = [...skillNames(genome).map((name) => `skills/${name}/SKILL.md`), ...((genome["memory.md"] ?? "").trim() ? ["memory.md"] : [])];
      for (const path of removable) {
        if (overBudget()) break;
        const candidate = { ...genome };
        if (path === "memory.md") candidate[path] = "";
        else delete candidate[path];
        const score = await scoreTwice(candidate);
        const decision = decide(best, score, { ...gate, epsilon: -gate.epsilon / 2 });
        if (decision.accept) {
          genome = candidate;
          best = score;
          version += 1;
          commit(genome);
          accepted = true;
        }
        record({ iteration, kind: "prune", summary: `remove ${path}`, accepted: decision.accept, delta: decision.delta, reasons: decision.reasons });
      }
    }

    // Level 2: judge the last reflector change by its yield, then propose the next one.
    if (metaEvery > 0 && iteration % metaEvery === 0 && !overBudget()) {
      const window = windowStats(history, iteration - metaEvery + 1, iteration + 1);
      if (metaTrial !== undefined && window.yieldPerIter < metaTrial.baseline) {
        const baseline = metaTrial.baseline;
        genome = { ...genome, "reflector.md": metaTrial.previous };
        metaTrial = undefined;
        version += 1;
        commit(genome);
        record({ iteration, kind: "meta-revert", summary: "reverted reflector.md: new version yielded less", accepted: true, delta: window.yieldPerIter - baseline, reasons: [] });
      } else {
        const reply = await meta("You are a careful prompt engineer.", buildMetaPrompt(genome["reflector.md"] ?? "", history, window));
        totalUsd += reply.costUsd;
        const patch = parsePatch(reply.text);
        try {
          if (patch === null) throw new PatchError("no valid JSON patch in meta reply");
          const next = applyPatch(genome, patch, META_PATHS, { maxOps: 1, maxChangedChars: 12000, maxGenomeChars: Number.POSITIVE_INFINITY });
          metaTrial = { previous: genome["reflector.md"] ?? "", start: iteration + 1, baseline: window.yieldPerIter };
          genome = next;
          version += 1;
          commit(genome);
          record({ iteration, kind: "meta", summary: patch.summary, accepted: true, delta: 0, reasons: [] });
        } catch (error) {
          if (!(error instanceof PatchError)) throw error;
          record({ iteration, kind: "meta", summary: patch?.summary ?? "(unparseable meta reply)", accepted: false, delta: 0, reasons: [error.message] });
        }
      }
    }

    points.push({ iteration, val: best.mean, accepted, totalUsd, chars: agentChars(genome) });
    writeFileSync(join(options.outDir, "points.json"), `${JSON.stringify(points, null, 2)}\n`);
  }
  if (overBudget()) log(`[stop] budget reached: $${totalUsd.toFixed(2)}`);

  // The test split is only ever touched here, once, to check that val gains are real.
  const seedTest = await evaluate(options.seed, test, "test", options.runner, evalOptions);
  const bestTest = await evaluate(genome, test, "test", options.runner, evalOptions);
  totalUsd += spent(seedTest) + spent(bestTest);
  log(`[test] seed ${seedTest.mean.toFixed(3)} -> best ${bestTest.mean.toFixed(3)} on ${test.length} held-out tasks; spent $${totalUsd.toFixed(2)}`);

  const summary = { seedVal: points[0]?.val ?? 0, bestVal: best.mean, seedTest: seedTest.mean, bestTest: bestTest.mean, versions: version, keptPatches, totalUsd };
  writeFileSync(join(options.outDir, "summary.json"), `${JSON.stringify(summary, null, 2)}\n`);
  writeFileSync(join(options.outDir, "report.html"), renderReport(points, history, summary));
  return { best: genome, bestVal: best, seedTest, bestTest, history, points, totalUsd };
}

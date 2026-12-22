import type { Evaluation } from "./types.js";

export interface GateOptions {
  /** Minimum gain in mean pass rate before a candidate is accepted. Guards against noise. */
  epsilon: number;
  /** A task counts as regressed when its pass rate drops by at least this much. */
  regressionDrop: number;
  /** How many regressed tasks are tolerated. */
  maxRegressions: number;
  /** Candidate cost per task may be at most this multiple of the baseline's. */
  maxCostRatio: number;
}

export const DEFAULT_GATE: GateOptions = { epsilon: 0.05, regressionDrop: 0.5, maxRegressions: 0, maxCostRatio: 1.5 };

export interface GateDecision {
  accept: boolean;
  delta: number;
  regressions: string[];
  reasons: string[];
}

/** Pure decision: does the candidate beat the baseline on held-out tasks without breaking any? */
export function decide(baseline: Evaluation, candidate: Evaluation, options: GateOptions = DEFAULT_GATE): GateDecision {
  const delta = candidate.mean - baseline.mean;
  const regressions = Object.entries(baseline.perTask)
    .filter(([id, rate]) => rate - (candidate.perTask[id] ?? 0) >= options.regressionDrop)
    .map(([id]) => id);
  const reasons: string[] = [];
  if (delta < options.epsilon) reasons.push(`gain ${delta.toFixed(3)} is below epsilon ${options.epsilon}`);
  if (regressions.length > options.maxRegressions) reasons.push(`regressed: ${regressions.join(", ")}`);
  if (baseline.costPerTask > 0 && candidate.costPerTask > baseline.costPerTask * options.maxCostRatio) {
    reasons.push(
      `cost per task $${candidate.costPerTask.toFixed(4)} exceeds ${options.maxCostRatio}x baseline $${baseline.costPerTask.toFixed(4)}`,
    );
  }
  return { accept: reasons.length === 0, delta, regressions, reasons };
}

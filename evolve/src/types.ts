/**
 * Shared types for the evolve layer.
 *
 * Vocabulary:
 * - genome: the files that shape agent behavior and that the loop may rewrite
 *   (system.md, memory.md, skills/<name>/SKILL.md, reflector.md).
 * - task: a tiny repository plus a prompt and a check command. The check is the
 *   scorer, and the loop can never edit it.
 * - patch: a small, validated set of file operations against a genome.
 */

export type Split = "train" | "val" | "test";

export interface Task {
  id: string;
  split: Split;
  prompt: string;
  /** Repository files, keyed by relative path. */
  files: Record<string, string>;
  /** Command and arguments run in the workspace after the agent finishes. Exit 0 = pass. */
  check: string[];
  /**
   * Files restored to their original content before the check runs, so the agent
   * cannot pass by editing the tests. Defaults to every path containing "test".
   */
  protect?: string[] | undefined;
  timeoutMs?: number | undefined;
  /** Kind of skill the task exercises, e.g. "off-by-one". Used for analysis and by the simulator. */
  tags?: string[] | undefined;
}

/** A genome is a flat map from relative path to file content. */
export type Genome = Record<string, string>;

export interface TraceStep {
  kind: "tool" | "result" | "text" | "error";
  name?: string | undefined;
  text: string;
  ok?: boolean | undefined;
}

export interface TaskRun {
  taskId: string;
  trial: number;
  passed: boolean;
  costUsd: number;
  tokens: number;
  toolCalls: number;
  durationMs: number;
  steps: TraceStep[];
  finalText: string;
  checkOutput: string;
  error?: string | undefined;
}

export interface TaskScore {
  taskId: string;
  passRate: number;
  runs: TaskRun[];
}

export interface Evaluation {
  genomeHash: string;
  split: Split;
  mean: number;
  costPerTask: number;
  perTask: Record<string, number>;
  scores: TaskScore[];
}

export type PatchOp =
  | { op: "write"; path: string; content: string }
  | { op: "replace"; path: string; old: string; new: string }
  | { op: "delete"; path: string };

export interface Patch {
  summary: string;
  rationale?: string | undefined;
  ops: PatchOp[];
}

/** Runs one task once with a genome. Real runs use KeyCode; tests inject a fake. */
export type TaskRunner = (genome: Genome, task: Task, trial: number) => Promise<TaskRun>;

/** Sends one prompt to a model and returns its text. Used by the reflector and meta-reflector. */
export type Complete = (system: string, prompt: string) => Promise<{ text: string; costUsd: number }>;

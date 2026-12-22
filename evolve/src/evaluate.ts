import { genomeHash } from "./genome.js";
import type { Evaluation, Genome, Split, Task, TaskRun, TaskRunner, TaskScore } from "./types.js";

export interface EvaluateOptions {
  trials: number;
  concurrency: number;
}

async function pool<T>(jobs: Array<() => Promise<T>>, concurrency: number): Promise<T[]> {
  const results: T[] = new Array(jobs.length);
  let next = 0;
  const workers = Array.from({ length: Math.max(1, Math.min(concurrency, jobs.length)) }, async () => {
    while (next < jobs.length) {
      const index = next++;
      results[index] = await (jobs[index] as () => Promise<T>)();
    }
  });
  await Promise.all(workers);
  return results;
}

/** Runs every task `trials` times and scores the genome by mean pass rate. */
export async function evaluate(
  genome: Genome,
  tasks: Task[],
  split: Split,
  runner: TaskRunner,
  options: EvaluateOptions,
): Promise<Evaluation> {
  const jobs = tasks.flatMap((task) =>
    Array.from({ length: options.trials }, (_, trial) => () => runner(genome, task, trial)),
  );
  const runs = await pool(jobs, options.concurrency);
  const scores: TaskScore[] = tasks.map((task) => {
    const own = runs.filter((run) => run.taskId === task.id);
    return { taskId: task.id, passRate: own.filter((run) => run.passed).length / own.length, runs: own };
  });
  const perTask = Object.fromEntries(scores.map((score) => [score.taskId, score.passRate]));
  const mean = scores.length === 0 ? 0 : scores.reduce((sum, score) => sum + score.passRate, 0) / scores.length;
  const cost = runs.reduce((sum, run: TaskRun) => sum + run.costUsd, 0);
  return {
    genomeHash: genomeHash(genome),
    split,
    mean,
    costPerTask: tasks.length === 0 ? 0 : cost / tasks.length,
    perTask,
    scores,
  };
}

/** Averages two evaluations of the same genome on the same tasks (used to de-bias accepted scores). */
export function mergeEvaluations(a: Evaluation, b: Evaluation): Evaluation {
  const scores = a.scores.map((score) => {
    const other = b.scores.find((candidate) => candidate.taskId === score.taskId);
    const runs = [...score.runs, ...(other?.runs ?? [])];
    return { taskId: score.taskId, passRate: runs.filter((run) => run.passed).length / runs.length, runs };
  });
  const perTask = Object.fromEntries(scores.map((score) => [score.taskId, score.passRate]));
  return {
    ...a,
    mean: scores.reduce((sum, score) => sum + score.passRate, 0) / Math.max(1, scores.length),
    costPerTask: (a.costPerTask + b.costPerTask) / 2,
    perTask,
    scores,
  };
}

// Where the oracle reads corpora and writes scores. Everything generated stays
// under target/ (ignored by Git) unless ARISTO_ORACLE_DIR points elsewhere.
import fs from "node:fs";
import path from "node:path";

export const repo = path.resolve(import.meta.dirname, "../..");
const work = path.resolve(process.env.ARISTO_ORACLE_DIR ?? path.join(repo, "target/ts-oracle"));
export const corporaDir = path.join(work, "corpora");
export const scoresDir = path.join(work, "scores");
export const defaultBin = path.join(repo, "target/release/aristo");
export const manifest = JSON.parse(fs.readFileSync(path.join(import.meta.dirname, "corpora.json"), "utf8"));

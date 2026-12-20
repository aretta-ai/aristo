// Fetch the oracle's corpora into target/ts-oracle/corpora (see paths.mjs).
// Public corpora come from the pinned Git commit or npm version in corpora.json.
// Aretta-internal corpora are copied from a local checkout: pass name=/path.
import fs from "node:fs";
import os from "node:os";
import path from "node:path";
import {execFileSync} from "node:child_process";
import {corporaDir, manifest} from "./paths.mjs";

const sources = /\.(?:[cm]?[jt]s|[jt]sx)$/;
const generated = new Set([".git", "node_modules", "target", ".next"]);
const run = (cmd, args, cwd) => execFileSync(cmd, args, {cwd, stdio: ["ignore", "ignore", "inherit"]});

function copySources(from, to, rel = "") {
  for (const item of fs.readdirSync(path.join(from, rel), {withFileTypes: true})) {
    const file = path.join(rel, item.name);
    if (item.isDirectory() && !generated.has(item.name)) copySources(from, to, file);
    else if (item.isFile() && sources.test(item.name)) {
      fs.mkdirSync(path.dirname(path.join(to, file)), {recursive: true});
      fs.copyFileSync(path.join(from, file), path.join(to, file));
    }
  }
}

const local = new Map(process.argv.slice(2).map(arg => arg.split(/=(.*)/s).slice(0, 2)));
for (const [name, entry] of Object.entries(manifest.corpora)) {
  const dest = path.join(corporaDir, name);
  if (fs.existsSync(dest)) { console.log(name + ": present"); continue; }
  if (entry.git) {
    fs.mkdirSync(dest, {recursive: true});
    run("git", ["init", "-q"], dest);
    run("git", ["fetch", "-q", "--depth", "1", entry.git, entry.commit], dest);
    run("git", ["checkout", "-q", "FETCH_HEAD"], dest);
    fs.rmSync(path.join(dest, ".git"), {recursive: true, force: true});
  } else if (entry.npm) {
    const tmp = fs.mkdtempSync(path.join(os.tmpdir(), "ts-oracle-"));
    run("npm", ["pack", "--silent", "--pack-destination", tmp, entry.npm + "@" + entry.version], tmp);
    const tarball = fs.readdirSync(tmp).find(f => f.endsWith(".tgz"));
    run("tar", ["-xzf", tarball], tmp);
    fs.cpSync(path.join(tmp, "package", entry.path), dest, {recursive: true});
    fs.rmSync(tmp, {recursive: true, force: true});
  } else if (local.has(name)) {
    copySources(path.resolve(local.get(name)), dest);
  } else {
    console.log(name + ": skipped (" + entry.source + "; pass " + name + "=/path/to/checkout)");
    continue;
  }
  console.log(name + ": fetched");
}

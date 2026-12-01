// Runs every case of the wasm32-unknown-unknown build under Node.
// A trap (Rust panic = abort on wasm32) is reported per case; the module is re-instantiated.
import { readFileSync } from "node:fs";
import { performance } from "node:perf_hooks";

const path = process.argv[2] ?? "target/wasm32-unknown-unknown/release/ezpz_eval.wasm";
const reps = Number(process.argv[3] ?? 50);
const bytes = readFileSync(path);
const module = new WebAssembly.Module(bytes);
const imports = { env: { now_ms: () => performance.now() } };
const fresh = () => new WebAssembly.Instance(module, imports).exports;

let ex = fresh();
console.log(`TARGET wasm32-unknown-unknown (node ${process.version})`);
const n = ex.case_count();
for (let i = 0; i < n; i++) {
  try {
    const len = ex.run_case(i, reps);
    const view = new Uint8Array(ex.memory.buffer, ex.out_ptr(), len);
    process.stdout.write(new TextDecoder().decode(view));
  } catch (e) {
    console.log(`CASE #${i} TRAPPED (${e.message})`);
    ex = fresh();
  }
}

// Fuzz: random sketches with garbage values (and, second pass, ids without guesses).
const fuzzN = Number(process.argv[4] ?? 20000);
for (const wild of [0, 1]) {
  let done = 0n, traps = 0;
  for (let s = 0; s < fuzzN; s += 1000) {
    try {
      done += ex.fuzz(BigInt(s), 1000n, wild);
    } catch (e) {
      traps++;
      ex = fresh();
    }
  }
  console.log(`FUZZ wild_ids=${wild === 1} n=${fuzzN}: solved without trap ${done}, trapped batches ${traps}`);
}

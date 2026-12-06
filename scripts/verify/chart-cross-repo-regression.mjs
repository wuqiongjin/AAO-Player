#!/usr/bin/env node
/**
 * Cross-repo numerical regression: compares Rust `aao-chart` against upstream
 * AAO Editor's TypeScript `BpmTimeline` and `AudioTiming` (`getBpmEvents`,
 * `beatToSeconds`, `secondsToBeat`, `secondsSolutionsOf`, `buildKeyEvents`).
 *
 * Zero copyrighted third-party chart JSON is committed to this repo:
 * - Always runs built-in zero-copyright synthetic stress fixtures (including the
 *   public pure BPM sequence from AAO Editor ADR-0010 Appendix A `150030`).
 * - Optionally accepts `--charts <path>` (file or directory of local Bestdori
 *   chart JSON files) for local real-chart verification.
 *
 * Usage:
 *   node scripts/verify/chart-cross-repo-regression.mjs [--editor-dir /AAO-Editor] [--charts /path/to/charts]
 */

import { execFileSync } from 'node:child_process';
import fs from 'node:fs';
import module from 'node:module';
import path from 'node:path';
import { fileURLToPath, pathToFileURL } from 'node:url';

const __dirname = path.dirname(fileURLToPath(import.meta.url));
const REPO_ROOT = path.resolve(__dirname, '../..');
const CARGO_MANIFEST = path.join(REPO_ROOT, 'engine/Cargo.toml');
const MAX_TIME_ERR_SECONDS = 1e-4; // 0.1 ms
const MAX_BEAT_ERR = 1e-6;
const MAX_GAIN_ERR = 1e-9;
const DEFAULT_BEAT_DISPLAY = 4; // AAO Editor default subBeat denominator (unused when subBeat is absent)

function parseArgs(argv) {
  let editorDir = null;
  const chartPaths = [];
  for (let i = 0; i < argv.length; i++) {
    const arg = argv[i];
    if (arg === '--editor-dir' && argv[i + 1]) {
      editorDir = path.resolve(argv[++i]);
    } else if (arg === '--charts' && argv[i + 1]) {
      chartPaths.push(path.resolve(argv[++i]));
    }
  }
  if (!editorDir) {
    const candidates = [
      path.resolve(REPO_ROOT, '../bangdream-editor'),
      path.resolve(REPO_ROOT, '../AAO-Editor'),
      '/AAO-Editor',
    ];
    editorDir = candidates.find((p) => fs.existsSync(path.join(p, 'src/audio/AudioTiming.ts'))) ?? null;
  }
  return { editorDir, chartPaths };
}

function registerTsExtensionHook() {
  if (typeof module.registerHooks !== 'function') {
    throw new Error('Node >= 22.15 / 24 with module.registerHooks is required to import AAO-Editor TS modules directly.');
  }
  module.registerHooks({
    resolve(specifier, context, nextResolve) {
      if ((specifier.startsWith('./') || specifier.startsWith('../')) && !path.extname(specifier)) {
        for (const candidate of [`${specifier}.ts`, `${specifier}/index.ts`]) {
          try {
            return nextResolve(candidate, context);
          } catch {
            // Try next candidate
          }
        }
      }
      return nextResolve(specifier, context);
    },
  });
}

function buildSyntheticSuite() {
  // 1. ADR-0010 Appendix A `150030` 49-event pure BPM sequence + synthetic playable notes & SP slides
  const seq150030 = '0:225,48:-225,78:225,108:-225,138:225,168:-225,198:225,228:-225,258:225,433:-225,439:225,458:-225,461:225,564.5:225,569.5:-225,574.5:225,582:225,692:-225,724:225,756:-225,788:225,820:-225,852:225,927:-225,929:225,931:-225,933:225,1104:-225,1106:225,1108:-225,1110:225,1112:-225,1114:225,1120:-225,1122:225,1124:-225,1126:225,1128:-225,1130:225,1136:-225,1138:225,1140:-225,1142:225,1144:-225,1146:225,1152:-225,1154:225,1156:-225,1158:225';
  const chart150030 = [
    ...seq150030.split(',').map((pair) => {
      const [beat, bpm] = pair.split(':').map(Number);
      return { type: 'BPM', beat, bpm };
    }),
    { type: 'Single', beat: 0, lane: 3 },
    { type: 'Single', beat: 24, lane: 1, flick: true },
    { type: 'Single', beat: 24, lane: 5, skill: true },
    {
      type: 'Slide',
      connections: [
        { beat: 48, lane: 6 },
        { beat: 78, lane: 6, hidden: true },
        { beat: 108, lane: 4, hidden: true },
        { beat: 290, lane: 2, flick: true },
      ],
    },
    { type: 'Directional', beat: 600, lane: 2, direction: 'Right', width: 3 },
    { type: 'Single', beat: 1160, lane: 3 },
  ];

  // 2. Non-zero positive first BPM + pre-origin notes + multi-chord gain normalization
  const chartNonZeroOrigin = [
    { type: 'BPM', beat: 60, bpm: 240 },
    { type: 'BPM', beat: 30, bpm: 120 },
    { type: 'BPM', beat: 30, bpm: 180 },
    { type: 'System', beat: 0, data: 'bgm.wav' },
    { type: 'Single', beat: 10, lane: 0 }, // t < 0 -> skipped
    { type: 'Single', beat: 30, lane: 1 },
    { type: 'Single', beat: 30, lane: 2, flick: true },
    { type: 'Single', beat: 30, lane: 3, skill: true },
    { type: 'Directional', beat: 30, lane: 4, direction: 'Left', width: 2 },
    {
      type: 'Slide',
      connections: [
        { beat: 30, lane: 6 },
        { beat: 45, lane: 4, hidden: true },
        { beat: 60, lane: 2 },
        { beat: 72, lane: 0, flick: true },
      ],
    },
  ];

  // 3. Negative-beat first BPM + negative-beat normal notes + pre-origin skipped notes
  const chartNegativeOrigin = [
    { type: 'BPM', beat: -4, bpm: 120 },
    { type: 'BPM', beat: 8, bpm: 175.5 },
    { type: 'Single', beat: -6, lane: 0 }, // t < 0 -> skipped
    { type: 'Single', beat: -4, lane: 1 },
    { type: 'Single', beat: -2, lane: 3, flick: true },
    { type: 'Long', connections: [{ beat: -1, lane: 2 }, { beat: 4, lane: 5, skill: true }] },
    { type: 'Directional', beat: 12, lane: 1, direction: 'Right', width: 1 },
    { type: 'Directional', beat: 12, lane: 5, direction: 'Left', width: 3 },
  ];

  // 4. High-density triplet / multi-BPM stress chart (500 notes)
  const chartDense = [
    { type: 'BPM', beat: 0, bpm: 132.5 },
    { type: 'BPM', beat: 32, bpm: 198.75 },
    { type: 'BPM', beat: 64, bpm: 95.25 },
    { type: 'BPM', beat: 96, bpm: 210 },
  ];
  for (let i = 0; i < 400; i++) {
    const beat = i / 3; // fractional 1/3 triplet beats
    const lane = i % 7;
    if (i % 9 === 0) {
      chartDense.push({
        type: 'Directional',
        beat,
        lane,
        direction: i % 2 === 0 ? 'Left' : 'Right',
        width: (i % 3) + 1,
      });
    } else if (i % 5 === 0) {
      chartDense.push({ type: 'Single', beat, lane, flick: i % 10 === 0, skill: i % 15 === 0 });
    } else {
      chartDense.push({ type: 'Single', beat, lane });
    }
  }
  for (let s = 0; s < 25; s++) {
    const b0 = s * 5 + 0.5;
    chartDense.push({
      type: 'Slide',
      connections: [
        { beat: b0, lane: s % 7, skill: s % 4 === 0 },
        { beat: b0 + 0.5, lane: (s + 2) % 7, hidden: true },
        { beat: b0 + 1.0, lane: (s + 3) % 7 },
        { beat: b0 + 1.5, lane: (s + 5) % 7, flick: s % 3 === 0 },
      ],
    });
  }

  return [
    { name: 'synthetic-150030-backflow-49bpm', chart: chart150030 },
    { name: 'synthetic-nonzero-origin-multichord', chart: chartNonZeroOrigin },
    { name: 'synthetic-negative-origin', chart: chartNegativeOrigin },
    { name: 'synthetic-dense-triplets-multi-bpm', chart: chartDense },
  ];
}

function loadLocalCharts(paths) {
  const out = [];
  for (const p of paths) {
    const stat = fs.statSync(p);
    if (stat.isDirectory()) {
      for (const entry of fs.readdirSync(p).sort()) {
        if (entry.endsWith('.json')) {
          const full = path.join(p, entry);
          out.push({ name: entry, chart: JSON.parse(fs.readFileSync(full, 'utf8')) });
        }
      }
    } else {
      out.push({ name: path.basename(p), chart: JSON.parse(fs.readFileSync(p, 'utf8')) });
    }
  }
  return out;
}

/** Converts Bestdori JSON array to AAO-Editor ChartNote[] shape for AudioTiming.ts */
function jsonToEditorNotes(chart) {
  const notes = [];
  for (const raw of chart) {
    if (!raw || typeof raw !== 'object') continue;
    switch (raw.type) {
      case 'BPM':
        notes.push({ type: 'BPM', beat: raw.beat, bpm: raw.bpm });
        break;
      case 'Single':
        notes.push({
          type: 'Single',
          beat: raw.beat,
          lane: raw.lane,
          ...(raw.flick ? { flick: true } : {}),
          ...(raw.skill ? { skill: true } : {}),
        });
        break;
      case 'Directional':
        notes.push({
          type: raw.direction === 'Left' ? 'LDirectional' : 'RDirectional',
          beat: raw.beat,
          lane: raw.lane,
          length: raw.width,
        });
        break;
      case 'Slide':
      case 'Long':
        notes.push({
          type: raw.type,
          connections: (raw.connections ?? []).map((c) => ({
            beat: c.beat,
            lane: c.lane,
            ...(c.hidden ? { hidden: true } : {}),
            ...(c.flick ? { flick: true } : {}),
            ...(c.skill ? { skill: true } : {}),
          })),
        });
        break;
      case 'System':
        notes.push({ type: 'System', beat: raw.beat ?? 0, data: raw.data ?? '' });
        break;
      default:
        break;
    }
  }
  return notes;
}

function collectProbes(chart) {
  const beats = new Set([-5, -2, 0, 1, 10]);
  for (const raw of chart) {
    if (!raw || typeof raw !== 'object') continue;
    if (typeof raw.beat === 'number' && Number.isFinite(raw.beat)) {
      beats.add(raw.beat);
    }
    if (Array.isArray(raw.connections)) {
      for (const c of raw.connections) {
        if (typeof c?.beat === 'number' && Number.isFinite(c.beat)) {
          beats.add(c.beat);
        }
      }
    }
  }
  const probeBeats = [...beats].sort((a, b) => a - b);
  return probeBeats;
}

async function main() {
  const { editorDir, chartPaths } = parseArgs(process.argv.slice(2));
  if (!editorDir) {
    console.error('Could not locate AAO-Editor repository. Pass --editor-dir <path>.');
    process.exit(1);
  }

  registerTsExtensionHook();
  const audioTimingUrl = pathToFileURL(path.join(editorDir, 'src/audio/AudioTiming.ts')).href;
  const audioTiming = await import(audioTimingUrl);

  // Build Rust helper once so per-chart invocations are fast
  execFileSync('cargo', [
    'build',
    '--manifest-path',
    CARGO_MANIFEST,
    '-p',
    'aao-chart',
    '--example',
    'dump_chart_timing',
    '--quiet',
  ], { stdio: 'inherit' });
  const rustBin = path.join(REPO_ROOT, 'engine/target/debug/examples/dump_chart_timing');

  const cases = [...buildSyntheticSuite(), ...loadLocalCharts(chartPaths)];
  let totalBeatChecks = 0;
  let totalReverseChecks = 0;
  let totalKeyEventChecks = 0;
  let globalMaxTimeErr = 0;
  let globalMaxBeatErr = 0;
  let globalMaxGainErr = 0;

  for (const { name, chart } of cases) {
    const editorNotes = jsonToEditorNotes(chart);
    const bpmEvents = audioTiming.getBpmEvents(editorNotes);
    const probeBeats = collectProbes(chart);
    const tsBeatTimes = probeBeats.map((b) => audioTiming.beatToSeconds(bpmEvents, b));

    // Sample seconds across the full range (including backflow folds and negative pre-origin)
    const probeSecondsSet = new Set([-2, 0, ...tsBeatTimes.filter((_, idx) => idx % Math.max(1, Math.floor(tsBeatTimes.length / 40)) === 0)]);
    const probeSeconds = [...probeSecondsSet].sort((a, b) => a - b);

    const payload = JSON.stringify({ chart, probeBeats, probeSeconds });
    const stdout = execFileSync(rustBin, { input: payload, encoding: 'utf8', maxBuffer: 64 * 1024 * 1024 });
    const rust = JSON.parse(stdout);

    // 1. Compare beat -> seconds
    let caseMaxTimeErr = 0;
    for (let i = 0; i < probeBeats.length; i++) {
      const tsSec = tsBeatTimes[i];
      const rsSec = rust.beatResults[i].seconds;
      const err = Math.abs(tsSec - rsSec);
      caseMaxTimeErr = Math.max(caseMaxTimeErr, err);
      globalMaxTimeErr = Math.max(globalMaxTimeErr, err);
      totalBeatChecks++;
      if (err > MAX_TIME_ERR_SECONDS) {
        throw new Error(`[${name}] beatToSeconds mismatch at beat=${probeBeats[i]}: TS=${tsSec}, Rust=${rsSec}, err=${err}`);
      }
    }

    // 2. Compare seconds -> beat solutions & maxBeat
    for (let i = 0; i < probeSeconds.length; i++) {
      const s = probeSeconds[i];
      const tsSols = audioTiming.secondsSolutionsOf(bpmEvents, s);
      const rsSols = rust.secResults[i].solutions;
      const tsMax = audioTiming.secondsToBeat(bpmEvents, s);
      const rsMax = rust.secResults[i].maxBeat;
      const maxErr = Math.abs(tsMax - rsMax);
      globalMaxBeatErr = Math.max(globalMaxBeatErr, maxErr);
      totalReverseChecks++;
      if (tsSols.length !== rsSols.length || maxErr > MAX_BEAT_ERR) {
        throw new Error(`[${name}] reverse lookup mismatch at t=${s}: TS sols=${JSON.stringify(tsSols)}, Rust sols=${JSON.stringify(rsSols)}`);
      }
      for (let k = 0; k < tsSols.length; k++) {
        const bErr = Math.abs(tsSols[k].beat - rsSols[k].beat);
        globalMaxBeatErr = Math.max(globalMaxBeatErr, bErr);
        if (bErr > MAX_BEAT_ERR || tsSols[k].segmentIndex !== rsSols[k].segmentIndex) {
          throw new Error(`[${name}] solution[${k}] mismatch at t=${s}: TS=${JSON.stringify(tsSols[k])}, Rust=${JSON.stringify(rsSols[k])}`);
        }
      }
    }

    // 3. Compare auto key-sound events (AudioTiming.buildKeyEvents vs Rust auto_key_sound_events)
    const tsKeys = audioTiming.buildKeyEvents(editorNotes, DEFAULT_BEAT_DISPLAY, bpmEvents);
    const rsKeys = rust.keyEvents;
    if (tsKeys.length !== rsKeys.length) {
      throw new Error(`[${name}] key event count mismatch: TS=${tsKeys.length}, Rust=${rsKeys.length}`);
    }
    for (let i = 0; i < tsKeys.length; i++) {
      const tk = tsKeys[i];
      const rk = rsKeys[i];
      const tErr = Math.abs(tk.time - rk.time);
      const gErr = Math.abs((tk.gain ?? 1) - rk.gain);
      caseMaxTimeErr = Math.max(caseMaxTimeErr, tErr);
      globalMaxTimeErr = Math.max(globalMaxTimeErr, tErr);
      globalMaxGainErr = Math.max(globalMaxGainErr, gErr);
      totalKeyEventChecks++;
      if (tErr > MAX_TIME_ERR_SECONDS || tk.kind !== rk.kind || tk.tier !== rk.tier || gErr > MAX_GAIN_ERR) {
        throw new Error(`[${name}] keyEvent[${i}] mismatch: TS=${JSON.stringify(tk)}, Rust=${JSON.stringify(rk)}`);
      }
    }

    console.log(
      `PASS ${name}: beats=${probeBeats.length}, reverse=${probeSeconds.length}, keyEvents=${tsKeys.length}, maxTimeErr=${(caseMaxTimeErr * 1000).toExponential(2)}ms`,
    );
  }

  console.log('\n=== Cross-Repo Regression Summary ===');
  console.log(`Editor ref: ${editorDir}`);
  console.log(`Charts verified: ${cases.length}`);
  console.log(`Beat->Seconds checks: ${totalBeatChecks}`);
  console.log(`Seconds->Beat checks: ${totalReverseChecks}`);
  console.log(`KeySoundEvent checks: ${totalKeyEventChecks}`);
  console.log(`Max time error: ${(globalMaxTimeErr * 1000).toExponential(3)} ms (threshold: 0.1 ms)`);
  console.log(`Max beat error: ${globalMaxBeatErr.toExponential(3)}`);
  console.log(`Max gain error: ${globalMaxGainErr.toExponential(3)}`);
}

main().catch((err) => {
  console.error(err);
  process.exit(1);
});

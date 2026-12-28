#!/usr/bin/env node
// Local gateway streaming benchmark with a mock OpenAI-compatible upstream.
//
// Usage:
//   cargo build --manifest-path src-tauri/Cargo.toml --release --bin gateway --features gateway-bin
//   node scripts/benchmark/gateway-bench.mjs
//
// Optional env: GATEWAY_BIN (default src-tauri/target/release/gateway), BENCH_REQUESTS (default 1200).
import { spawn, execFileSync } from 'node:child_process';
import fs from 'node:fs';
import http from 'node:http';
import net from 'node:net';
import os from 'node:os';
import path from 'node:path';
import { fileURLToPath } from 'node:url';

const root = path.resolve(path.dirname(fileURLToPath(import.meta.url)), '..', '..');
const gatewayBin = process.env.GATEWAY_BIN || path.join(root, 'src-tauri', 'target', 'release', 'gateway');
const totalRequests = Number(process.env.BENCH_REQUESTS || 1200);
const CHUNKS = 32;
if (!fs.existsSync(gatewayBin)) {
  console.error(`找不到网关二进制：${gatewayBin}\n请先执行：cargo build --manifest-path src-tauri/Cargo.toml --release --bin gateway --features gateway-bin`);
  process.exit(1);
}

const sleep = (ms) => new Promise((r) => setTimeout(r, ms));
const freePort = () => new Promise((resolve, reject) => {
  const srv = net.createServer();
  srv.on('error', reject);
  srv.listen(0, '127.0.0.1', () => {
    const port = srv.address().port;
    srv.close(() => resolve(port));
  });
});

const ssePayload = (() => {
  const lines = [];
  for (let i = 0; i < CHUNKS; i += 1) {
    lines.push(`data: ${JSON.stringify({
      id: 'chatcmpl-bench',
      object: 'chat.completion.chunk',
      model: 'bench-model',
      choices: [{ index: 0, delta: i === 0 ? { role: 'assistant', content: 'hello ' } : { content: `tok${i} ` }, finish_reason: null }],
    })}\n\n`);
  }
  lines.push(`data: ${JSON.stringify({
    id: 'chatcmpl-bench',
    object: 'chat.completion.chunk',
    model: 'bench-model',
    choices: [{ index: 0, delta: {}, finish_reason: 'stop' }],
    usage: { prompt_tokens: 8, completion_tokens: CHUNKS, total_tokens: 8 + CHUNKS },
  })}\n\n`);
  lines.push('data: [DONE]\n\n');
  return lines.join('');
})();

const mock = http.createServer((req, res) => {
  req.resume();
  req.on('end', () => {
    res.writeHead(200, { 'Content-Type': 'text/event-stream', 'Cache-Control': 'no-cache' });
    res.end(ssePayload);
  });
});
await new Promise((resolve) => mock.listen(0, '127.0.0.1', resolve));
const mockPort = mock.address().port;
const gatewayPort = await freePort();
const tmpDir = fs.mkdtempSync(path.join(os.tmpdir(), 'byok-bench-'));
const gateway = spawn(gatewayBin, [], {
  env: { ...process.env, BYOK_DATA_DIR: tmpDir, PORT: String(gatewayPort), BYOK_SKIP_PROCESS_CHECK: '1' },
  stdio: ['ignore', 'ignore', 'pipe'],
});
let gatewayLog = '';
gateway.stderr.on('data', (chunk) => { gatewayLog += chunk.toString(); });

async function waitForGateway() {
  for (let i = 0; i < 100; i += 1) {
    try {
      const res = await fetch(`http://127.0.0.1:${gatewayPort}/api/status`);
      if (res.ok) return;
    } catch {}
    await sleep(50);
  }
  throw new Error(`网关启动超时：${gatewayLog}`);
}

let exitCode = 0;
try {
  await waitForGateway();
  const createRes = await fetch(`http://127.0.0.1:${gatewayPort}/api/models`, {
    method: 'POST',
    headers: { 'content-type': 'application/json' },
    body: JSON.stringify({
      displayName: 'Bench Model',
      modelId: 'bench-model',
      apiFormat: 'chat',
      provider: 'openai',
      baseUrl: `http://127.0.0.1:${mockPort}/v1`,
      apiKey: 'sk-bench',
      contextWindow: 131072,
      maxOutputTokens: 1024,
      enabled: true,
    }),
  });
  if (!createRes.ok) throw new Error(`创建模型失败：${createRes.status} ${await createRes.text()}`);

  const requestBody = JSON.stringify({
    model: 'bench-model',
    request: {
      contents: [{ role: 'user', parts: [{ text: 'benchmark request' }] }],
      generationConfig: { maxOutputTokens: 64, temperature: 0 },
    },
  });
  const url = `http://127.0.0.1:${gatewayPort}/v1internal:streamGenerateContent?alt=sse`;

  async function requestOnce() {
    const started = performance.now();
    const res = await fetch(url, { method: 'POST', headers: { 'content-type': 'application/json' }, body: requestBody });
    if (!res.ok) throw new Error(`HTTP ${res.status}: ${(await res.text()).slice(0, 200)}`);
    const reader = res.body.getReader();
    let bytes = 0;
    for (;;) {
      const { done, value } = await reader.read();
      if (done) break;
      bytes += value ? value.length : 0;
    }
    if (!bytes) throw new Error('空响应');
    return performance.now() - started;
  }

  async function runScenario(concurrency, requests) {
    const latencies = new Array(requests);
    let next = 0;
    const started = performance.now();
    await Promise.all(Array.from({ length: concurrency }, async () => {
      for (;;) {
        const idx = next++;
        if (idx >= requests) return;
        latencies[idx] = await requestOnce();
      }
    }));
    const elapsed = (performance.now() - started) / 1000;
    const sorted = [...latencies].sort((a, b) => a - b);
    const pct = (p) => sorted[Math.min(sorted.length - 1, Math.floor((sorted.length - 1) * p))];
    return {
      concurrency,
      requests,
      elapsed_s: elapsed,
      rps: requests / elapsed,
      p50_ms: pct(0.5),
      p95_ms: pct(0.95),
      p99_ms: pct(0.99),
    };
  }

  // Warm up JIT / connection pools.
  await Promise.all(Array.from({ length: 4 }, () => Promise.all(Array.from({ length: 20 }, () => requestOnce()))));

  const seqRequests = Math.max(100, Math.round(totalRequests / 4));
  const scenarios = [];
  scenarios.push(await runScenario(1, seqRequests));
  scenarios.push(await runScenario(16, totalRequests));
  let rssKb = 0;
  try {
    if (process.platform !== 'win32') rssKb = Number(execFileSync('ps', ['-o', 'rss=', '-p', String(gateway.pid)], { encoding: 'utf8' }).trim()) || 0;
  } catch {}

  console.log(JSON.stringify({
    environment: { platform: process.platform, arch: process.arch, cpus: os.cpus()[0]?.model || '', node: process.version, upstreamChunks: CHUNKS },
    scenarios,
    gatewayRssMb: rssKb ? Math.round(rssKb / 1024) : null,
  }, null, 2));
} catch (err) {
  console.error(err?.stack || String(err));
  exitCode = 1;
} finally {
  gateway.kill('SIGTERM');
  mock.close();
  await sleep(100);
  fs.rmSync(tmpDir, { recursive: true, force: true });
}
process.exit(exitCode);
